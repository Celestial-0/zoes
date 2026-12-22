package ops

import (
	"bufio"
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"pocketd/internal/accounts"
	"sync"
	"sync/atomic"
	"time"

	"pocketd/internal/devices"
	"pocketd/internal/hostop"
	"pocketd/internal/owners"
	"pocketd/internal/pairing"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
	"pocketd/internal/sysstat"
	"pocketd/internal/terminal"
	"pocketd/internal/voice"
)

type Msg struct {
	Pinned   bool             `json:"pinned,omitempty"`
	Busy     bool             `json:"busy,omitempty"`
	MoveHeld []proto.MoveHeld `json:"moveHeld,omitempty"`
	Op       string           `json:"op,omitempty"`
	Ev       string           `json:"ev,omitempty"`
	ID       string           `json:"id,omitempty"`
	Cmd      string           `json:"cmd,omitempty"`
	Args     []string         `json:"args,omitempty"`
	Cwd      string           `json:"cwd,omitempty"`
	Env      []string         `json:"env,omitempty"`
	Cols     int              `json:"cols,omitempty"`
	Rows     int              `json:"rows,omitempty"`
	TTY      bool             `json:"tty,omitempty"`
	Text     string           `json:"text,omitempty"`
	Data     []byte           `json:"data,omitempty"`
	Code     int              `json:"code,omitempty"`
	Items    []terminal.Info  `json:"items,omitempty"`
	Error    string           `json:"error,omitempty"`
	Key      string           `json:"key,omitempty"`
	// ErrorCode is for callers that act on an error; Code is an exit code.
	ErrorCode string           `json:"errorCode,omitempty"`
	Devices   []devices.Device `json:"devices,omitempty"`
	Pair      *pairing.Offer   `json:"pair,omitempty"`
	Status    *Status          `json:"status,omitempty"`
	// Cloud answers the cloud.* ops. cloud.login takes API, and Force to sign in over a live sign-in.
	Cloud *Cloud `json:"cloud,omitempty"`
	API   string `json:"api,omitempty"`
	Force bool   `json:"force,omitempty"`
	// Procs asks stats to list the processes too.
	Procs bool           `json:"procs,omitempty"`
	Stats *sysstat.Stats `json:"stats,omitempty"`
	// Local is the Local a spawned Terminal belongs to.
	Local string `json:"local,omitempty"`
	// Login spawns the host's login shell in its login env, running Argv in it when set.
	Login bool     `json:"login,omitempty"`
	Argv  []string `json:"argv,omitempty"`
	// Agent is the provider Argv runs, Cmd being a shell, so it starts on its Project's account.
	Agent  string `json:"agent,omitempty"`
	SignIn bool   `json:"-"`
	// The rest are exec's and fs.*'s.
	Stdin     []byte         `json:"stdin,omitempty"`
	TimeoutMs int            `json:"timeoutMs,omitempty"`
	Stdout    []byte         `json:"stdout,omitempty"`
	Stderr    []byte         `json:"stderr,omitempty"`
	Path      string         `json:"path,omitempty"`
	From      string         `json:"from,omitempty"`
	To        string         `json:"to,omitempty"`
	Max       int64          `json:"max,omitempty"`
	Create    bool           `json:"create,omitempty"`
	Parents   bool           `json:"parents,omitempty"`
	Recursive bool           `json:"recursive,omitempty"`
	Entries   []hostop.Entry `json:"entries,omitempty"`
	Exists    bool           `json:"exists,omitempty"`
	Dir       bool           `json:"dir,omitempty"`
	Size      int64          `json:"size,omitempty"`
	Mtime     int64          `json:"mtime,omitempty"`
	Truncated bool           `json:"truncated,omitempty"`
	Trashed   string         `json:"trashed,omitempty"`
	// Offset is where fs.read starts.
	Offset int64 `json:"offset,omitempty"`
	// Names asks env.get for these variables, and Values answers with those set.
	Names  []string          `json:"names,omitempty"`
	Values map[string]string `json:"values,omitempty"`
	// Roots, Name and MaxDepth ask fs.find; Path answers it.
	Roots    []string `json:"roots,omitempty"`
	Name     string   `json:"name,omitempty"`
	MaxDepth int      `json:"maxDepth,omitempty"`
	// Port is the port port.dial opens a tunnel to.
	Port int `json:"port,omitempty"`
	// Token is auth's owner token.
	Token    string             `json:"token,omitempty"`
	Accounts []accounts.Account `json:"accounts,omitempty"`
	// AutoSwitch is whether an agent at its account's limit moves to another, on an accounts reply.
	AutoSwitch *bool `json:"autoSwitch,omitempty"`
	// Trees answers worktree.subagents.
	Trees []Tree `json:"trees,omitempty"`
	// Cached: the client holds this conn's last reply to the same request.
	Cached bool `json:"cached,omitempty"`
	// Unchanged: that reply still stands.
	Unchanged bool `json:"unchanged,omitempty"`
	key       *[32]byte
}

// Tree is a subagent's worktree, on this machine or, with Host, on a host it
// links to. A worktree at Path made after Since, in Unix milliseconds on the
// machine holding it, is a newer one.
type Tree struct {
	Host  string `json:"host,omitempty"`
	Path  string `json:"path"`
	Since int64  `json:"since"`
}

type Conn struct {
	mu   sync.Mutex
	conn net.Conn
	enc  *json.Encoder
	dec  *json.Decoder
	// br is what dec reads from; a raw handoff needs it with dec's buffered bytes.
	br   *bufio.Reader
	sent *sentHashes
}

func newConn(c net.Conn) *Conn {
	br := bufio.NewReader(c)
	return &Conn{conn: c, enc: json.NewEncoder(c), dec: json.NewDecoder(br), br: br, sent: newSentHashes()}
}

func Dial(path string) (*Conn, error) {
	c, err := net.Dial("unix", path)
	if err != nil {
		return nil, err
	}
	return newConn(c), nil
}

func (c *Conn) Send(m Msg) error {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.enc.Encode(m)
}

func (c *Conn) Recv() (Msg, error) {
	var raw json.RawMessage
	if err := c.dec.Decode(&raw); err != nil {
		return Msg{}, err
	}
	var m Msg
	if err := json.Unmarshal(raw, &m); err != nil {
		return m, err
	}
	if cacheable[m.Op] {
		m.key = requestKey(raw)
	}
	return m, nil
}

func (c *Conn) Close() error { return c.conn.Close() }

func Listen(path string) (net.Listener, error) {
	if err := os.MkdirAll(filepath.Dir(path), 0o700); err != nil {
		return nil, err
	}
	os.Remove(path)
	ln, err := net.ListenUnix("unix", &net.UnixAddr{Name: path, Net: "unix"})
	if err != nil {
		return nil, err
	}
	if err := os.Chmod(path, 0o600); err != nil {
		ln.Close()
		return nil, err
	}
	return keep(path, ln), nil
}

type Server struct {
	LinkTask       func(context.Context, string, []byte) ([]byte, error)
	MoveCheckpoint func(context.Context) error
	MoveMetadata   func(string, string, bool) error
	MoveBusy       func(context.Context, string) (bool, error)
	MoveStop       func(context.Context, string) error
	MoveClose      func(context.Context, string) error
	MoveGuard      func(context.Context, string, string, string) ([]proto.MoveHeld, error)
	Terminals      *terminal.Manager
	Spawn          func(Msg) (*terminal.Terminal, error)
	Hook           func(ctx context.Context, who peer.Principal, m Msg) ([]byte, error)
	// Pipe serves the conn of `pocketd pipe` until it closes. An error refuses it.
	Pipe    func(ctx context.Context, who peer.Principal, m Msg, c *Conn) error
	Devices *devices.Store
	// Kick closes a revoked device's live phone sockets.
	Kick    func(id, reason string)
	Pairing *pairing.Manager
	// Host is the tailnet ip:port a phone pairs with; false when Tailscale is off.
	Host    func() (string, bool)
	MacName string
	// WS serves the conns that open with an HTTP request: the owner's WebSocket.
	WS http.Handler
	// PeekTimeout closes a conn that sends nothing; zero means defaultPeekTimeout.
	PeekTimeout time.Duration
	// AskOpen reports whether the agent in a Terminal waits on the user.
	AskOpen func(terminalID string) bool
	Status  func() Status
	// LaunchExit gets `pocketd hook exit` from a create's wrapper.
	LaunchExit func(terminalID, phase string, status int)
	ConfigSet  func(key, value string) error
	// GitHubToken answers `pocketd git-credential`: the bots' GitHub App's token for a repository ("owner/name").
	GitHubToken func(ctx context.Context, repo string) (string, error)
	// BotSession is the session running in a Terminal, which says whether a PTY peer asking for a
	// github-token is a Bot and which repository is its own; nil leaves every PTY peer refused.
	BotSession func(terminalID string) peer.BotSession
	// GuardMismatch gets a guard's report that a hook claimed run with a session or claude the run's record doesn't
	// name; pocketd checks it against the record before telling anyone. nil drops reports.
	GuardMismatch func(who peer.Principal, run, sessionID string, pid int)
	// Upgrade execs pocketd's binary on disk. It returns only on failure;
	// on success the caller sees the socket close.
	Upgrade func() error
	// LoginEnv is what exec and fs.list run git with; nil means pocketd's own.
	LoginEnv func() []string
	// TrashDir is where fs.trash puts things on an OS without a trash.
	TrashDir string
	// Owners are the tokens a TCP peer sends in auth to become the owner.
	Owners *owners.Store
	// Accounts answers the accounts.* ops; nil refuses them.
	Accounts func(ctx context.Context, m Msg) Msg
	// Voice answers the voice.* ops; nil refuses them.
	Voice *voice.Voice
	// Cloud answers the cloud.* ops; nil refuses them. It is called in the order the ops arrive, so a cancel can't
	// overtake the login before it, and the func it returns does what may wait on the network.
	Cloud func(m Msg) func(ctx context.Context) Msg
	// SubagentWorktrees answers worktree.subagents; nil refuses it.
	SubagentWorktrees func(path string) ([]Tree, error)
	// Ports and Own gate port.dial: a port is dialled only when Ports lists it and Own, the ports pocketd listens on
	// itself, doesn't. A nil either refuses every port.dial.
	Ports interface {
		Dialable(port int) ([]proto.Port, error)
	}
	Own func() []int
	// SimTunnel serves this machine's simulators and devices on a conn sim.dial gave up to it; nil refuses them.
	SimTunnel func(c net.Conn)

	tunnels atomic.Int32
}

func (s *Server) asking(id string) string {
	if s.AskOpen != nil && s.AskOpen(id) {
		return id
	}
	return ""
}

// botSession is the session running in the Terminal a PTY peer sits in; an empty one is no Bot.
func (s *Server) botSession(terminalID string) peer.BotSession {
	if s.BotSession == nil || terminalID == "" {
		return peer.BotSession{}
	}
	return s.BotSession(terminalID)
}

// check refuses m unless who may run it, and logs a refused github-token, which is otherwise invisible:
// git hides a credential helper's failure, so the bot that ran the push sees only "could not read
// Username". The peer kind and the session id go in the log, never a token.
func (s *Server) check(who peer.Principal, m Msg) *peer.Refusal {
	r := s.allow(who, m)
	if r != nil && m.Op == "github-token" {
		log.Printf("ops: github-token for %q refused to a %s peer, session %q: %s", m.Text, who.Kind, who.Terminal, r.Message)
	}
	return r
}

// allow is the scope gate. github-token is the one op a PTY peer runs without the owner scope, and only
// a bot's own terminal, for its own checkout's repository.
func (s *Server) allow(who peer.Principal, m Msg) *peer.Refusal {
	if m.Op == "guard-mismatch" && who.Kind == peer.PTY {
		return nil // any guard may report; pocketd trusts only its own record
	}
	if m.Op == "github-token" && who.Kind == peer.PTY {
		return peer.BotToken(who, m.Text, s.botSession(who.Terminal))
	}
	return who.Check("ops:"+m.Op, s.asking(m.ID), m.Text)
}

func (s *Server) Serve(ln net.Listener) error {
	ws := newChanListener(ln.Addr())
	defer ws.Close()
	if s.WS != nil {
		hs := &http.Server{Handler: s.WS, ReadHeaderTimeout: authWindow, ConnContext: func(ctx context.Context, c net.Conn) context.Context {
			return peer.With(ctx, c.(*sniffed).who)
		}}
		go hs.Serve(ws)
	}
	for {
		c, err := ln.Accept()
		if err != nil {
			return err
		}
		go s.route(c, ws)
	}
}

func (s *Server) route(c net.Conn, ws *chanListener) {
	sc, first, err := sniff(c, s.principal(c), cmp.Or(s.PeekTimeout, defaultPeekTimeout))
	switch {
	case err != nil:
		c.Close()
	case first == 'G' && s.WS != nil:
		ws.hand(sc)
	case sc.who.Kind == peer.None:
		s.handle(newConn(newPreauth(sc)), sc.who)
	default:
		s.handle(newConn(sc), sc.who)
	}
}

// principal fails closed: a socket peer it can't identify is a PTY peer of no
// Terminal, and a TCP peer is no one until it sends an owner token.
func (s *Server) principal(c net.Conn) peer.Principal {
	uc, ok := c.(*net.UnixConn)
	if !ok {
		return peer.Principal{}
	}
	pid, err := peer.PID(uc)
	if err != nil {
		return peer.Principal{Kind: peer.PTY, Scopes: peer.PTYScopes}
	}
	return peer.Classify(pid, s.Terminals.Roots())
}

// owner is the id of token, for a conn that may become the owner by it.
func (s *Server) owner(who peer.Principal, token string) (string, bool) {
	if !peer.MayAuth(who) || s.Owners == nil {
		return "", false
	}
	o, ok := s.Owners.Lookup(token)
	return o.ID, ok
}

func refused(id string, err error) Msg {
	return Msg{Ev: "error", ID: id, Error: err.Error(), ErrorCode: peer.CodeOf(err)}
}

func (s *Server) spawn(m Msg) (*terminal.Terminal, error) {
	if s.Spawn != nil {
		return s.Spawn(m)
	}
	return s.Terminals.Spawn(terminal.Spec{Cmd: m.Cmd, Args: m.Args, Cwd: m.Cwd, Env: m.Env, Cols: m.Cols, Rows: m.Rows, Local: m.Local})
}

func (s *Server) handle(c *Conn, who peer.Principal) {
	ctx, cancel := context.WithCancel(context.Background())
	var detaches []func()
	defer func() {
		cancel()
		for _, d := range detaches {
			d()
		}
		c.Close()
	}()
	for {
		m, err := c.Recv()
		if err != nil {
			return
		}
		if m.Op == "auth" {
			o, ok := s.owner(who, m.Token)
			if !ok {
				c.Send(Msg{Ev: "error", Error: "not an owner token", ErrorCode: proto.CodeNotPaired})
				return
			}
			who = peer.OwnerByToken(o)
			if p, ok := c.conn.(*preauth); ok {
				p.authed()
			}
			go s.Owners.Watch(ctx, o, func() { c.Close() })
			c.Send(Msg{Ev: "ok"})
			continue
		}
		if r := s.check(who, m); r != nil {
			c.Send(refused(m.ID, r))
			continue
		}
		switch m.Op {
		case "link.task":
			if s.LinkTask == nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: "direct links unavailable"})
				continue
			}
			go func() {
				data, err := s.LinkTask(ctx, m.Key, m.Data)
				if err != nil {
					c.Send(refused(m.ID, err))
					return
				}
				c.Send(Msg{Ev: "link.task", ID: m.ID, Data: data})
			}()
			continue
		case "list":
			c.Reply(m, Msg{Ev: "terminals", Items: s.Terminals.List()})
			continue
		case "spawn":
			t, err := s.spawn(m)
			if err != nil {
				c.Send(Msg{Ev: "error", Error: err.Error()})
				continue
			}
			c.Send(Msg{Ev: "spawned", ID: t.Info().ID})
			continue
		case "status":
			if s.Status == nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: "status unsupported"})
				continue
			}
			st := s.Status()
			c.Send(Msg{Ev: "status", ID: m.ID, Status: &st})
			continue
		case "hook":
			if s.Hook == nil {
				c.Send(Msg{Ev: "error", Error: "hooks unsupported"})
				continue
			}
			go func() {
				data, err := s.Hook(ctx, who, m)
				if err != nil {
					c.Send(refused(m.ID, err))
					return
				}
				c.Send(Msg{Ev: "hook", Data: data})
			}()
			continue
		case "pipe":
			if s.Pipe == nil {
				c.Send(Msg{Ev: "error", Error: "pipes unsupported"})
				continue
			}
			if err := s.Pipe(ctx, who, m, c); err != nil {
				c.Send(refused(m.ID, err))
			}
			return
		case "sim.dial":
			if s.simDial(c, m) {
				return
			}
			continue
		case "port.dial":
			if s.portDial(c, m) {
				return
			}
			continue
		case "guard-mismatch":
			if s.GuardMismatch != nil {
				s.GuardMismatch(who, m.ID, m.Text, m.Code)
			}
			c.Send(Msg{Ev: "ok"})
			continue
		case "launch-exit":
			if who.Terminal != m.ID {
				c.Send(refused(m.ID, &peer.Refusal{Code: proto.CodeNotOwnTerminal, Message: "launch exits are accepted only from the Terminal itself"}))
				continue
			}
			if s.LaunchExit != nil {
				s.LaunchExit(m.ID, m.Text, m.Code)
			}
			c.Send(Msg{Ev: "ok"})
			continue
		case "upgrade":
			if s.Upgrade == nil {
				c.Send(Msg{Ev: "error", Error: "upgrade unsupported"})
				continue
			}
			if err := s.Upgrade(); err != nil {
				c.Send(Msg{Ev: "error", Error: err.Error()})
			}
			continue
		case "config-set":
			if s.ConfigSet == nil {
				c.Send(Msg{Ev: "error", Error: "config unsupported"})
				continue
			}
			if err := s.ConfigSet(m.Key, m.Text); err != nil {
				c.Send(Msg{Ev: "error", Error: err.Error()})
				continue
			}
			c.Send(Msg{Ev: "ok"})
			continue
		case "github-token":
			if s.GitHubToken == nil {
				c.Send(Msg{Ev: "error", Error: "github tokens unsupported"})
				continue
			}
			// Minting a token waits on GitHub.
			go func() {
				tok, err := s.GitHubToken(ctx, m.Text)
				if err != nil {
					c.Send(Msg{Ev: "error", Error: err.Error()})
					return
				}
				c.Send(Msg{Ev: "github-token", Text: tok})
			}()
			continue
		case "accounts", "accounts.usage", "accounts.signin", "accounts.rename", "accounts.default", "accounts.signout", "accounts.remove", "accounts.switch", "accounts.autoswitch":
			if s.Accounts == nil {
				c.Send(Msg{Ev: "error", Error: "accounts unsupported"})
				continue
			}
			// Usage and signing out wait on the network.
			go func() { c.Send(s.Accounts(ctx, m)) }()
			continue
		case "voice.check", "voice.start", "voice.heard", "voice.stop", "voice.cancel":
			if s.Voice == nil {
				c.Send(Msg{Ev: "error", Error: "voice unsupported"})
				continue
			}
			// Starting waits on claude, and stopping on its transcript.
			go func() { c.Send(s.voiceOp(ctx, m.Op)) }()
			continue
		case "cloud.status", "cloud.login", "cloud.logout", "cloud.cancel":
			if s.Cloud == nil {
				c.Send(Msg{Ev: "error", Error: "cloud unsupported"})
				continue
			}
			// A login asks the api for its code first.
			run := s.Cloud(m)
			go func() { c.Send(run(ctx)) }()
			continue
		case "devices", "devices.rename", "devices.revoke":
			c.Send(s.deviceOp(m))
			continue
		case "pair.begin":
			s.pairBegin(ctx, c, m)
			continue
		case "owner.revokeSelf":
			if who.TokenID == "" {
				c.Send(Msg{Ev: "error", Error: "only a conn that sent an owner token can revoke it"})
				continue
			}
			if _, err := s.Owners.Revoke(who.TokenID); err != nil {
				c.Send(Msg{Ev: "error", Error: err.Error()})
				continue
			}
			c.Send(Msg{Ev: "ok"})
			return
		case "worktree.subagents":
			if s.SubagentWorktrees == nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: "worktree.subagents unsupported"})
				continue
			}
			go func() {
				trees, err := s.SubagentWorktrees(m.Path)
				if err != nil {
					c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
					return
				}
				c.Send(Msg{Ev: m.Op, ID: m.ID, Trees: trees})
			}()
			continue
		case "stats":
			go func() {
				st, err := sysstat.Read(m.Procs)
				if err != nil {
					c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
					return
				}
				if s.Host != nil {
					if host, ok := s.Host(); ok {
						st.Net.Tailnet, _, _ = net.SplitHostPort(host)
					}
				}
				c.Send(Msg{Ev: "stats", ID: m.ID, Stats: &st})
			}()
			continue
		case "session.move.checkpoint":
			go func() {
				if s.MoveCheckpoint == nil {
					c.Send(Msg{Ev: "error", ID: m.ID, Error: "Session moves aren't available"})
					return
				}
				if err := s.MoveCheckpoint(ctx); err != nil {
					c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
					return
				}
				c.Send(Msg{Ev: m.Op, ID: m.ID})
			}()
			continue
		case "session.move.metadata":
			if s.MoveMetadata == nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: "Session moves aren't available"})
				continue
			}
			if err := s.MoveMetadata(m.Agent, m.Text, m.Pinned); err != nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
			} else {
				c.Send(Msg{Ev: m.Op, ID: m.ID})
			}
			continue
		case "session.move.busy", "session.move.stop", "session.move.close":
			go func() {
				var busy bool
				var err error
				if m.Op == "session.move.busy" && s.MoveBusy != nil {
					busy, err = s.MoveBusy(ctx, m.Agent)
				} else if m.Op == "session.move.stop" && s.MoveStop != nil {
					err = s.MoveStop(ctx, m.Agent)
				} else if m.Op == "session.move.close" && s.MoveClose != nil {
					err = s.MoveClose(ctx, m.Agent)
				} else {
					err = errors.New("Session moves aren't available")
				}
				if err != nil {
					c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
					return
				}
				c.Send(Msg{Ev: m.Op, ID: m.ID, Busy: busy})
			}()
			continue
		case "session.move.guard":
			if s.MoveGuard == nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: "Session moves aren't available"})
				continue
			}
			go func() {
				held, err := s.MoveGuard(ctx, m.Agent, m.Key, m.Cmd)
				if err != nil {
					c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
					return
				}
				c.Send(Msg{Ev: m.Op, ID: m.ID, MoveHeld: held})
			}()
			continue
		case "exec", "fs.list", "fs.stat", "fs.read", "env.get", "fs.realpath", "fs.find", "fs.fingerprint", "git.origin":
			go func() { c.Reply(m, s.hostOp(ctx, m)) }()
			continue
		case "fs.write", "fs.append", "fs.mkdir", "fs.rename", "fs.remove", "fs.trash":
			go func() { c.Send(s.hostOp(ctx, m)) }()
			continue
		}
		t := s.Terminals.Get(m.ID)
		if t == nil {
			// A closing terminal is listed until it ends, so a client may close it again once it is gone.
			if m.Op != "close" {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: "no such terminal"})
			}
			continue
		}
		switch m.Op {
		case "attach":
			detach, err := attach(c, t, m)
			if err != nil {
				c.Send(Msg{Ev: "error", ID: m.ID, Error: err.Error()})
				continue
			}
			detaches = append(detaches, detach)
		case "input":
			t.Write(m.Data)
		case "prompt":
			if err := t.Prompt(m.Text); err != nil {
				c.Send(refused(m.ID, err))
			}
		case "resize":
			t.Resize(m.Cols, m.Rows)
		case "screen":
			c.Send(Msg{Ev: "screen", ID: m.ID, Text: t.Screen()})
		case "close":
			t.Close()
		default:
			c.Send(Msg{Ev: "error", ID: m.ID, Error: "unknown op " + m.Op})
		}
	}
}

// attach sends the snapshot before any event. Events arrive from the moment
// Attach subscribes, before the snapshot can be sent, so they wait in pending.
func attach(c *Conn, t *terminal.Terminal, m Msg) (func(), error) {
	var mu sync.Mutex
	var pending []Msg
	ready := false
	snap, detach, err := t.Attach(m.TTY, func(e terminal.Event) {
		ev := Msg{Ev: e.Kind, ID: m.ID, Data: e.Data, Cols: e.Cols, Rows: e.Rows, Code: e.Code, Text: e.Text}
		mu.Lock()
		defer mu.Unlock()
		if !ready {
			pending = append(pending, ev)
			return
		}
		c.Send(ev)
	})
	if err != nil {
		return nil, err
	}
	info := t.Info()
	mu.Lock()
	defer mu.Unlock()
	c.Send(Msg{Ev: "snapshot", ID: m.ID, Cols: info.Cols, Rows: info.Rows, Data: snap})
	for _, ev := range pending {
		c.Send(ev)
	}
	ready = true
	return detach, nil
}
