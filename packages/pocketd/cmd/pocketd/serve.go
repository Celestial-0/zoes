package main

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"log"
	"net"
	"net/netip"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"pocketd/internal/accounts"
	"runtime"
	"runtime/debug"
	"slices"
	"strconv"
	"strings"
	"sync/atomic"
	"syscall"
	"time"

	"pocketd/internal/agent"
	"pocketd/internal/automation"
	"pocketd/internal/awake"
	"pocketd/internal/board"
	"pocketd/internal/boat"
	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/botwake"
	"pocketd/internal/broker"
	"pocketd/internal/cliskill"
	"pocketd/internal/cloud"
	"pocketd/internal/config"
	"pocketd/internal/crashreport"
	"pocketd/internal/daemon"
	"pocketd/internal/design"
	"pocketd/internal/designagent"
	"pocketd/internal/devices"
	"pocketd/internal/events"
	"pocketd/internal/fsview"
	"pocketd/internal/ghapp"
	"pocketd/internal/github"
	"pocketd/internal/gitview"
	"pocketd/internal/handoff"
	"pocketd/internal/holder"
	"pocketd/internal/host"
	"pocketd/internal/hostlink"
	"pocketd/internal/hostop"
	"pocketd/internal/hub"
	"pocketd/internal/launch"
	"pocketd/internal/launchagent"
	"pocketd/internal/locals"
	"pocketd/internal/lock"
	"pocketd/internal/logfile"
	"pocketd/internal/machinepolicy"
	sessionmove "pocketd/internal/move"
	"pocketd/internal/names"
	"pocketd/internal/ops"
	"pocketd/internal/orch"
	"pocketd/internal/owners"
	"pocketd/internal/pairing"
	"pocketd/internal/peer"
	"pocketd/internal/ports"
	"pocketd/internal/proc"
	"pocketd/internal/projectsetup"
	"pocketd/internal/proto"
	"pocketd/internal/providers"
	"pocketd/internal/push"
	"pocketd/internal/reach"
	"pocketd/internal/registry"
	"pocketd/internal/secrets"
	"pocketd/internal/service"
	"pocketd/internal/sharework"
	"pocketd/internal/shellenv"
	"pocketd/internal/sim"
	"pocketd/internal/skills"
	"pocketd/internal/state"
	"pocketd/internal/statedb"
	"pocketd/internal/terminal"
	"pocketd/internal/tidyup"
	"pocketd/internal/voice"
	"pocketd/internal/workspace"
	"pocketd/internal/worktree"
	"pocketd/internal/wsserver"
)

func serve(sock, handed string) error {
	home := config.Home()
	var inherited handoff.File
	var err error
	if handed != "" {
		if inherited, err = handedDown(home, handed); err != nil {
			return err
		}
	}
	launchd := os.Getenv("XPC_SERVICE_NAME") == config.Label()
	var retired bool
	var retireErr error
	if launchd {
		retired, retireErr = service.Retire(config.HostLabel(), home)
	}
	var held *lock.Lock
	if inherited.LockFD > 0 {
		held = lock.Adopt(inherited.LockFD, home)
	} else if held, err = acquire(home, retired); err != nil {
		return err
	}
	defer held.Close()
	legacy := home
	home, moveErr := config.MoveLegacyHome(home)
	if home != legacy && os.Getenv("POCKETD_SOCK") == "" {
		sock = config.Sock()
	}
	// Read under the lock, so a start that loses it leaves the file to the one that holds it.
	if handed == "" {
		inherited, _ = handedDown(home, "")
	}
	logPath := filepath.Join(home, "logs", "pocketd.log")
	logs, err := logfile.Open(logPath, 5<<20, 1)
	if err != nil {
		return err
	}
	defer logs.Close()
	log.SetOutput(logs)
	detachConsole()
	switch {
	case retireErr != nil:
		log.Printf("service: retiring %s: %v", config.HostLabel(), retireErr)
	case retired:
		log.Printf("service: retired %s, which ran this home's bin/pocketd", config.HostLabel())
	}
	switch {
	case moveErr != nil:
		log.Printf("home: moving %s to %s: %v", legacy, home, moveErr)
	case home != legacy:
		log.Printf("home: moved %s to %s", legacy, home)
	}
	db, err := statedb.Open(home)
	if err != nil {
		return fmt.Errorf("pocketd.db: %w", err)
	}
	defer db.Close()
	moves := config.Moved()
	if err := rehome(db, moves); err != nil {
		log.Printf("home: pointing paths at the moved home: %v", err)
	}
	started := time.Now()
	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGTERM, syscall.SIGINT)
	defer stop()

	evs, err := events.Open(home)
	if err != nil {
		log.Printf("events: %v; serving without them", err)
	}
	defer evs.Close()
	if launchd {
		// Before the version line goes in, as the cut would race it.
		capLaunchdLog(home)
		go func() {
			t := time.NewTicker(10 * time.Minute)
			defer t.Stop()
			for {
				select {
				case <-ctx.Done():
					return
				case <-t.C:
					capLaunchdLog(home)
				}
			}
		}()
	}
	if launchd && config.Release() {
		// The bundled plist can't name a log path under ~, so launchd drops stderr.
		if f, err := os.OpenFile(filepath.Join(home, "logs", "launchd.log"), os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o600); err == nil {
			// crashreport tags each crash after this line with this version, and with no consent until the desktop states it.
			fmt.Fprintf(f, "pocketd %s\n", versionString())
			debug.SetCrashOutput(f, debug.CrashOptions{})
			f.Close()
		}
	}
	evs.Emit(events.Event{Kind: "start", Version: versionString(), PID: os.Getpid(), Service: &launchd})
	if user, err := os.UserHomeDir(); err == nil {
		if err := cliskill.Refresh(user); err != nil {
			log.Printf("skill: %v", err)
		}
	}
	defer func() {
		reason := "error"
		if ctx.Err() != nil {
			reason = "signal"
		}
		evs.Emit(events.Event{Kind: "stop", Reason: reason})
	}()

	devs, err := devices.Open(db, "")
	if err != nil {
		return fmt.Errorf("devices: %w", err)
	}
	cfg, err := config.Load(db, devs.EnsureLegacy)
	if err != nil {
		return err
	}
	exe, err := os.Executable()
	if err != nil {
		return err
	}
	reg, err := registry.Open(db)
	if err != nil {
		return err
	}
	// The bot store holds the bots, groups and runs; a deleted one's folder goes to the Trash.
	botStore := botstore.Open(db, filepath.Join(home, "state"), func(path string) error {
		_, err := hostop.Trash(path, filepath.Join(home, "trash"))
		return err
	})
	// One secret store per process: the file fallback keeps one lock, and the Linux probe runs once.
	secretStore := secrets.Open(filepath.Join(home, "state"))
	// An open proposal closes as expired after 14 days; clients hear of it with the next draft.list.
	go botStore.ExpireDraftsEvery(ctx, time.Hour, func() int64 { return time.Now().UnixMilli() })
	h := hub.New()
	d := &daemon.Daemon{
		Terminals: terminal.NewManager(),
		Agents:    agent.NewRegistry(h),
		Broker:    broker.New(h),
		Home:      config.Home(),
		Exe:       exe,
		Sock:      sock,
		Registry:  reg,
	}
	if runtime.GOOS != "windows" {
		d.Terminals.Holder = &holder.Starter{Exe: exe, Dir: holder.Dir(home)}
	}
	d.Capture = func() shellenv.Result {
		shell := shellenv.LoginShell()
		return shellenv.Capture(ctx, shell, shellenv.Base(os.Environ(), shell), 5*time.Second)
	}
	mon := host.NewMonitor()
	kick := make(chan struct{}, 1)
	hostname, _ := os.Hostname()
	pushes, err := push.Open(db)
	if err != nil {
		log.Printf("push: %v; no phone is registered for pushes", err)
	}
	notifier := &push.Notifier{Store: pushes, Agents: d.Agents, Broker: d.Broker, Mac: hostname, Events: evs}
	settings, err := config.NewSettings(db)
	if err != nil {
		return err
	}
	var consent *crashreport.Consent
	if launchd && config.Release() {
		consent = crashreport.NewConsent(home)
	}
	o, err := openOrchestrator(home, settings, d.Agents, h, inherited.MCPFD)
	if err != nil {
		return fmt.Errorf("orchestrator.db: %w", err)
	}
	keepBotChats(botStore, o.store, o.sink, o.engine)
	d.Broker.Bot = botAsking(botStore)
	if err := o.store.DropAsks(); err != nil {
		log.Printf("orch: asks left open: %v", err)
	}
	d.Broker.OnAsk = func(req proto.PermissionRequest) {
		notifier.Ask(req)
		// A member's request shows on its chain root, but the orchestrator tracks it on the member that asked.
		asked := req
		asked.AgentID = broker.Asker(req)
		o.ask(asked)
		o.host.RecordAsk(req, "")
		botStore.Touch()
	}
	d.Broker.OnClose = func(req proto.PermissionRequest, answer string, choices map[string]string) {
		asked := req
		asked.AgentID = broker.Asker(req)
		o.engine.AskClosed(asked.AgentID, asked.RequestID, answer, choices)
		o.host.RecordAsk(req, answer)
		botStore.Touch()
	}
	// A bot run's permission request shows on its chain root, for the person it answers to.
	d.Route = daemon.BotRoute(botStore)
	d.Wake = daemon.WakeVia(o.engine)
	d.Agents.OnStatus = func(id, provider, from, to string) {
		evs.Emit(events.Event{Kind: "status", Agent: id, Provider: provider, From: from, To: to})
		notifier.Kick(id, from, to)
		if run, err := botStore.RunOfAgent(id); err == nil && run.BotID != "" {
			botStore.Touch()
		}
		select {
		case kick <- struct{}{}:
		default:
		}
	}
	host.FollowTerminals(mon, settings)
	notifier.Relay = &push.Client{URL: settings.PushRelay, HTTP: push.NewHTTP()}
	keeper := &awake.Keeper{S: awake.System(), Enabled: settings.KeepAwake, Linger: settings.AwakeLinger, After: time.After,
		OnHeld: func(on bool) { mon.Set(func(s *proto.HostState) { s.KeepingAwake = on }) }}
	go keeper.Run(ctx, kick, d.Agents.Busy)
	go tick(ctx, mon, evs)
	if err := d.WritePlugin(); err != nil {
		return err
	}
	used := watchIdle(ctx, home, func() bool { return d.Agents.Busy() || d.Commanding() }, d.LoginEnv)
	d.Terminals.OnInput = func(id string, b []byte) {
		used()
		d.Input(id, b)
	}
	d.Terminals.OnReport = d.Report
	hostID, err := state.HostID(db)
	if err != nil {
		return err
	}
	// Bots set to run on a linked host run there; the connector secrets another computer lends its bots here stay in memory.
	lent := &secrets.Lent{Base: secretStore}
	remote := &remoteBots{bots: botStore, secrets: secretStore, reg: reg, chats: o.store, from: hostID,
		failed: map[string]string{}, busy: map[string]bool{}}
	asleep := o.engine.Asleep
	o.engine.Asleep = func(session string) bool { return asleep(session) || remote.Waiting(session) }
	userHome, _ := os.UserHomeDir()
	d.Accounts = &accounts.Store{Root: config.AccountsDir(), Home: userHome}
	if runtime.GOOS == "darwin" {
		d.Accounts.Secret = accounts.Keychain
	}
	cloudStore := cloud.NewStore(db)
	cloudName := func() string { return computerName(hostname) }
	var live atomic.Pointer[reach.Listener]
	tlsPortOpen := func() bool { return live.Load() != nil && live.Load().Mode() == "auto" }
	direct := &cloud.Direct{Store: cloudStore, Addrs: systemAddrs, Port: settings.CloudPort, Enabled: tlsPortOpen}
	phonePort := func() int {
		if l := live.Load(); l != nil {
			return l.Port()
		}
		return 0
	}
	lanPin, _, err := cloudStore.Identity()
	if err != nil {
		log.Printf("phones: no LAN port: %v", err)
	}
	lanOpen := func() bool { return lanPin != "" && tlsPortOpen() }
	lan := &cloud.Direct{Store: cloudStore, Addrs: reach.SystemLANAddrs, Port: phonePort, Enabled: lanOpen, WithoutSignIn: true}
	reporter := &cloud.Reporter{Store: cloudStore, HTTP: push.NewHTTP(), HostID: hostID, Name: cloudName, Addrs: direct.ReportAddrs, OS: cloud.SystemOS}
	cloudSvc := &cloud.Service{Store: cloudStore, HTTP: push.NewHTTP(), API: cloudAPI(), Name: cloudName, Ctx: ctx, OnSignIn: reporter.Wake}
	reporter.OnSignedOut = cloudSvc.Poke
	reporter.OnAccount = cloudSvc.Poke
	pairs := pairing.New(time.Now)
	pairHost := func() (string, bool) {
		if l := live.Load(); l != nil {
			return l.PairHost()
		}
		return "", false
	}
	worktreeNames, err := names.Open(db)
	if err != nil {
		return err
	}
	l := launch.New(d, reg, settings, evs)
	d.Accounts.Agy = func() (string, []string, bool) {
		env := d.LoginEnv()
		exe, ok := l.Find(providers.Antigravity.ID, env)
		return exe, env, ok && filepath.IsAbs(exe)
	}
	l.Names = worktreeNames
	o.host.Broker, o.host.Launcher, o.host.LoginEnv, o.host.Projects, o.host.Planning, o.host.Bots, o.host.NeedsYou = d.Broker, l, d.LoginEnv, reg, d.Planning, botStore, d.NeedsYou
	l.MCPFlags = o.host.ClaudeFlagsWith
	o.host.CloseTerminal = func(id string) {
		if t := d.Terminals.Get(id); t != nil {
			t.Close()
		}
	}
	d.MCPCodex = o.host.CodexConfig
	d.MCPServers = o.host.ACPServers
	localStore, err := locals.Open(db, reg.Load)
	if err != nil {
		return err
	}
	l.Locals = localStore
	apps := botsGitHub(home, exe, settings, d)
	go apps.Run(ctx, func() bool {
		return slices.ContainsFunc(d.Agents.List(), func(a proto.AgentSummary) bool { return a.Bot != nil })
	})
	// The guard's command names this binary, so a pocketd at another path extracts a plugin of its own.
	if plugin, err := bots.Extract(filepath.Join(home, "state", "bots"), daemon.ShellQuote(exe)+" guard "+daemon.ShellQuote(home)); err != nil {
		log.Printf("bots: %v", err)
	} else {
		l.Bots = launch.Bots{Plugin: plugin, State: filepath.Join(home, "state"), Store: botStore, Secrets: lent, GitHub: func(cwd, bot string) ghapp.Env {
			ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
			defer cancel()
			return apps.Env(ctx, cwd, bot)
		}, Repo: originRepo(apps)}
		d.TurnPrefix = l.Bots.TurnPrefixFor
		d.OnTurnEnded = l.TurnEnded
		d.BotCodex = l.BotCodex
		d.BotACP = l.Bots.ACP
		state.RunBot = l.Bots.RunBot
	}
	d.OnPrompt = l.Prompted
	if settings.ResumeAgents() {
		d.Resume = l.ResumeCmd
		d.AgentEnv = func(provider string, env []string) []string { return launch.BoatEnv(env, provider) }
	}
	d.Relaunch = l.ResumeCmd
	d.AgentTab = l.AgentTab
	d.OnRestore = func(id string, ok bool, ms int64, outcome, reason string) {
		evs.Emit(events.Event{Kind: "restore", Agent: id, OK: &ok, MS: ms, Outcome: outcome, Reason: reason})
	}
	up := &upgrader{exe: exe, home: home, d: d, lock: held, starting: l.Starting, evs: evs, mon: mon, handover: o.handover, resume: o.engine.Resume, mcp: o.ln}
	// Taken before restoring, so a binary swapped meanwhile still counts as a change.
	var watch *selfWatch
	if st, err := os.Stat(exe); err == nil {
		if sum, err := fileSum(exe); err == nil {
			watch = &selfWatch{exe: exe, sum: sum, seen: st, now: time.Now}
		}
	}
	autos, err := automation.Open(db, reg.Load)
	if err != nil {
		return err
	}
	autos.Grace, autos.History = settings.AutomationGrace, settings.AutomationHistory
	scheduler := &automation.Scheduler{Store: autos, Now: time.Now, Watch: automation.AgentWatcher(d.Agents),
		Post:   postBound(d.Agents, o.engine),
		Paused: func(bot string) bool { b, err := botStore.Bot(bot); return err == nil && b.Paused },
		Home: func(runID string, a proto.Automation) (launch.Result, int64, string, bool) {
			b, err := botStore.Bot(a.BotID)
			if err != nil {
				return launch.Result{}, 0, "", false
			}
			var live *botstore.Run
			if run, err := botStore.RunOfTerminal(b.Terminal); b.Terminal != "" && err == nil {
				live = &run
			}
			if !homeKeepsWithin(a.Access, b, live) {
				return launch.Result{}, 0, "", false
			}
			sent, err := o.host.WakeBot(a.BotID, "automation_"+runID, automation.Prompt(a))
			if err != nil {
				log.Printf("automations: run %s in the Home chat of %s: %v", runID, a.BotID, err)
				return launch.Result{}, 0, "", false
			}
			var terminalID string
			if home, err := d.Agents.Get(sent.Agent); err == nil {
				terminalID = home.Summary().TerminalID
			}
			return launch.Result{AgentID: sent.Agent, TerminalID: terminalID}, sent.After, sent.Entry, true
		},
		Moved: o.store.Moved,
		Turn: func(after int64, prompt, entry string) automation.Watcher {
			return automation.TurnWatcher(d.Agents, after, prompt, entry, queuedEntry(o.store))
		},
		Start: func(runID string, a proto.Automation) launch.Result {
			spec := automation.Spec(a, runID)
			if spec.Bot != nil {
				b, err := botStore.Bot(a.BotID)
				if err != nil {
					return launch.Result{Err: &launch.Failure{Code: "unknown_bot", Message: "This automation's bot no longer exists"}}
				}
				spec = automation.AsBot(spec, a, b)
			}
			return l.Create(launch.Who{Owner: true, Key: "automation:" + a.ID}, runID, spec, func(string, string) {}, func(launch.Creating) {})
		},
		OnFinish: func(r proto.Run) {
			if r.Quiet {
				return
			}
			a, _ := autos.Automation(r.AutomationID)
			notifier.Automation(r, a.Name)
		}}
	// An automation run's question also wakes the bot that created the automation, while they share a group.
	d.QuestionTo = daemon.QuestionToCreator(botStore, func(id string) string {
		a, _ := autos.Automation(id)
		return a.CreatedByBot
	}, d.AgentIn)
	tickets, err := board.Open(db, reg.Load)
	if err != nil {
		return err
	}
	if err := tickets.OpenCommentFiles(filepath.Join(home, "attachments", "board")); err != nil {
		return err
	}
	o.host.Tickets = tickets
	reloadOnRemove(reg, localStore, tickets, autos)
	// A library that can't open is left out, and design.v1 with it, rather than keeping the daemon from starting.
	designs, err := design.Open(db, hostID)
	if err != nil {
		log.Printf("designs: %v", err)
		designs = nil
	} else {
		reloadOnRemove(reg, designs)
	}
	var designRouter *designagent.Router
	if designs != nil {
		designRouter = &designagent.Router{HostID: hostID}
		o.tools.SetDesigns(&designagent.Service{Store: designs, Router: designRouter, Project: func(cwd string) (string, bool) {
			project, _, ok := worktree.Belong(reg.Load(), cwd)
			return project, ok
		}})
	}
	boardScheduler := &board.Scheduler{Store: tickets, Now: time.Now, Watch: board.AgentWatcher(d.Agents),
		Start: func(requestID string, t proto.Ticket, created func(string)) launch.Result {
			spec := board.Spec(t, requestID)
			if id := spec.Checkout.Local; id != "" {
				if _, exists := localStore.Get(id); !exists {
					if err := localStore.Create(id, spec.Project, t.Title); err != nil {
						return launch.Result{Err: &launch.Failure{Code: "local_create_failed", Message: err.Error()}}
					}
				}
			}
			return l.Create(launch.Who{Owner: true, Key: "board:" + t.ID}, requestID, spec, func(string, string) {}, func(c launch.Creating) { created(c.Cwd) })
		}}
	ownerTokens := &owners.Store{Path: owners.Path(home)}
	skillStore, err := skills.Open(home)
	if err != nil {
		log.Printf("skills: %v", err)
	}
	o.host.Sched = schedules{store: autos, scheduler: scheduler}
	o.server.Hooks = hooks(schedules{store: autos, scheduler: scheduler})
	statePath := state.Path(d.Home)
	writer := state.NewWriter(statePath, d.Snapshot)
	writer.Saved = o.saved
	ws := &wsserver.Server{Browser: o.tools.Browser, Orch: o.engine, Checkpoints: o.checkpoints, Owners: ownerTokens, Devices: devs, Pairing: pairs, Host: pairHost, MacName: computerName(hostname), Hostname: hostname, HostID: hostID, Agents: d.Agents, Broker: d.Broker, Hub: h, Monitor: mon, Events: evs, AskOpen: d.AskOpen, Projects: func() []proto.Project { return worktree.Projects(reg.Load()) }, Launch: l, Names: worktreeNames, Version: versionString(), Automations: autos, Scheduler: scheduler, Board: tickets, Design: designs, DesignAgent: designRouter, Locals: localStore, Bots: botStore, WakeBot: func(bot, key, text string) error { _, err := o.host.WakeBot(bot, key, text); return err }, Secrets: secretStore, Registry: reg, Terminals: d.Terminals, Retitle: d.Retitle, Settings: settings, TerminalHost: d, Git: gitview.New(d.LoginEnv), Skills: skillStore, Cloud: cloudSvc, Tokens: &cloud.Verifier{Store: cloudStore, HTTP: push.NewHTTP(), HostID: hostID}}
	ws.Switched = o.host.SwitchHarness
	ws.StopBot, ws.StopTask, ws.Proof, ws.CloseGoal = o.host.StopBot, o.host.StopTask, o.host.Proof, o.host.CloseGoal
	tasksChanged := ws.OrchChanged
	o.tasksChanged.Store(&tasksChanged)
	ws.Moved, ws.HostError, ws.Lent = o.host.MoveHome, remote.HostError, lent
	l.Remote = remote
	ws.Wake = func(bot string) {
		o.host.Release(bot)
		scheduler.Release(bot)
	}
	policy := machinepolicy.New(db, d.Broker)
	ws.MachinePolicy, o.host.Policy = policy, policy
	policy.OnAlways = o.host.MachineGranted
	o.engine.AuthorizeAgent = o.host.AuthorizeAgent
	ws.Ports = ports.NewMonitor(d.Terminals.Roots)
	ws.Setup = projectsetup.New(reg, d.LoginEnv)
	ws.Setup.Shared = config.SharedHome()
	ws.Ignored = func(tree string) ([]proto.IgnoredFile, error) {
		user, err := os.UserHomeDir()
		if err != nil {
			return nil, err
		}
		return sessionmove.Ignored(sessionmove.Local(user, config.SharedHome(), d.LoginEnv), tree)
	}
	ws.Sim, ws.SimPort = sim.New(filepath.Join(home, "sim"), d.LoginEnv), func() int { return live.Load().Port() }
	defer ws.Sim.Close()
	if err := ws.Sim.Keep(db); err != nil {
		return err
	}
	o.tools.Add(ws.Sim.Tools()...)
	go ws.Ports.Run(ctx)
	direct.Handler = ws.DirectHandler()
	lan.Handler = ws
	ws.LAN = lan.Bound
	ws.Pin = lanPin
	ws.Boat = wsserver.NewBoat(boat.NewStore(db), boatAPI(), boatOAuth())
	ws.Tasks = sharework.New(db)
	if err := ws.Tasks.ReconcileRelays(); err != nil {
		return err
	}
	o.host.Tasks = ws.Tasks
	ws.HostLinks = hostlink.New(db, home, filepath.Join(userHome, ".ssh"))
	ws.HostLinks.Task, ws.HostLinks.SetPolicy = o.host.LinkTask, policy.Set
	o.host.Links = ws.HostLinks
	o.host.TaskRuntime = taskRuntime{moveRuntime: moveRuntime{ws: ws, o: o, env: d.LoginEnv, checkpoint: writer.Checkpoint}, accounts: d.Accounts}
	o.engine.FinishTask = o.host.FinishTask
	o.engine.RecoverLaunch = ws.Tasks.Waiting
	if hm := openHosts(db, home, d.LoginEnv, ws.MacName, mirror{o, remote}, ws.Boat.Client); hm != nil {
		ws.Hosts = &wsserver.Hosts{Manager: hm}
		remote.hosts = hm
		hm.DirectLinks = ws.HostLinks.Merge
		o.host.Hosts, o.host.Envs = hm, environments{hm, o.host.Registry, policy, ws.HostLinks}
		hm.TaskRequest = o.host.HostTask
		hm.TaskLinked = func(ctx context.Context, id string) {
			if settings, err := ws.Tasks.Get(id, 0); err == nil {
				_ = hm.Send(ctx, id, map[string]any{"type": "task.bridge", "enabled": settings.ThroughMac})
				if ws.Tasks.Configured(id) {
					_ = hm.Send(ctx, id, map[string]any{"type": "machine.tasks.set", "settings": proto.MachineTasks{MachineID: "", Limit: settings.Limit}})
				}
			}
		}
		ws.Tasks.OnSet = func(p proto.MachineTasks) {
			if p.MachineID == "" {
				return
			}
			call, cancel := context.WithTimeout(ctx, 3*time.Second)
			defer cancel()
			hm.TaskLinked(call, p.MachineID)
		}
		ws.BotWork, ws.AskingBot, hm.BotsWork = hm.BotWork, hm.AskingBot, botStore.Touch
		ws.Sim.Machines = deviceHosts{hm, policy}
		policies, _ := policy.Subscribe()
		go func() {
			for range policies {
				ws.Sim.Rechecked()
			}
		}()
		hm.Start(ctx)
		go remote.watch(ctx)
	}
	sessionMoves, err := sessionmove.Open(db, moveRuntime{ws: ws, o: o, env: d.LoginEnv, checkpoint: writer.Checkpoint})
	if err != nil {
		return err
	}
	ws.Moves = sessionMoves
	o.host.Moves = sessionMoves
	o.engine.Route = func(cmd orch.Command) (*orch.Receipt, error) {
		if err := o.host.CheckTaskFollowUp(cmd); err != nil {
			return nil, err
		}
		return moveCommand(sessionMoves, cmd)
	}
	ws.OpenSessions = o.openSessions
	closed := o.engine.OnClosed
	o.engine.OnClosed = func(id string) {
		closed(id)
		ws.DropLent(id)
		ws.Sim.Closed(id)
		if row, _ := o.store.Session(id); row != nil {
			go ws.AgentClosed(id, row.Cwd, row.Terminal)
		}
	}
	// Off Recapture's caller, which may be a spawn: listing providers runs a shell per agent.
	d.OnEnv = func() { go ws.PublishProviders() }
	projectList := workspace.NewProjects(reg)
	go projectList.Run(ctx)
	go rescanOnChange(ctx, reg, projectList)
	ws.Workspace = wsserver.WorkspaceService{Projects: projectList, Accounts: &workspace.AccountList{Store: d.Accounts, Running: d.Running}, Switch: d.Switch, SubagentTrees: o.subagentTrees, Session: o.session,
		Env: d.LoginEnv, TrashDir: filepath.Join(home, "trash")}
	if ws.Hosts != nil {
		ws.Workspace.HostDelete, ws.Workspace.HostInspect = ws.Hosts.Manager.DeleteWorktree, ws.Hosts.Manager.InspectWorktree
	}
	gh := github.New(func(dir string) []string { return d.GhEnv(d.LoginEnv(), dir) }, reg)
	ws.GitHub, o.host.PRs, o.host.ReadProof = gh, gh.Cached, gh.Proof
	o.engine.PR = func(session string) proto.PRRef { return workerPR(o.store, gh, session) }
	git := gitview.New(d.LoginEnv)
	o.engine.Diff = func(session string) proto.WorkDiff { return workerDiff(o.store, git, session) }
	boardScheduler.Merged = func(ctx context.Context, tree string) bool {
		pr, _ := ws.GitHub.PR(ctx, tree)
		return pr != nil && pr.State == "MERGED"
	}
	ws.Files = &fsview.Service{Registry: reg, Env: d.LoginEnv, Attachments: filepath.Join(home, "attachments")}
	notifier.MacName, notifier.Foreground, ws.Push = ws.MacName, ws.Foreground, notifier
	go notifier.Run(ctx)
	// A revoked phone's sockets close and its push registration goes with it.
	unpair := func(id, reason string) {
		ws.CloseDevice(id, reason)
		notifier.Forget(id)
	}
	if err := endGrace(devs, unpair); err != nil {
		return err
	}

	// Found before Adopt starts holders of its own.
	var clients []*holder.Client
	if d.Terminals.Holder != nil {
		clients = holder.Find(d.Terminals.Holder.Dir)
	}
	reap(clients)
	for _, c := range clients {
		c.Cwd = config.Rehome(moves, c.Cwd)
	}
	var ptys []state.Terminal
	for i := range inherited.Terminals {
		e := &inherited.Terminals[i]
		e.Cwd, e.Saved.LaunchDir = config.Rehome(moves, e.Cwd), config.Rehome(moves, e.Saved.LaunchDir)
		if e.FD > 0 {
			ptys = append(ptys, e.Saved)
		}
	}
	if len(ptys) > 0 {
		handoff.Claim(inherited)
		o.takeIn(ptys)
		d.Adopt(inherited)
	}
	saved := o.restoring(statePath)
	for i := range saved.Terminals {
		saved.Terminals[i].LaunchDir = config.Rehome(moves, saved.Terminals[i].LaunchDir)
	}
	saved.Terminals = slices.DeleteFunc(saved.Terminals, func(e state.Terminal) bool {
		return slices.ContainsFunc(ptys, func(p state.Terminal) bool { return p.TerminalID == e.TerminalID })
	})
	saved.Terminals = d.Reattach(clients, inherited.Terminals, saved.Terminals)
	d.Restore(saved, cmp.Or(os.Getenv("POCKETD_RESTORE_SHELL"), shellenv.LoginShell()))
	go func() {
		if d.WaitRestored(ctx) == nil {
			sessionMoves.Run(ctx)
		}
	}()
	o.host.Rehold(len(ptys)+len(clients) > 0)
	// The awake assertion died with the pocketd before.
	select {
	case kick <- struct{}{}:
	default:
	}
	o.closeAbsent(d.Agents)
	go d.Watch(context.Background())
	go func() {
		if d.WaitRestored(ctx) == nil {
			claimWorktrees(home, reg.Load(), usedFolders(worktreeNames, d.Terminals, tickets, autos))
			isolated, err := o.store.Isolated()
			if err != nil {
				log.Printf("worktrees: %v", err)
				return
			}
			claimAgentWorktrees(home, reg, isolated, ws.ReapAgentWorktree)
		}
	}()
	if err := autos.Reconcile(time.Now()); err != nil {
		log.Printf("automations: %v", err)
	}
	scheduler.Resume()
	go scheduler.Run(ctx)
	go o.run(ctx)
	go boardScheduler.Run(ctx)
	wakeRuns := &botwake.Runs{Bots: botStore, Now: time.Now, Watch: func(after int64, prompt, entry string) automation.Watcher {
		return automation.TurnWatcher(d.Agents, after, prompt, entry, queuedEntry(o.store))
	}, Moved: o.store.Moved}
	go (&botwake.Watcher{Tickets: tickets, Bots: botStore, Wake: o.host.WakeBot, Runs: wakeRuns}).Run(ctx)
	go (&tidyup.Tidier{Bots: botStore, Now: time.Now, Wake: func(botID, key, text string) error {
		_, err := o.host.WakeBot(botID, key, text)
		return err
	}}).Run(ctx)
	phones, err := reach.Listen(cfg.Port, cfg.Listen, ws)
	if err != nil {
		return err
	}
	live.Store(phones)
	startCloud := func() {
		go direct.Run(ctx.Done())
		go lan.Run(ctx.Done())
		go reporter.Run(ctx)
	}
	startCloud()
	go watchTailnet(ctx, live.Load, mon)

	ln, err := ops.Listen(sock)
	if err != nil {
		return err
	}
	var ownerLn net.Listener
	if cfg.OwnerListen != "off" {
		if ownerLn, err = net.Listen("tcp", cfg.OwnerListen); err != nil && handed == "" {
			ln.Close()
			return fmt.Errorf("ownerListen: %w", err)
		} else if err != nil {
			// An upgrade goes on without the owner port: exiting would start again into the same taken port.
			log.Printf("ownerListen: %v", err)
		}
	}
	if watch != nil {
		go watch.run(ctx, up.run)
	}
	// Closing the listener ends Serve, so a stop signal exits 0 and launchd leaves pocketd stopped.
	go func() {
		<-ctx.Done()
		ln.Close()
		if ownerLn != nil {
			ownerLn.Close()
		}
	}()
	go writer.Run(ctx)
	fmt.Println("pocketd listening on", sock)
	if ownerLn != nil {
		fmt.Println("owner: tcp://" + ownerLn.Addr().String())
	}
	for _, a := range phones.Addrs() {
		if !a.Addr().IsLoopback() {
			fmt.Println("phone: ws://" + a.String())
		}
	}
	if !phones.Tailnet() {
		fmt.Println("Phone access needs Tailscale")
	}
	status := func() ops.Status {
		agents := map[string]int{}
		for _, a := range d.Agents.List() {
			agents[a.Status]++
		}
		service := "none"
		if user, _ := os.UserHomeDir(); home == config.DefaultHome() {
			service = launchagent.Service(os.Getuid(), launchagent.Path(user))
		}
		h := mon.State()
		var cloudInfo *ops.Cloud
		if st, err := cloudSvc.Status(); err == nil {
			cloudInfo = statusCloud(st)
		}
		return ops.Status{Cloud: cloudInfo, PID: os.Getpid(), Version: versionString(), Home: home, SharedHome: config.SharedHome(), Sock: sock, Log: logPath,
			Uptime: int64(time.Since(started).Seconds()), Listen: addrs(live.Load().Addrs()), Terminals: len(d.Terminals.List()),
			Agents: agents, KeepingAwake: h.KeepingAwake, Tailnet: h.Tailnet, ShellEnv: d.ShellEnv(), Service: service,
			Config: settings.Values(), Providers: l.Paths(),
			HostID: hostID, OS: runtime.GOOS, Arch: runtime.GOARCH, UserHome: userHome, Shell: shellenv.LoginShell(), Name: ws.MacName, Caps: ops.HostCaps}
	}
	dictation := voice.New(voice.Config{Dir: filepath.Join(home, "state", "voice"), Find: func() (string, []string, error) {
		env := d.LoginEnv()
		exe, ok := l.Find(providers.Claude.ID, env)
		if !ok || !filepath.IsAbs(exe) {
			return "", nil, voice.ErrNotInstalled
		}
		return exe, env, nil
	}})
	srv := &ops.Server{
		Voice: dictation,
		LinkTask: func(ctx context.Context, id string, data []byte) ([]byte, error) {
			if len(data) > hostlink.MaxFrame {
				return nil, errors.New("link request is too large")
			}
			var request hostlink.Request
			if err := json.Unmarshal(data, &request); err != nil {
				return nil, err
			}
			reply, err := ws.HostLinks.Handle(ctx, id, request)
			if err != nil {
				return nil, err
			}
			return json.Marshal(reply)
		},
		MoveGuard: sessionMoves.Guard,
		MoveMetadata: func(id, title string, pinned bool) error {
			a, err := d.Agents.Get(id)
			if err != nil {
				return err
			}
			a.Rename(title)
			a.SetPinned(pinned)
			return nil
		},
		MoveCheckpoint: func(ctx context.Context) error {
			if err := d.WaitRestored(ctx); err != nil {
				return err
			}
			o.sink.Flush()
			return writer.Checkpoint()
		},
		MoveBusy: func(ctx context.Context, id string) (bool, error) {
			if err := d.WaitRestored(ctx); err != nil {
				return false, err
			}
			return sessionMoves.Busy(ctx, id)
		},
		MoveStop:  sessionMoves.Interrupt,
		MoveClose: (moveRuntime{ws: ws, o: o, env: d.LoginEnv, checkpoint: writer.Checkpoint}).Close,
		Terminals: d.Terminals, Spawn: d.Spawn, Hook: d.Hook, Pipe: d.Pipe,
		Devices: devs, Kick: unpair,
		Pairing: pairs, Host: pairHost, MacName: ws.MacName,
		WS: ws, AskOpen: d.AskOpen,
		Status:      status,
		Cloud:       cloudOps(cloudSvc),
		LaunchExit:  l.Exited,
		GitHubToken: apps.Token,
		BotSession: func(terminalID string) peer.BotSession {
			return botSession(d.Agents.List(), terminalID, runOfTerminal(botStore))
		},
		GuardMismatch: guardMismatch(botStore, d.NeedsYou),
		ConfigSet: tellCrashes(consent, networkSetter(&live, settings, func() {
			mon.Set(func(s *proto.HostState) { s.Tailnet = live.Load().Tailnet() })
			direct.Refresh()
			lan.Refresh()
		}, configSetter(l, settings, func() {
			select {
			case kick <- struct{}{}:
			default:
			}
		}))),
		Upgrade:  up.run,
		LoginEnv: d.LoginEnv,
		TrashDir: filepath.Join(home, "trash"),
		Owners:   ownerTokens,
		Accounts: l.Accounts,
		// A desktop that deletes a worktree here itself asks which its subagents left too.
		SubagentWorktrees: ws.SubagentWorktrees,
		Ports:             ws.Ports,
		SimTunnel:         ws.Sim.Tunnel,
		Own: func() []int {
			own := []int{phonePort(), listenPort(ownerLn), listenPort(o.ln)}
			for _, addr := range slices.Concat(direct.Bound(), lan.Bound()) {
				if _, port, err := net.SplitHostPort(addr); err == nil {
					n, _ := strconv.Atoi(port)
					own = append(own, n)
				}
			}
			return own
		},
	}
	if ownerLn != nil {
		go srv.Serve(ownerLn)
	}
	err = srv.Serve(ln)
	if ctx.Err() != nil {
		writer.Freeze()
		defer o.close()
		dictation.Close()
		if d.Terminals.Holder == nil {
			d.Terminals.CloseAll(terminal.CloseGrace)
			return nil
		}
		// The holders keep the Terminals running for the next pocketd. The tails stop before the store's last
		// flush, so no line they read is carried past without its items stored.
		terms := d.Carry()
		o.handover()
		if err := handoff.Write(handoff.Path(home), handoff.File{Format: handoff.Format, Terminals: terms}); err != nil {
			log.Printf("handoff: %v", err)
		}
		return nil
	}
	return err
}

// listenPort is the TCP port ln listens on, or 0 for none.
func listenPort(ln net.Listener) int {
	if ln == nil {
		return 0
	}
	if a, ok := ln.Addr().(*net.TCPAddr); ok {
		return a.Port
	}
	return 0
}

// acquire waits out a just-retired host service, which holds home's lock until it stops.
func acquire(home string, retired bool) (*lock.Lock, error) {
	for try := 0; ; try++ {
		held, err := lock.Acquire(home)
		if !retired || try == 50 || !errors.As(err, new(lock.ErrRunning)) {
			return held, err
		}
		time.Sleep(100 * time.Millisecond)
	}
}

// handedDown is what the pocketd before this one left: the file an upgrade's
// exec named, with the fds it kept open, or the one a pocketd that stopped
// wrote, whose fds died with it. Either is read once.
func handedDown(home, handed string) (handoff.File, error) {
	path := cmp.Or(handed, handoff.Path(home))
	f, err := handoff.Read(path)
	os.Remove(path)
	switch {
	case errors.Is(err, fs.ErrNotExist) && handed == "":
		return handoff.File{}, nil
	case err != nil && handed == "":
		log.Printf("handoff: %v", err)
		return handoff.File{}, nil
	case err != nil:
		return handoff.File{}, fmt.Errorf("handoff: %w", err)
	}
	if handed == "" {
		f.MCPFD, f.LockFD = 0, 0
		for i := range f.Terminals {
			f.Terminals[i].FD = 0
		}
	}
	return f, nil
}

// reap ends what a crashed pocketd left running (proc.Reap has the rule).
func reap(held []*holder.Client) {
	ps, err := proc.Orphans(os.Getuid())
	if err != nil {
		log.Printf("reap: %v", err)
		return
	}
	sessions := map[int]bool{}
	for _, c := range held {
		sessions[c.Pid()] = true
	}
	if pids := proc.Reap(os.Getpid(), proc.Alive, sessions, ps); len(pids) > 0 {
		log.Printf("reap: ending %d processes of a dead pocketd", len(pids))
		go proc.Kill(pids, terminal.CloseGrace)
	}
}

// watchTailnet follows phones, which a port change replaces.
func watchTailnet(ctx context.Context, phones func() *reach.Listener, mon *host.Monitor) {
	for {
		mon.Set(func(s *proto.HostState) { s.Tailnet = phones().Tailnet() })
		select {
		case <-ctx.Done():
			return
		case <-time.After(30 * time.Second):
		}
	}
}

// tick marks each minute pocketd is up while keeping the Mac awake; stats reads gaps as unreachable time.
func tick(ctx context.Context, mon *host.Monitor, evs *events.Log) {
	for {
		select {
		case <-ctx.Done():
			return
		case <-time.After(time.Minute):
			if mon.State().KeepingAwake {
				evs.Emit(events.Event{Kind: "tick"})
			}
		}
	}
}

func addrs(list []netip.AddrPort) []string {
	out := []string{}
	for _, a := range list {
		out = append(out, a.String())
	}
	return out
}

// endGrace starts the legacy device's grace and, once it is over, forgets the
// device and closes its sockets. It reads the wall clock each minute because
// timers stall while the Mac sleeps.
func endGrace(store *devices.Store, closeDevice func(id, reason string)) error {
	end, err := store.StartGrace(time.Now())
	if err != nil || end.IsZero() {
		return err
	}
	over := func() bool {
		ended, err := store.EndGrace(time.Now())
		if err != nil {
			log.Printf("devices: forgetting the legacy device: %v", err)
		}
		if ended {
			closeDevice(devices.LegacyID, "revoked")
		}
		return ended
	}
	if over() {
		return nil
	}
	go func() {
		for range time.Tick(time.Minute) {
			if over() {
				return
			}
		}
	}()
	return nil
}

// computerName is the name the Mac shows in Finder and AirDrop, which the
// phone shows when asking to pair.
func computerName(fallback string) string {
	if runtime.GOOS != "darwin" {
		return fallback
	}
	out, err := exec.Command("scutil", "--get", "ComputerName").Output()
	if name := strings.TrimSpace(string(out)); err == nil && name != "" {
		return name
	}
	return fallback
}

// rescanOnChange lists a project the moment it's added, not at the next Poll.
func rescanOnChange(ctx context.Context, reg *registry.Registry, projects *workspace.Projects) {
	changes, stop := reg.Subscribe()
	defer stop()
	for {
		select {
		case <-ctx.Done():
			return
		case _, ok := <-changes:
			if !ok {
				return
			}
			projects.Changed()
		}
	}
}

// capLaunchdLog holds launchd.log under pocketd.log's 5 MB.
func capLaunchdLog(home string) {
	if err := crashreport.Cap(home, 5<<20); err != nil {
		log.Printf("launchd.log: %v", err)
	}
}

// homeKeepsWithin is whether a wake of access may be sent to bot b's Home chat: the chat runs at the bot's access, and
// a live one at the mode its run started with, which a change to the bot leaves as it was. The wake must allow both:
// it must not run at a wider mode than it asked for.
func homeKeepsWithin(access string, b botstore.Bot, live *botstore.Run) bool {
	modes := []string{b.Access}
	if live != nil {
		modes = append(modes, live.EffectiveMode)
	}
	return !slices.ContainsFunc(modes, func(m string) bool { return botstore.Strictest(access, m) != botstore.Strictest(m) })
}
