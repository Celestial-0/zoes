// Package wsserver speaks the phone protocol (packages/protocol) over WebSocket.
package wsserver

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/netip"
	"pocketd/internal/machine"
	"slices"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/coder/websocket"

	"pocketd/internal/agent"
	"pocketd/internal/automation"
	"pocketd/internal/board"
	"pocketd/internal/botstore"
	"pocketd/internal/broker"
	"pocketd/internal/browser"
	"pocketd/internal/cloud"
	"pocketd/internal/config"
	"pocketd/internal/design"
	"pocketd/internal/designagent"
	"pocketd/internal/devices"
	"pocketd/internal/events"
	"pocketd/internal/host"
	"pocketd/internal/hostlink"
	"pocketd/internal/hub"
	"pocketd/internal/launch"
	"pocketd/internal/locals"
	"pocketd/internal/machinepolicy"
	"pocketd/internal/move"
	"pocketd/internal/names"
	"pocketd/internal/orch"
	"pocketd/internal/orchhost"
	"pocketd/internal/owners"
	"pocketd/internal/pairing"
	"pocketd/internal/peer"
	"pocketd/internal/ports"
	"pocketd/internal/projectsetup"
	"pocketd/internal/proto"
	"pocketd/internal/registry"
	"pocketd/internal/rewind"
	"pocketd/internal/secrets"
	"pocketd/internal/sharework"
	"pocketd/internal/sim"
	"pocketd/internal/skills"
	"pocketd/internal/terminal"
	"pocketd/internal/timeline"
)

const (
	defaultPage         = 200
	defaultHelloTimeout = 10 * time.Second
	defaultPingInterval = 20 * time.Second
	defaultPingTimeout  = 10 * time.Second
	// A pong queues behind what went out before the ping, so on a weak link a large page holds it past the timeout.
	// Pings missed after drainBytes went out are forgiven for drainLimit after the last pong; small messages to a
	// dead peer don't add up to that before the first miss.
	drainBytes        = 128 << 10
	defaultDrainLimit = 2 * time.Minute

	statusVersionMismatch websocket.StatusCode = 4426
	statusUnpaired        websocket.StatusCode = 4401

	maxPreauth       = 16
	preauthReadLimit = 4 << 10
	authedReadLimit  = 1 << 20
)

// MaxFrame is the biggest message, in bytes, a paired connection takes; a bigger one is refused before it is read.
const MaxFrame = authedReadLimit

var updateCopy = map[string]string{
	proto.CodeClientTooOld: "Update Pocket on this phone",
	proto.CodeServerTooOld: "Update Pocket on your " + machine.Word,
}

type Server struct {
	Browser       *browser.Bridge
	HostLinks     *hostlink.Service
	Tasks         *sharework.Service
	MachinePolicy *machinepolicy.Service
	Devices       *devices.Store
	Pairing       *pairing.Manager
	Hostname      string
	HostID        string
	Agents        *agent.Registry
	Broker        *broker.Broker
	Hub           *hub.Hub
	Projects      func() []proto.Project
	Monitor       *host.Monitor
	Events        *events.Log
	// HelloTimeout closes connections still unauthenticated after it; zero means defaultHelloTimeout.
	HelloTimeout time.Duration
	// Host is the tailnet ip:port a phone pairs with; false when Tailscale is off.
	Host    func() (string, bool)
	MacName string
	// AskOpen reports whether the agent in a Terminal waits on the user.
	AskOpen func(terminalID string) bool
	Launch  *launch.Launcher
	Names   *names.Names
	// Version is the pocketd build, sent in hello.ok.
	Version string
	// LAN lists the ip:port this machine serves phones over TLS on its local network, and Pin that TLS key, both
	// sent in hello.ok; a nil LAN sends neither.
	LAN func() []string
	Pin string
	// Automations and Scheduler serve the owner's automation verbs and feed; nil serves none.
	Automations *automation.Store
	Scheduler   *automation.Scheduler
	// Board serves the owner's board verbs and feed; nil serves none.
	Board *board.Store
	// Design serves the owner's design verbs and design.changed; nil offers no design.v1.
	Design *design.Store
	// DesignAgent routes an agent's design review and activity to the desktop presenting the design; nil offers no
	// design-agent.v1.
	DesignAgent *designagent.Router
	// Locals serve the locals.v1 verbs and feed; nil serves none. Registry
	// says which projects a Local may join, and Terminals are closed with it.
	Locals    *locals.Locals
	Registry  *registry.Registry
	Terminals *terminal.Manager
	// Bots feed bot.list and group.list to owner conns that offer bots.v2; nil feeds none.
	Bots *botstore.Store
	// WakeBot queues a turn in a bot's Home chat, as bot.ticket.hand does; the same key is sent once. nil refuses the verb.
	WakeBot func(botID, key, text string) error
	// Wake releases what a paused bot held, once its owner wakes it; nil releases nothing.
	Wake func(botID string)
	// Switched starts a bot's next Home chat on the harness it was just switched to, from the one it ran on; nil
	// leaves its chat until it next opens.
	Switched func(botID, from, to string)
	// Moved ends a bot's Home chat on the computer it was just moved from (old, "" for none) and sends what it held on
	// to the next; nil leaves it.
	Moved func(botID, old string)
	// HostError is why the host bot b runs on can't be reached, "" while it can; nil says nothing.
	HostError func(b botstore.Bot) string
	// Lent holds the connector secrets another computer lends the bots it runs here; nil runs none of its bots.
	Lent *secrets.Lent
	// Secrets keep connector secrets (decision 25); nil refuses a connector that names one.
	Secrets secrets.Store
	// Retitle names the Claude conversations in the Terminals that match after
	// a rename; nil names none.
	Retitle func(match func(terminal.Info) bool, title string)
	// Owners are the tokens a TCP peer sends in hello's ownerToken to become the owner.
	Owners *owners.Store
	// Settings are the owner's choices in the config table; nil takes only phone.maxAccess in config.set.
	Settings *config.Settings

	// The phone areas of protocol.md, each typed in its own file.
	TerminalHost TerminalService
	Workspace    WorkspaceService
	Git          GitService
	GitHub       GitHubService
	Files        FileService
	Push         PushService

	// Ports serves the ports.v1 verbs and feed; nil serves none.
	Ports *ports.Monitor

	// Setup serves the project-setup.v1 verbs; nil serves none.
	Setup *projectsetup.Manager
	Moves *move.Manager
	// Ignored lists a project's ignored files for project-ignored.v1; nil serves none.
	Ignored func(tree string) ([]proto.IgnoredFile, error)

	// Sim serves sim.v1 and its page under sim.Prefix, on SimPort's loopback listener; nil serves neither.
	Sim     *sim.Service
	SimPort func() int

	// Skills keeps what skills.list last found; nil serves none.
	Skills *skills.Store
	// Orch runs prompts, stops and the queue as commands; nil drives agents directly.
	Orch *orch.Engine
	// Checkpoints keeps each chat turn's work tree; nil keeps none.
	Checkpoints *rewind.Tracker
	// Hosts serves the owner's host verbs and feed; nil serves none.
	Hosts *Hosts
	Boat  *Boat
	// Cloud serves the owner's cloud verbs and feed; nil serves none.
	Cloud  *cloud.Service
	Tokens *cloud.Verifier
	Clock  cloud.Clock
	// OpenSessions is what the store keeps of every open session, up to the
	// last summary the registry gave; nil lists the registry alone.
	OpenSessions func() ([]orch.Session, error)

	pingInterval, pingTimeout time.Duration
	drainLimit                time.Duration
	slowHandler               time.Duration
	conns                     atomic.Int64
	preauth                   atomic.Int64
	failures                  limiter
	// deleting holds the worktrees a delete is taking: reap leaves them to it.
	deleting sync.Map

	mu       sync.Mutex
	byDevice map[string]map[*conn]bool

	// StopBot stops a bot's turns and workers; BotWork is what a linked host runs of a bot of this computer, and its
	// open asks; AskingBot is the bot behind one of those asks. nil in a pocketd without them.
	StopBot   func(ctx context.Context, bot string) (orchhost.Stopped, error)
	BotWork   func(host, bot string) ([]proto.AgentSummary, []proto.PermissionRequest)
	AskingBot func(request string) string
	// StopTask and Proof serve bot.worker.stop and bot.proof; nil serves neither.
	StopTask func(ctx context.Context, bot, task string) error
	Proof    func(ctx context.Context, bot, task string) (proto.BotProof, error)
	// CloseGoal serves bot.goal.close; nil serves it not.
	CloseGoal func(ctx context.Context, bot, goal string) error
	// marking keeps two clients' marks apart: a reaction is read then written, and a pin is kept in two stores.
	marking sync.Mutex
	// botFeeds are the conns the bots feed serves.
	botFeeds sync.Map
	// taskFeeds are the conns watching a bot's tasks; taskNews the changes waiting to be told them.
	taskFeeds sync.Map
	taskNews  taskNews
}

type conn struct {
	browser     *browser.Desktop
	stopBrowser func()

	s      *Server
	key    string
	ws     *websocket.Conn
	ip     netip.Addr
	ctx    context.Context
	cancel func()
	authed bool
	// ready is authed for the reader goroutine; authed itself is the handler goroutine's.
	ready   atomic.Bool
	closing atomic.Pointer[string]
	// sent counts the bytes of the messages handed to the socket.
	sent      atomic.Int64
	clientID  string
	onAuth    func()
	device    string
	who       peer.Principal
	offer     *openOffer
	stop      func()
	stopHost  func()
	stopNames func()
	caps      []string

	stopTasks         func()
	stopHostLinks     func()
	stopMachinePolicy func()
	stopMoves         func()
	stopLocals        func()
	stopRegistry      func()
	stopPorts         func()
	stopBots          func()
	pushBotsAgain     func()
	// botFiles are the files for bots this conn has part of, by file id; marked the bots whose marks changed since this
	// conn was last sent them.
	botFiles map[string]*botFile
	markedMu sync.Mutex
	marked   map[string]bool
	// memoryBots are the bots whose bot.memory this conn asked for: the bots feed sends each again after a change.
	memoryMu   sync.Mutex
	memoryBots map[string]bool
	memorySend sync.Mutex
	// activityBots are the bots whose bot.activity this conn asked for, each with the entries it was last sent; the activity feed
	// sends each again when it changed.
	activityMu   sync.Mutex
	activityBots map[string][]proto.ActivityEntry
	// activitySuggested is each such bot's suggestions as last sent.
	activitySuggested map[string][]proto.Suggestion
	activityOn        bool
	activitySend      sync.Mutex
	// tasksBot is the bot whose tasks this conn watches, the last one bot.tasks.list named; unwatchTasks ends the
	// watch of a bot on a linked host.
	tasksMu             sync.Mutex
	tasksBot, tasksHost string
	unwatchTasks        func()

	stopAutomations func()
	stopBoard       func()
	stopDesign      func()
	designDesktop   *designagent.Desktop
	stopDesignAgent func()
	// designMu keeps a verb's ack ahead of the design.changed it causes.
	designMu sync.Mutex
	// boardMu keeps a verb's ack ahead of the snapshot it causes.
	boardMu         sync.Mutex
	boardCommentsID string
	boardComments   []proto.TicketComment
	boardEvents     []proto.TicketEvent
	// automationMu keeps a verb's ack ahead of the snapshot its change triggers.
	automationMu sync.Mutex

	// Each phone area's per-conn state, typed in its own file.
	terminal  terminalConn
	workspace workspaceConn
	git       gitConn
	files     filesConn
	push      pushConn
	hosts     hostsConn
	cloud     cloudConn
	direct    *directConn
}

func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	// The TLS listeners face the LAN and the internet; the page is for loopback and the tailnet's plain http.
	if s.Sim != nil && r.TLS == nil && strings.HasPrefix(r.URL.Path, sim.Prefix) {
		s.Sim.ServeHTTP(w, r)
		return
	}
	ip := remoteIP(r)
	// Socket conns all have the zero address, so per-address limits would let
	// one PTY peer lock the owner out. The hello timeout still bounds them.
	_, local := peer.From(r.Context())
	if !local && s.failures.locked(ip, time.Now()) {
		http.Error(w, "Too many attempts", http.StatusTooManyRequests)
		return
	}
	authed := func() {}
	if !local {
		if s.preauth.Add(1) > maxPreauth {
			s.preauth.Add(-1)
			http.Error(w, "Busy", http.StatusServiceUnavailable)
			return
		}
		authed = sync.OnceFunc(func() { s.preauth.Add(-1) })
	}
	defer authed()
	ws, err := websocket.Accept(w, r, nil)
	if err != nil {
		return
	}
	ws.SetReadLimit(preauthReadLimit)
	ctx, cancel := context.WithCancel(r.Context())
	defer cancel()
	c := &conn{s: s, key: strconv.FormatInt(s.conns.Add(1), 10), ws: ws, ip: ip, ctx: ctx, cancel: cancel, onAuth: authed}
	defer s.Agents.DropView(c.key)
	defer s.forget(c)
	if d, ok := r.Context().Value(directKey{}).(*directConn); ok {
		c.direct = d
		go c.watchDirect()
	}
	defer func() {
		if c.stopHostLinks != nil {
			c.stopHostLinks()
		}
		if c.stopTasks != nil {
			c.stopTasks()
		}
		if c.stopMachinePolicy != nil {
			c.stopMachinePolicy()
		}
		if c.stop != nil {
			c.stop()
		}
		if c.stopHost != nil {
			c.stopHost()
		}
		if c.stopNames != nil {
			c.stopNames()
		}
		if c.stopAutomations != nil {
			c.stopAutomations()
		}
		if c.stopBoard != nil {
			c.stopBoard()
		}
		if c.stopDesign != nil {
			c.stopDesign()
		}
		if c.stopRegistry != nil {
			c.stopRegistry()
		}
		if c.stopLocals != nil {
			c.stopLocals()
		}
		if c.stopBots != nil {
			c.stopBots()
		}
		c.closeAreas()
	}()
	if !overSocket(r) {
		go c.keepalive()
	}
	helloCtx, cancelHello := context.WithTimeout(ctx, cmp.Or(s.HelloTimeout, defaultHelloTimeout))
	defer cancelHello()
	c.serve(helloCtx)
}

// keepalive closes a connection whose peer stopped answering, so a sleeping phone's view doesn't mark turns seen.
func (c *conn) keepalive() {
	heard, drained := time.Now(), int64(0)
	for {
		select {
		case <-c.ctx.Done():
			return
		case <-time.After(cmp.Or(c.s.pingInterval, defaultPingInterval)):
		}
		before := c.sent.Load()
		ctx, cancel := context.WithTimeout(c.ctx, cmp.Or(c.s.pingTimeout, defaultPingTimeout))
		err := c.ws.Ping(ctx)
		cancel()
		if err == nil {
			heard, drained = time.Now(), before
			continue
		}
		if c.sent.Load()-drained >= drainBytes && time.Since(heard) < cmp.Or(c.s.drainLimit, defaultDrainLimit) {
			continue
		}
		why := "ping timeout: " + err.Error()
		c.closing.Store(&why)
		c.ws.CloseNow()
		return
	}
}

func (c *conn) write(typ websocket.MessageType, raw []byte) error {
	c.sent.Add(int64(len(raw)))
	return c.ws.Write(c.ctx, typ, raw)
}

func (c *conn) forward(msgs <-chan []byte) {
	for raw := range msgs {
		if c.write(websocket.MessageText, raw) != nil {
			break
		}
	}
	c.cancel()
}

func (c *conn) send(msg any) {
	raw, _ := json.Marshal(msg)
	c.write(websocket.MessageText, raw)
}

func (c *conn) handle(raw []byte) {
	m, err := proto.DecodeClient(raw)
	if err != nil {
		c.send(proto.NewError(m.ID, err.Error()))
		return
	}
	if len(raw) > authedReadLimit && m.Type != "board.comment" {
		c.send(proto.NewError(m.ID, proto.ErrMalformed.Error()))
		return
	}
	if m.Type == "hello" {
		version, caps, code := proto.Negotiate(m.Versions(), m.Caps, proto.ServerCaps)
		c.clientID = m.ClientID
		if code == "" && m.ClientID == proto.ClientDesktop && !slices.Contains(caps, proto.CapRegistryV2) {
			c.send(proto.NewErrorCode(m.ID, proto.CodeClientTooOld, "Update Zoes on this computer"))
			c.ws.Close(statusVersionMismatch, proto.CodeClientTooOld)
			return
		}
		if code != "" {
			c.tooOld(m.ID, code)
			return
		}
		who, local := peer.From(c.ctx)
		if local && (who.Kind == peer.None || m.OwnerToken != "" && peer.MayAuth(who)) {
			// A TCP conn, or a Windows socket peer that sent one: the owner token is all that says who it is.
			var o owners.Owner
			ok := c.s.Owners != nil
			if ok {
				o, ok = c.s.Owners.Lookup(m.OwnerToken)
			}
			if !ok || c.authed && o.ID != c.who.TokenID {
				c.reject(proto.NewErrorCode(m.ID, proto.CodeNotPaired, "Not an owner token"), statusUnpaired, proto.CodeNotPaired)
				return
			}
			if !c.authed {
				go c.s.Owners.Watch(c.ctx, o.ID, func() { c.ws.Close(statusUnpaired, "revoked") })
			}
			who = peer.OwnerByToken(o.ID)
		}
		if c.direct != nil {
			who = c.direct.who
		} else if !local {
			d, ok := c.s.Devices.Lookup(m.Token)
			if !ok {
				c.reject(proto.NewErrorCode(m.ID, proto.CodeNotPaired, "Not paired"), statusUnpaired, proto.CodeNotPaired)
				return
			}
			if c.authed && d.ID != c.device {
				c.reject(proto.NewErrorCode(m.ID, proto.CodeNotPaired, "Not paired"), statusUnpaired, proto.CodeNotPaired)
				return
			}
			if !c.authed {
				c.device = d.ID
				c.s.remember(c)
				// A revoke between Lookup and remember found nothing to close.
				if !c.s.Devices.Has(d.ID) {
					c.ws.Close(statusUnpaired, "revoked")
					return
				}
			}
			c.s.Devices.Seen(d.ID, c.ip.String(), time.Now())
			who = peer.FromDevice(d)
		}
		c.who = who
		if !local || who.Kind != peer.Owner || who.Pid <= 0 {
			caps = slices.DeleteFunc(caps, func(cap string) bool {
				return cap == proto.CapBoardCommentFiles || cap == proto.CapBoardCommentStorage
			})
		}
		if !local || c.direct != nil || !browserOwner(who, c.ctx) || m.ClientID != proto.ClientDesktop || c.s.Browser == nil {
			caps = slices.DeleteFunc(caps, func(cap string) bool { return cap == proto.CapBrowser })
		}
		if c.s.Design == nil || !who.Has(peer.Own) {
			caps = slices.DeleteFunc(caps, func(cap string) bool { return cap == proto.CapDesign })
		}
		if c.s.DesignAgent == nil || !slices.Contains(caps, proto.CapDesign) || !local || c.direct != nil || !browserOwner(who, c.ctx) || m.ClientID != proto.ClientDesktop {
			caps = slices.DeleteFunc(caps, func(cap string) bool { return cap == proto.CapDesignAgent })
		}
		c.caps = caps
		// Subscribing before the snapshot means no update falls in the gap;
		// the channel buffers them until hello.ok and agent.list are out.
		var msgs <-chan []byte
		if !c.authed {
			if slices.Contains(caps, proto.CapSubagents) {
				msgs, c.stop = c.s.Hub.SubscribeSubagents()
			} else {
				msgs, c.stop = c.s.Hub.Subscribe()
			}
			c.authed = true
			c.onAuth()
		}
		readLimit := int64(authedReadLimit)
		if slices.Contains(caps, proto.CapBoardCommentFiles) {
			readLimit = 12 << 20
		}
		c.ws.SetReadLimit(readLimit)
		ok := proto.NewHelloOK(m.ID, c.s.Hostname, version, caps)
		ok.Version = c.s.Version
		ok.HostID = c.s.HostID
		if c.s.LAN != nil {
			if lan := c.s.LAN(); len(lan) > 0 {
				ok.LAN, ok.Pin = lan, c.s.Pin
			}
		}
		if slices.Contains(caps, proto.CapScopes) {
			ok.Scopes = c.who.Names()
		}
		hostMsgs := c.withHost(&ok)
		nameMsgs := c.withNames(caps)
		localMsgs := c.withLocals(caps)
		registryMsgs := c.withRegistry(caps)
		c.send(ok)
		c.send(proto.NewAgentList("", c.s.agents()))
		c.automations(caps)
		c.botsFeed(caps)
		c.boardFeed(caps)
		c.designFeed(caps)
		c.hostsFeed(caps)
		// A phone or the desktop saying hello means someone is logged in, so a key they hold may be in ssh-agent now.
		// Agents and the zoes CLI say hello too, and often, but they don't mean anyone is.
		if c.s.Hosts != nil && (c.phoneID() != "" || c.who.Has(peer.Own) && slices.Contains(caps, proto.CapHosts)) {
			c.s.Hosts.RetryRefused()
		}
		c.cloudFeed(caps)
		for _, req := range c.s.Broker.Open() {
			c.send(proto.NewPermissionRequest(req))
		}
		if c.stopNames != nil && slices.Contains(caps, proto.CapNames) {
			c.send(proto.NewWorktreeNames(c.s.Names.Titles()))
		}
		if c.stopLocals != nil && slices.Contains(caps, proto.CapLocals) {
			c.send(proto.NewLocalList(c.s.Locals.List()))
		}
		if c.stopRegistry != nil && slices.Contains(caps, proto.CapRegistryV2) {
			c.send(c.s.Registry.List())
		}
		c.machinePolicyHello()
		c.tasksHello()
		c.hostLinksHello()
		c.moveHello()
		c.helloAreas()
		c.helloBrowser()
		c.helloDesignAgent()
		if msgs != nil {
			go c.forward(msgs)
		}
		if hostMsgs != nil {
			go c.forward(hostMsgs)
		}
		if nameMsgs != nil {
			go c.forward(nameMsgs)
		}
		if localMsgs != nil {
			go c.forward(localMsgs)
		}
		if registryMsgs != nil {
			go c.forward(registryMsgs)
		}
		return
	}
	if m.Type == "pair" {
		c.pair(m)
		return
	}
	if !c.authed {
		c.send(proto.NewError(m.ID, "Not authenticated"))
		return
	}
	if err := c.dispatch(m); err != nil {
		c.send(errorReply(m.ID, err))
	}
}

// withHost fills hello.ok.host for a phone that negotiated host.v1 and, on
// its first hello, subscribes it to host.changed before the state is read.
func (c *conn) withHost(reply *proto.HelloOK) <-chan []byte {
	if c.s.Monitor == nil || !slices.Contains(reply.Caps, proto.CapHost) {
		return nil
	}
	var msgs <-chan []byte
	if c.stopHost == nil {
		msgs, c.stopHost = c.s.Monitor.Subscribe()
	}
	state := c.s.Monitor.State()
	reply.Host = &state
	return msgs
}

// withNames subscribes c to display names when it speaks names.v1.
func (c *conn) withNames(caps []string) <-chan []byte {
	if c.s.Names == nil || !slices.Contains(caps, proto.CapNames) || c.stopNames != nil {
		return nil
	}
	var msgs <-chan []byte
	msgs, c.stopNames = c.s.Names.Subscribe()
	return msgs
}

// helloAreas runs after each hello's snapshot; c.caps holds what it negotiated.
func (c *conn) helloAreas() {
	c.helloTerminal()
	c.helloWorkspace()
	c.helloGit()
	c.helloGitHub()
	c.helloFiles()
	c.helloPush()
	c.helloPorts()
}

// closeAreas runs once the socket is gone.
func (c *conn) closeAreas() {
	if c.stopBrowser != nil {
		c.stopBrowser()
	}
	if c.stopDesignAgent != nil {
		c.stopDesignAgent()
	}
	c.closeTerminal()
	c.closeWorkspace()
	c.closeGit()
	c.closeGitHub()
	c.closeFiles()
	c.closePush()
	c.closeHosts()
	if c.stopMoves != nil {
		c.stopMoves()
	}
	c.closeCloud()
	c.closePorts()
}

// notImplemented answers a phone verb whose handler hasn't landed.
func (c *conn) notImplemented(m proto.ClientMessage) error {
	c.send(proto.NewErrorCode(m.ID, proto.CodeNotImplemented, m.Type+" isn't served by this pocketd yet"))
	return nil
}

func errorReply(id string, err error) proto.Error {
	if errors.Is(err, agent.ErrResuming) {
		return proto.NewErrorCode(id, proto.CodeAgentResuming, err.Error())
	}
	if code := peer.CodeOf(err); code != "" {
		return proto.NewErrorCode(id, code, err.Error())
	}
	return proto.NewError(id, err.Error())
}

func (s *Server) remember(c *conn) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.byDevice == nil {
		s.byDevice = map[string]map[*conn]bool{}
	}
	if s.byDevice[c.device] == nil {
		s.byDevice[c.device] = map[*conn]bool{}
	}
	s.byDevice[c.device][c] = true
}

func (s *Server) forget(c *conn) {
	s.mu.Lock()
	defer s.mu.Unlock()
	delete(s.byDevice[c.device], c)
	if len(s.byDevice[c.device]) == 0 {
		delete(s.byDevice, c.device)
	}
}

// CloseDevice closes every live socket of a device with 4401 and reason.
func (s *Server) CloseDevice(id, reason string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for c := range s.byDevice[id] {
		go c.ws.Close(statusUnpaired, reason)
	}
}

// reject answers a failed auth attempt and closes with status, or stays open
// when status is 0. The third failure from one address in a minute closes as
// rate_limited instead and locks the address out.
func (c *conn) reject(msg proto.Error, status websocket.StatusCode, reason string) {
	if _, local := peer.From(c.ctx); !local && c.s.failures.fail(c.ip, time.Now()) {
		msg, status, reason = proto.NewErrorCode(msg.ID, proto.CodeRateLimited, "Too many attempts"), websocket.StatusPolicyViolation, proto.CodeRateLimited
	}
	c.send(msg)
	if status != 0 {
		c.ws.Close(status, reason)
	}
}

func (c *conn) tooOld(id, code string) {
	c.send(proto.NewErrorCode(id, code, updateCopy[code]))
	c.ws.Close(statusVersionMismatch, code)
}

func (c *conn) asker(requestID string) string {
	for _, req := range c.s.Broker.Open() {
		if req.RequestID == requestID {
			return req.AgentID
		}
	}
	return ""
}

// emitSeen records Done → Seen; it runs before the view or seen clears Done.
func (c *conn) emitSeen(ids []string) {
	for _, id := range ids {
		if a, err := c.s.Agents.Get(id); err == nil && a.Summary().Status == "done" {
			c.s.Events.Emit(events.Event{Kind: "seen", Agent: id, Principal: c.principal()})
		}
	}
}

func (c *conn) principal() string {
	switch c.who.Kind {
	case peer.PTY:
		return "pty"
	case peer.Owner:
		return "owner"
	}
	return "device"
}

// asking names agentID's Terminal while it waits on an ask. Only a PTY
// peer's verbs are guarded, so others skip the lookup.
func (c *conn) asking(agentID string) string {
	if c.who.Kind != peer.PTY || c.s.AskOpen == nil {
		return ""
	}
	a, err := c.s.Agents.Get(agentID)
	if err != nil {
		return ""
	}
	if id := a.Summary().TerminalID; id != "" && c.s.AskOpen(id) {
		return id
	}
	return ""
}

func (c *conn) sendTimeline(m proto.ClientMessage, t *timeline.Timeline) {
	since, limit := int64(0), defaultPage
	if m.SinceSeq != nil {
		since = int64(max(0, min(*m.SinceSeq, 1<<53)))
	}
	if m.Limit != nil {
		limit = int(*m.Limit)
	}
	subagents := slices.Contains(c.caps, proto.CapSubagents)
	page := t.Page
	if subagents {
		page = t.PageWithSubagents
	}
	var items []proto.Item
	var older bool
	if m.BeforeSeq != nil {
		items, older = t.Before(int64(max(0, min(*m.BeforeSeq, 1<<53))), limit, subagents)
	} else {
		items, older = page(since, limit)
	}
	epoch, maxSeq := t.State()
	c.send(proto.NewAgentTimeline(m.ID, m.AgentID, epoch, items, older, maxSeq))
}

func (c *conn) dispatch(m proto.ClientMessage) error {
	verb := "ws:" + m.Type
	if m.Type == "agent.mcp" && m.Action != "" {
		// Signing in to or enabling a server drives the agent; listing them only observes it.
		verb += ".act"
	}
	if m.Type == "cloud.token" && m.Token != "" {
		verb += ".refresh"
	}
	verb = c.workspaceScope(verb)
	if r := c.who.Check(verb, c.asking(m.AgentID), m.Text); r != nil {
		return r
	}
	if done, err := c.resolveMachine(m); done {
		return err
	}
	if m.Type == "agent.prompt" && (m.ReplyTo != nil || len(m.FileIDs) > 0) {
		if !c.who.Has(peer.Own) {
			return errors.New("Only the owner replies and sends files in a bot's chat")
		}
		note, err := c.s.promptNote(m)
		if err != nil {
			if c.sentBefore(m) {
				return nil
			}
			return err
		}
		m.Refs = note.Refs()
	}
	if done, err := c.movePrompt(m); done {
		return err
	}
	if strings.HasPrefix(m.Type, "session.move") {
		return c.moveVerb(m)
	}
	if done, err := c.prompted(m); done {
		return err
	}
	if done, err := c.checkpointed(m); done {
		return err
	}
	if done, err := c.orchestrated(m); done {
		if err != nil {
			return err
		}
		if m.Type != "agent.delegations" && m.Type != "queue.list" {
			c.send(proto.NewAck(m.ID))
		}
		return nil
	}
	switch m.Type {
	case "host.links.list", "host.links.set", "host.links.configure":
		return c.hostLinksVerb(m)
	case "task.bridge", "task.result", "machine.tasks.list", "machine.tasks.set":
		return c.tasksVerb(m)
	case "machine.policy.list", "machine.policy.set":
		return c.machinePolicyVerb(m)
	case "pair.begin":
		return c.pairBegin(m.ID)
	case "permission.resolve":
		agentID := c.asker(m.RequestID)
		if !c.s.Broker.Resolve(m.RequestID, broker.Answer{Decision: m.Decision, Option: m.Option, Message: m.Message, Answers: m.Answers}) {
			return errors.New("Permission request is no longer open")
		}
		c.s.Events.Emit(events.Event{Kind: "answer", Agent: agentID, Principal: c.principal(), Decision: m.Decision})
		c.send(proto.NewAck(m.ID))
		return nil
	case "agent.list":
		c.send(proto.NewAgentList(m.ID, c.s.agents()))
		return nil
	case "project.list":
		c.projectList(m)
		return nil
	case "agent.view":
		c.emitSeen(m.AgentIDs)
		c.s.Agents.SetView(c.key, m.AgentIDs)
		c.viewed(m)
		c.send(proto.NewAck(m.ID))
		return nil
	case "agent.seen":
		c.emitSeen(m.AgentIDs)
		c.s.Agents.MarkSeen(m.AgentIDs)
		c.send(proto.NewAck(m.ID))
		return nil
	case "agent.create":
		c.create(m)
		return nil
	case "agent.providers":
		c.providers(m)
		return nil
	case "skills.list":
		return c.skills(m)
	case "config.set":
		c.configSet(m)
		return nil
	case "host.list", "host.add", "host.edit", "host.remove", "host.retry", "host.install", "host.sign_in":
		return c.host(m)
	case "boat.status", "boat.signin", "boat.signin.cancel", "boat.disconnect", "boat.create", "host.wake", "host.sleep", "host.agent_login", "host.agent_login.cancel":
		return c.boatVerb(m)
	case "cloud.status", "cloud.login", "cloud.cancel", "cloud.logout", "cloud.machines", "cloud.route", "cloud.deleteAccount", "cloud.devices", "cloud.revoke", "cloud.token":
		return c.cloudVerb(m)
	case "automation.save", "automation.enable", "automation.delete", "automation.run":
		return c.automation(m)
	case "board.save", "board.delete", "board.start", "board.move", "board.pick", "board.label", "board.close", "board.reopen", "board.limit", "board.comments", "board.comment", "board.comment.file":
		return c.boardVerb(m)
	case "design.list", "design.get", "design.import", "design.save", "design.folder.create", "design.folder.rename", "design.folder.delete", "design.move":
		return c.designVerb(m)
	case "design.bind", "design.reviewResult":
		return c.designAgentVerb(m)
	case "local.create", "local.rename", "local.delete":
		return c.local(m)
	case "bot.skill.approve", "bot.skill.reject":
		return c.botSkillVerb(m)
	case "draft.accept", "draft.dismiss":
		return c.draftVerb(m)
	case "bot.create", "bot.update", "bot.delete", "bot.open", "bot.thread", "bot.kickoff.retry", "bot.file.read", "bot.file.write":
		return c.botVerb(m)
	case "bot.connector.set", "bot.connector.delete":
		return c.connectorVerb(m)
	case "bot.memory", "bot.memory.set", "bot.memory.suggest", "bot.memory.undo":
		return c.memoryVerb(m)
	case "bot.activity":
		return c.activityVerb(m)
	case "bot.suggestion.dismiss":
		return c.dismissSuggestion(m)
	case "bot.timeline":
		return c.botTimeline(m)
	case "bot.read":
		return c.botRead(m)
	case "bot.attachment":
		return c.botAttachment(m)
	case "bot.attachment.put":
		return c.botAttachmentPut(m)
	case "bot.react", "bot.pin":
		return c.botMark(m)
	case "bot.library":
		return c.botLibrary(m)
	case "bot.stop", "bots.stop":
		return c.botStop(m)
	case "bot.worker.stop", "bot.proof":
		return c.botTask(m)
	case "bot.goal.close":
		return c.closeGoal(m)
	case "bot.tasks.list", "bot.task.detail", "bot.task.activity", "bot.task.comments", "bot.task.comment":
		return c.taskVerb(m)
	case "bot.ticket.hand":
		return c.handTicket(m)
	case "bot.host.open", "bot.host.pull":
		return c.botHostVerb(m)
	case "group.create", "group.update", "group.move", "group.delete":
		return c.groupVerb(m)
	case "template.list", "template.save", "template.delete":
		return c.templateVerb(m)
	case "project.add", "project.remove", "project.set", "worktree.track", "settings.shared":
		return c.registryVerb(m)
	case "project.setup", "project.unbundle", "project.setup.cancel", "project.setup.check":
		return c.setupVerb(m)
	case "project.ignored.list":
		return c.ignoredVerb(m)
	case "terminal.list", "terminal.attach", "terminal.detach", "terminal.input", "terminal.resize", "terminal.create", "terminal.close":
		return c.terminalVerb(m)
	case "ports.list", "port.stop":
		return c.portVerb(m)
	case "browser.result":
		return c.answerBrowser(m)
	case "sim.open":
		return c.simVerb(m)
	case "worktree.create", "worktree.delete", "worktree.inspect", "branch.list", "account.list", "agent.account":
		return c.workspaceVerb(m)
	case "git.status", "git.watch", "git.diff", "git.log", "git.commit", "git.stage", "git.discard", "git.commit.create", "git.push", "git.pull", "git.compare":
		return c.gitVerb(m)
	case "gh.status", "gh.pr", "gh.prs", "gh.pr.create", "gh.pr.merge", "gh.pr.ready", "gh.thread.reply", "gh.thread.resolve":
		return c.ghVerb(m)
	case "fs.list", "fs.read", "fs.search", "attach.put":
		return c.filesVerb(m)
	case "push.register", "push.activity", "push.prefs", "push.unregister", "push.test":
		return c.pushVerb(m)
	case "worktree.rename":
		if c.s.Names == nil {
			return errors.New("Names are off")
		}
		if _, ok := c.workspaceTree(m.Path); !ok && !c.who.Has(peer.Own) {
			// Its retitle reaches every terminal under the path.
			c.send(proto.NewErrorCode(m.ID, proto.CodeNotATree, "This folder isn't in a project on your "+machine.Word))
			return nil
		}
		if err := c.renameWorktree(m.Path, m.Title); err != nil {
			return err
		}
		c.send(proto.NewAck(m.ID))
		return nil
	}
	a, err := c.s.Agents.Get(m.AgentID)
	if err != nil && m.Type == "agent.timeline" && c.s.Orch != nil {
		// A session no longer running reads as the store kept it.
		if items, _ := c.s.Orch.Store().Items(m.AgentID); len(items) > 0 {
			t := timeline.New()
			t.Load(items)
			c.sendTimeline(m, t)
			return nil
		}
	}
	if err != nil {
		return err
	}
	switch m.Type {
	case "agent.timeline":
		c.sendTimeline(m, a.Timeline)
		return nil
	case "agent.prompt":
		err = a.Driver().Prompt(m.Text)
	case "agent.interrupt":
		err = a.Driver().Interrupt()
	case "agent.send_now":
		if n, ok := a.Driver().(agent.SendNower); ok {
			err = n.SendNow()
		} else {
			err = errors.New("This agent takes a message only after its current step")
		}
	case "agent.compact":
		err = a.Driver().Compact()
	case "agent.settings":
		err = launch.Switch(a, m.Model, m.Effort, m.Options, m.Access)
	case "agent.commands":
		// Claude takes a while to list them; the conn's other messages don't wait.
		go func() {
			list, err := a.Driver().Commands()
			if err != nil {
				c.send(errorReply(m.ID, err))
				return
			}
			c.send(proto.NewAgentCommands(m.ID, a.ID(), list))
		}()
		return nil
	case "agent.mcp":
		lister, ok := a.Driver().(agent.McpLister)
		if !ok {
			return errors.New("This agent can't list its MCP servers")
		}
		// Codex takes a while to list them, and a reconnect to make one; the conn's other messages don't wait.
		go func() {
			var url string
			var err error
			if m.Action != "" {
				url, err = lister.McpAct(m.Action, m.Server)
			}
			var servers []proto.McpServer
			if err == nil {
				servers, err = lister.Mcp()
			}
			if err != nil {
				c.send(errorReply(m.ID, err))
				return
			}
			c.send(proto.NewAgentMcp(m.ID, a.ID(), servers, url))
		}()
		return nil
	case "agent.btw":
		asker, ok := a.Driver().(agent.SideAsker)
		if !ok {
			return errors.New("This agent can't take a side question")
		}
		// The answer takes a model call; the conn's other messages don't wait.
		go func() {
			answer, err := asker.Btw(m.Text)
			if err != nil {
				c.send(errorReply(m.ID, err))
				return
			}
			c.send(proto.NewAgentBtw(m.ID, a.ID(), answer))
		}()
		return nil
	case "agent.suggest":
		if c.s.Launch == nil {
			return errors.New("Suggestions are off")
		}
		go func() {
			text, err := c.s.Launch.Suggest(a)
			if err != nil {
				c.send(errorReply(m.ID, err))
				return
			}
			c.send(proto.NewAgentSuggestion(m.ID, a.ID(), text))
		}()
		return nil
	case "agent.remote_control":
		// Turning it on registers the session with claude.ai; the conn's other messages don't wait.
		go func() {
			url, err := a.RemoteControl(m.Enabled)
			if err != nil {
				c.send(errorReply(m.ID, err))
				return
			}
			c.send(proto.NewAgentRemoteControl(m.ID, a.ID(), url))
		}()
		return nil
	case "agent.retitle":
		return c.regenerate(a, m.ID)
	case "agent.close":
		a.Driver().Close()
	case "agent.pin":
		a.SetPinned(m.Pinned)
	}
	if err != nil {
		return err
	}
	c.send(proto.NewAck(m.ID))
	return nil
}
