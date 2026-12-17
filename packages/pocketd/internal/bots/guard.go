package bots

import (
	"bytes"
	"cmp"
	"encoding/json"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"mvdan.cc/sh/v3/expand"
	"mvdan.cc/sh/v3/syntax"

	"pocketd/internal/botstore"
	"pocketd/internal/gitcmd"
)

// The guard is a mistake-catcher, not the security boundary: it stops a Bot doing by habit what the Software
// house leaves to the owner (merging, pushing to main, pushing a tag or cutting a release, deploying
// production) and a bot writing outside its folders. It reads a Bash command as the shell does, through `if`, loops, `$( )`,
// `bash -c`, `eval`, `xargs` and the usual wrappers, and denies a push or deploy whose target it can't tell. A
// Bot that means to get around it can, and a bot's writes through Bash (`cat >`, `sed -i`) are read only for a
// .claude folder in its folders (launch also moves one aside before every run). The boundary is GitHub's: the ruleset on main and the production Environment's required reviewer, or,
// on a plan that has neither, the production workflow's owner gate job (ADR 0009).

// Call is what a PreToolUse hook is told of a tool call, as far as the guard reads it.
type Call struct {
	Tool  string          `json:"tool_name"`
	Input json.RawMessage `json:"tool_input"`
	Cwd   string          `json:"cwd"`
	// Agent is a subagent's own type for the subagent's calls; the run, not this, says who the session is.
	Agent          string `json:"agent_type"`
	SessionID      string `json:"session_id"`
	PermissionMode string `json:"permission_mode"`
}

// Session is what the guard knows of the claude session a hook runs for, from its bound run record.
type Session struct {
	Run      *botstore.Run // nil = fail closed: missing/unknown run, session or process mismatch, or unbound
	Bot      *botstore.Bot
	Writable []string // bot (not worker): its folder and its groups' folders; skills/ excluded
	ReadOnly []string // its skills/ folder
	Mismatch string   // why Run was refused; "" when none (the guard reports a non-empty one to pocketd)
	// Unattended is a run whose chain root is an automation run: no one is there to answer an ask.
	Unattended bool
	Git        Git
}

// Git answers what the guard asks git of a folder. Each answer is "" when git can't tell.
type Git struct {
	// Branch is the branch checked out in dir.
	Branch func(dir string) string
	// PushesTo is the remote branch a push naming no branch sends branch to, as push.default and the remote's
	// push refspecs make it.
	PushesTo func(dir, branch string) string
	// Tag tells whether name is a tag in dir. ok is false when git can't tell, and the guard then denies the
	// push rather than guess.
	Tag func(dir, name string) (tag, ok bool)
}

// LocalGit asks the git on this machine.
var LocalGit = Git{Branch: checkedOut, PushesTo: pushesTo, Tag: isTag}

func checkedOut(dir string) string {
	out, err := gitcmd.Command("-C", dir, "symbolic-ref", "--quiet", "--short", "HEAD").Output()
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(out))
}

func isTag(dir, name string) (tag, ok bool) {
	out, err := gitcmd.Command("-C", dir, "tag", "--list", "--", name).Output()
	if err != nil {
		return false, false
	}
	return strings.TrimSpace(string(out)) != "", true
}

func pushesTo(dir, branch string) string {
	out, err := gitcmd.Command("-C", dir, "rev-parse", "--symbolic-full-name", branch+"@{push}").Output()
	if err != nil {
		return ""
	}
	ref := strings.TrimSpace(string(out))
	remotes, _ := gitcmd.Command("-C", dir, "remote").Output()
	for _, r := range strings.Fields(string(remotes)) {
		if rest, ok := strings.CutPrefix(ref, "refs/remotes/"+r+"/"); ok {
			return rest
		}
	}
	return ""
}

const (
	denyMerge      = "Bots never merge a pull request: the owner presses Merge on it. Report that it is ready instead."
	denyMain       = "Bots never push to main or master: push a branch of your own and open a pull request."
	denyProduction = "Bots never deploy production: it deploys when the owner merges to main."
	denyTag        = "Bots never push a tag or cut a release: a tag deploys production, so the owner tags and releases. Say which commit is ready instead."
	denyUnread     = "The guard could not read this command, so it can't tell that it doesn't merge, push to main, push a tag or deploy production: "
	unreadHint     = ". Write the branch, endpoint or workflow out plainly, with no variable or $( ) where they go."
	denyUnbound    = "This session is not a bot run pocketd started and bound, so it may only read. Ask the owner to start the bot from Zoes."
	denyUnattended = "No one is watching this run, so it can't ask for a mode looser than its own: the call is denied. Say what you needed in your report."
	denySkills     = "Your skills are read-only: the owner approves every skill a bot runs. Leave "
	denyOutside    = "You write only in your own folder and your groups' folders. Hand code changes to a worker (delegate_task with no bot), which can change "
	denySettings   = "Bots never write a .claude folder in a bot's or a group's folder: Claude Code would load its skills, commands, agents, hooks and settings, and the owner approves every skill a bot runs. Propose a skill for the owner to approve instead of writing "
)

func unread(why string) string { return denyUnread + why + unreadHint }

var writes = []string{"Edit", "Write", "MultiEdit", "NotebookEdit"}

// Guard is why c is denied, or "" when it may go on (an ask included).
func Guard(c Call, s Session) string {
	if d, why := Decide(c, s); d == "deny" {
		return why
	}
	return ""
}

// Decide is what the guard says of c: "deny" or "ask" with why, or "" to let it through. Rules H registers and the
// hard blocks come first and hold in every session; then a session with no trusted run only reads; then the run's
// tools, its folders and its mode.
func Decide(c Call, s Session) (decision, why string) {
	for _, rule := range callRules {
		if why := rule(s, c); why != "" {
			return "deny", why
		}
	}
	if c.Tool == "Bash" {
		var in struct {
			Command string `json:"command"`
		}
		json.Unmarshal(c.Input, &in)
		g := &guard{git: s.Git.remembered(), dir: c.Cwd, branches: map[string]word{}, sess: s}
		if why := g.script(in.Command); why != "" {
			return "deny", why
		}
	}
	if s.Run == nil {
		if slices.Contains(reads, c.Tool) || slices.Contains(free, c.Tool) {
			return "", ""
		}
		return "deny", denyUnbound
	}
	if why := outsideTools(c, *s.Run); why != "" {
		return "deny", why
	}
	if slices.Contains(writes, c.Tool) && s.Run.Kind != botstore.KindWorker {
		if why := folderWrite(c, s); why != "" {
			return "deny", why
		}
	}
	if looser(c.PermissionMode, s.Run.EffectiveMode) && !lets(s.Run.EffectiveMode, c.Tool) {
		if s.Unattended {
			return "deny", denyUnattended
		}
		return "ask", "This run works in " + s.Run.EffectiveMode + " mode, so the owner approves this call."
	}
	return "", ""
}

// target is the file a write names, absolute.
func target(c Call) string {
	var in struct {
		File     string `json:"file_path"`
		Notebook string `json:"notebook_path"`
	}
	json.Unmarshal(c.Input, &in)
	path := cmp.Or(in.File, in.Notebook)
	if !filepath.IsAbs(path) {
		path = c.Cwd + string(filepath.Separator) + path
	}
	return path
}

// folderWrite lets a bot, and any subagent of its session, write only inside its own and its groups' folders and
// never in its skills, as the path lands once every link in it is followed. Skills are matched in any case, as
// macOS's disk does; its own folders only as spelled.
func folderWrite(c Call, s Session) string {
	path := target(c)
	file, ok := resolve(path)
	inside := func(dirs []string, fold func(string) string) bool {
		for _, d := range dirs {
			own, ok2 := resolve(d)
			if rel, err := filepath.Rel(fold(own), fold(file)); ok && ok2 && err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
				return true
			}
		}
		return false
	}
	same := func(p string) string { return p }
	switch {
	case inside(s.ReadOnly, strings.ToLower):
		return denySkills + path + " as it is."
	case inSettings(s, filepath.Clean(path)):
		return denySettings + path + "."
	case inside(s.Writable, same):
		return ""
	}
	return denyOutside + path + "."
}

// inSettings is whether abs is, or is inside, the .claude folder of a folder s writes in, compared in any case (as
// macOS's disk does), as spelled and as it lands once its links are followed. Claude Code loads skills, commands,
// agents, hooks and settings from the .claude folder of every --add-dir folder, so one written there would run with
// no approval, for every member of a group.
func inSettings(s Session, abs string) bool {
	real, ok := resolve(abs)
	for _, d := range s.Writable {
		d = filepath.Join(d, ".claude")
		own, ok2 := resolve(d)
		if within(strings.ToLower(abs), strings.ToLower(d)) || ok && ok2 && within(strings.ToLower(real), strings.ToLower(own)) {
			return true
		}
	}
	return false
}

// resolve is path with every link in it followed, as a write would follow them. false when a part past the
// deepest folder that exists steps back with "..", which only the write itself would settle.
func resolve(path string) (string, bool) {
	var rest []string
	for p := path; ; {
		if real, err := filepath.EvalSymlinks(p); err == nil {
			if slices.Contains(rest, "..") {
				return "", false
			}
			slices.Reverse(rest)
			return filepath.Join(append([]string{real}, rest...)...), true
		}
		i := strings.LastIndexAny(p, `/`+string(filepath.Separator))
		if i < 0 {
			return "", false
		}
		parent := p[:i]
		if i == 0 {
			parent = p[:1]
		}
		if parent == p {
			return "", false
		}
		rest = append(rest, p[i+1:])
		p = parent
	}
}

// guard reads one Bash command. dir is the folder the next command runs in, unless lost: a cd it couldn't read.
type guard struct {
	git      Git
	dir      string
	lost     bool
	branches map[string]word // the branch a git switch or checkout earlier in the command left in a folder
	depth    int
	sess     Session         // the session the command runs in, for commandRules
	braced   bool            // reading the words a brace expansion made
	fixed    map[string]bool // the pathVars the whole command never sets, so $NAME is the guard's own env's
}

// pathVars are the env vars that name a folder holding a GitHub token, which the guard expands in a path when
// the command doesn't set them itself.
var pathVars = []string{"HOME", "GH_CONFIG_DIR", "XDG_CONFIG_HOME"}

// word is a shell word as it reaches the command, ok when no expansion the guard can't do is in it. raw is how
// it was written. path is the word as a path, with the pathVars the command never sets expanded, pathOK when
// nothing else unread is in it.
type word struct {
	s, raw string
	ok     bool
	path   string
	pathOK bool
	alts   []string // path as each word a brace expansion in it makes, past the first maxBraces cut off
	wide   bool     // the brace expansion makes more than maxBraces words
}

// maxBraces are the words of one brace expansion the guard reads.
const maxBraces = 64

// risky is what an unreadable command must not mention.
var risky = regexp.MustCompile(`push|merge|workflow|api|dispatches|git/refs|\btag|\brelease`)

func (g *guard) script(text string) string {
	if g.depth > 8 {
		return unread("it nests shells deeper than the guard reads")
	}
	g.depth++
	defer func() { g.depth-- }()
	if g.fixed == nil {
		// A script run inside this one (bash -c, eval) is part of its text, so the outer text decides for both.
		g.fixed = map[string]bool{}
		for _, v := range pathVars {
			g.fixed[v] = strings.Count(text, v) == strings.Count(text, "$"+v)+strings.Count(text, "${"+v+"}")
		}
	}
	f, err := syntax.NewParser().Parse(strings.NewReader(text), "")
	if err != nil {
		if risky.MatchString(text) {
			return unread("the shell can't parse it")
		}
		return ""
	}
	why := ""
	syntax.Walk(f, func(n syntax.Node) bool {
		if why == "" {
			why = g.identityNode(n)
		}
		if r, ok := n.(*syntax.Redirect); ok && why == "" {
			why = g.redirect(r)
		}
		if call, ok := n.(*syntax.CallExpr); ok && why == "" {
			words := make([]word, len(call.Args))
			for i, a := range call.Args {
				words[i] = g.word(a)
			}
			why = g.command(words)
		}
		return why == ""
	})
	return why
}

// redirect judges the file a redirection names as a command's path words are judged: one that names a GitHub token
// or pocketd's secrets is denied whether it is read (<, 0<) or written, and a write into a .claude folder of the
// run's folders is denied. A here-doc and a here-string (<<<) are text, and <&N or >&N name a descriptor.
func (g *guard) redirect(r *syntax.Redirect) string {
	switch r.Op {
	case syntax.Hdoc, syntax.DashHdoc, syntax.WordHdoc:
		return ""
	}
	if r.Word == nil {
		return ""
	}
	w := g.word(r.Word)
	if (r.Op == syntax.DplIn || r.Op == syntax.DplOut) && w.ok && (w.s == "-" || strings.Trim(w.s, "0123456789") == "") {
		return ""
	}
	if why := g.paths([]word{{s: "<", raw: "<", ok: true}, w}); why != "" {
		return why
	}
	// paths leaves a ~ it can't expand to the registered rules, which never see a redirection.
	if w.ok && namesToken(w.s, false) {
		return denyTokenRead
	}
	if r.Op != syntax.RdrIn && r.Op != syntax.DplIn {
		return g.settingsWrite(w)
	}
	return ""
}

// settingsWriters are the commands whose path words may be a file or folder they make or change.
var settingsWriters = []string{"cp", "mv", "tee", "mkdir", "touch", "install", "rsync", "ditto", "ln", "sed", "perl",
	"dd", "tar", "unzip", "curl", "wget", "patch", "truncate", "scp"}

// settingsWrite denies a word that names a .claude folder of the run's folders, or a path inside one, as a write
// would land: from the folder the command runs in, with the pathVars and ~ the command never sets expanded, and a
// flag's or dd's value after "=". From a folder the guard can't read, any .claude part of the path counts.
func (g *guard) settingsWrite(a word) string {
	if len(g.sess.Writable) == 0 {
		return ""
	}
	if !a.pathOK {
		return ""
	}
	for _, p := range append([]string{a.path}, a.alts...) {
		ps := []string{argPath(p)}
		if _, v, ok := strings.Cut(p, "="); ok && !strings.HasPrefix(p, "-") {
			ps = append(ps, v)
		}
		for _, p := range ps {
			p = g.home(p)
			switch {
			case p == "" || strings.HasPrefix(p, "~"):
			case filepath.IsAbs(p):
				if inSettings(g.sess, filepath.Clean(p)) {
					return denySettings + p + "."
				}
			case g.lost:
				if slices.Contains(strings.Split(strings.ToLower(filepath.ToSlash(p)), "/"), ".claude") {
					return denySettings + p + "."
				}
			default:
				if inSettings(g.sess, filepath.Join(g.dir, p)) {
					return denySettings + p + "."
				}
			}
		}
	}
	return ""
}

func (g *guard) word(w *syntax.Word) word {
	var raw bytes.Buffer
	syntax.NewPrinter().Print(&raw, w)
	out := word{raw: raw.String(), ok: true, pathOK: true}
	var b, path strings.Builder
	var parts func(ps []syntax.WordPart, quoted bool)
	parts = func(ps []syntax.WordPart, quoted bool) {
		for _, p := range ps {
			switch p := p.(type) {
			case *syntax.Lit:
				b.WriteString(unescape(p.Value, quoted))
				path.WriteString(unescape(p.Value, quoted))
			case *syntax.SglQuoted:
				b.WriteString(p.Value)
				path.WriteString(p.Value)
				out.ok = out.ok && !p.Dollar
				out.pathOK = out.pathOK && !p.Dollar
			case *syntax.DblQuoted:
				parts(p.Parts, true)
			case *syntax.CmdSubst:
				s, ok := g.currentBranchOf(p)
				b.WriteString(s)
				path.WriteString(s)
				out.ok = out.ok && ok
				out.pathOK = out.pathOK && ok
			case *syntax.ParamExp:
				out.ok = false
				if v, ok := g.env(p); ok {
					path.WriteString(v)
				} else {
					out.pathOK = false
				}
			default:
				out.ok, out.pathOK = false, false
			}
		}
	}
	parts(w.Parts, false)
	out.s, out.path = b.String(), path.String()
	if strings.Contains(out.raw, "{") && !g.braced {
		cp := *w
		cp.Parts = slices.Clone(w.Parts)
		if syntax.SplitBraces(&cp) {
			// The words a brace expansion makes are read as they are: their own braces were expanded with it.
			g.braced = true
			defer func() { g.braced = false }()
			for bw, err := range expand.BracesSeq(nil, &cp) {
				if err != nil || len(out.alts) == maxBraces {
					out.wide = true
					break
				}
				a := g.word(bw)
				out.pathOK = out.pathOK && a.pathOK
				out.alts = append(out.alts, a.path)
			}
		}
	}
	return out
}

// env is the value of a plain $NAME or ${NAME} of pathVars that the command never sets.
func (g *guard) env(p *syntax.ParamExp) (string, bool) {
	if p.Param == nil || p.NestedParam != nil || p.Exp != nil || p.Slice != nil || p.Repl != nil || p.Index != nil ||
		p.Length || p.Width || p.Excl || p.IsSet || p.Names != 0 || p.Flags != nil || len(p.Modifiers) > 0 {
		return "", false
	}
	name := p.Param.Value
	if !slices.Contains(pathVars, name) || !g.fixed[name] {
		return "", false
	}
	v := os.Getenv(name)
	return v, v != ""
}

func unescape(s string, quoted bool) string {
	if !strings.Contains(s, `\`) {
		return s
	}
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		if s[i] == '\\' && i+1 < len(s) && (!quoted || strings.IndexByte("$`\"\\\n", s[i+1]) >= 0) {
			i++
		}
		b.WriteByte(s[i])
	}
	return b.String()
}

// currentBranchOf reads the $( ) a Bot writes for the branch it is on, as git branch --show-current, and
// nothing else.
func (g *guard) currentBranchOf(c *syntax.CmdSubst) (string, bool) {
	if len(c.Stmts) != 1 {
		return "", false
	}
	call, ok := c.Stmts[0].Cmd.(*syntax.CallExpr)
	if !ok || len(c.Stmts[0].Redirs) > 0 {
		return "", false
	}
	var words []string
	for _, a := range call.Args {
		w := g.word(a)
		if !w.ok {
			return "", false
		}
		words = append(words, w.s)
	}
	switch strings.Join(words, " ") {
	case "git branch --show-current", "git rev-parse --abbrev-ref HEAD", "git symbolic-ref --short HEAD":
		return g.current(g.dir, g.lost)
	}
	return "", false
}

// wrapped are the commands that run the command after their own flags, with the flags that take a value.
var wrapped = map[string][]string{
	"sudo":    {"-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U", "-T"},
	"exec":    {"-a"},
	"time":    nil,
	"nohup":   nil,
	"builtin": nil,
	"nice":    {"-n"},
	"timeout": {"-s", "-k"},
	"xargs":   {"-I", "-J", "-L", "-n", "-P", "-s", "-d", "-E", "-a", "-R", "-S"},
	"env":     {"-u", "-C", "-P", "-S", "--unset", "--chdir", "--split-string"},
	"command": nil,
}

func (g *guard) command(w []word) string {
	for len(w) > 0 {
		if !w[0].ok {
			// A name the guard can't read may be any command: the registered rules still judge its words.
			return g.rules(w)
		}
		name, args := filepath.Base(w[0].s), w[1:]
		if valued, ok := wrapped[name]; ok {
			var flags []word
			flags, w = splitFlags(args, valued)
			switch name {
			case "command":
				if slices.ContainsFunc(flags, func(f word) bool { return f.s == "-v" || f.s == "-V" }) {
					return ""
				}
			case "timeout":
				w = w[min(1, len(w)):] // the duration
			case "env":
				// env's flags and NAME=value words may change the run's GitHub identity; -S's text is words of
				// the command.
				why, split, chdir, rest := envCommand(flags, w)
				if why != "" {
					return why
				}
				if chdir != nil {
					dir, lost := g.dir, g.lost
					defer func() { g.dir, g.lost = dir, lost }()
					g.dir, g.lost = g.at(g.dir, g.lost, *chdir)
				}
				if w = rest; split != nil {
					if !split.ok {
						return unread("env -S splits a string it can't read")
					}
					text := []string{split.s}
					for _, a := range w {
						text = append(text, a.raw)
					}
					return g.script(strings.Join(text, " "))
				}
			case "sudo":
				var why string
				if why, w = assignWords(w); why != "" {
					return why
				}
			case "xargs":
				// What xargs reads from its input lands after the command, or where -I's string is.
				w = append(slices.Clone(w), word{raw: "<input>"})
				if i := slices.IndexFunc(flags, func(f word) bool { return f.s == "-I" || f.s == "-J" }); i >= 0 && i+1 < len(flags) {
					for j := range w {
						if strings.Contains(w[j].s, flags[i+1].s) {
							w[j].ok = false
						}
					}
				}
			}
			continue
		}
		if why := g.rules(w); why != "" {
			return why
		}
		switch name {
		case "eval":
			return g.eval(args)
		case "bash", "sh", "zsh", "dash", "ksh":
			return g.shell(args)
		case "cd", "pushd":
			_, rest := splitFlags(args, nil)
			if len(rest) == 0 {
				g.dir, g.lost = g.at(g.dir, g.lost, word{s: "~", ok: true})
			} else {
				g.dir, g.lost = g.at(g.dir, g.lost, rest[0])
			}
		case "ln":
			return g.link(args)
		case "git":
			return g.gitCommand(args)
		case "gh":
			return g.gh(args)
		}
		return ""
	}
	return ""
}

// rules is the first deny of the registered command rules. They get each word's readable text, and a name the
// guard can't read as "".
func (g *guard) rules(w []word) string {
	all := make([]string, len(w))
	for i := range w {
		all[i] = w[i].s
	}
	if !w[0].ok {
		all[0] = ""
	}
	for _, rule := range commandRules {
		if why := rule(g.sess, all); why != "" {
			return why
		}
	}
	if why := g.githubWords(w); why != "" {
		return why
	}
	if why := g.paths(w); why != "" {
		return why
	}
	if !w[0].ok || slices.Contains(settingsWriters, filepath.Base(w[0].s)) {
		for _, a := range w[1:] {
			if why := g.settingsWrite(a); why != "" {
				return why
			}
		}
	}
	return ""
}

const (
	denyLostToken  = "The guard can't tell which folder this command runs in (a cd it couldn't read), and from there this path could name a GitHub token. cd to the folder written out in full, or give the path in full."
	denyWideBraces = "The guard reads at most 64 of the words a brace expansion makes, and this one makes more, so it can't tell that none names a GitHub token. Split the command into smaller ones."
	denyLink       = "Bots never link to a GitHub token, a folder that holds one, or a bot's skills, and the guard denies a link whose ends it can't read. Write both ends of the link out in full, and leave tokens and skills where they are."
)

// paths denies a word that, read from the folder the command runs in or with $HOME and $GH_CONFIG_DIR expanded,
// names a GitHub token. The registered rules see a relative path and a variable only as written.
func (g *guard) paths(w []word) string {
	args := make([]string, 0, len(w)-1)
	for _, a := range w[1:] {
		if !a.ok {
			// A word the guard can't read may be a recursive flag.
			args = append(args, "$")
			continue
		}
		args = append(args, a.s)
	}
	recursive := !w[0].ok || readsFolders(filepath.Base(w[0].s), args)
	for _, a := range w[1:] {
		if a.wide {
			return denyWideBraces
		}
		if !a.pathOK {
			continue
		}
		for _, p := range append([]string{a.path}, a.alts...) {
			p = g.home(argPath(p))
			switch {
			case p == "" || strings.HasPrefix(p, "~"):
				// the registered rules read ~ as the home folder
			case filepath.IsAbs(p):
				if namesToken(p, recursive) {
					return denyTokenRead
				}
			case g.lost:
				// From a folder it can't read, a path is as a $VAR/ path: anywhere, so only its own name tells.
				if namesToken(string(filepath.Separator)+p, false) {
					return denyLostToken
				}
			default:
				if namesToken(filepath.Join(g.dir, p), recursive) {
					return denyTokenRead
				}
			}
		}
	}
	return ""
}

// home is p with a leading ~ as the home folder, when the command never sets HOME.
func (g *guard) home(p string) string {
	if p == "~" || strings.HasPrefix(p, "~/") {
		if home := os.Getenv("HOME"); g.fixed["HOME"] && home != "" {
			return home + p[1:]
		}
	}
	return p
}

// link denies ln a path that names a GitHub token or a folder holding one, or a bot's skills, at either end: a
// link made in the same command would not be there yet for the guard to follow when the next command reads
// through it, and a hard link is never followed.
func (g *guard) link(args []word) string {
	for _, a := range args {
		if a.ok && strings.HasPrefix(a.s, "-") {
			continue
		}
		if a.wide || !a.pathOK {
			return denyLink
		}
		for _, p := range append([]string{a.path}, a.alts...) {
			if why := g.linkEnd(g.home(p)); why != "" {
				return why
			}
		}
	}
	return ""
}

// linkEnd is link's deny of one end of a link.
func (g *guard) linkEnd(p string) string {
	if p == "" || strings.HasPrefix(p, "~") {
		return denyLink
	}
	abs := p
	if !filepath.IsAbs(p) {
		if g.lost && namesToken(string(filepath.Separator)+p, true) {
			return denyLink
		}
		abs = filepath.Join(g.dir, p)
	}
	if namesToken(p, true) || namesToken(abs, true) {
		return denyLink
	}
	real, ok := resolve(abs)
	for _, ro := range g.sess.ReadOnly {
		own, ok2 := resolve(ro)
		if within(strings.ToLower(abs), strings.ToLower(ro)) || ok && ok2 && within(strings.ToLower(real), strings.ToLower(own)) {
			return denyLink
		}
	}
	return ""
}

// splitFlags is args' leading flags, and what follows them. A flag in valued takes the next word as its value.
func splitFlags(args []word, valued []string) (flags, rest []word) {
	for i := 0; i < len(args); i++ {
		a := args[i]
		if !a.ok || a.s == "-" || !strings.HasPrefix(a.s, "-") && !strings.HasPrefix(a.s, "+") {
			return args[:i], args[i:]
		}
		if a.s == "--" {
			return args[:i], args[i+1:]
		}
		if slices.Contains(valued, a.s) {
			i++
		}
	}
	return args, nil
}

func (g *guard) eval(args []word) string {
	var text []string
	for _, a := range args {
		if !a.ok {
			if risky.MatchString(a.raw) {
				return unread("eval runs a word it can't expand")
			}
			return ""
		}
		text = append(text, a.s)
	}
	return g.script(strings.Join(text, " "))
}

// shell reads the script a shell is given with -c, in any group of flags (-lc, -ec).
func (g *guard) shell(args []word) string {
	c := false
	for i := 0; i < len(args); i++ {
		a := args[i]
		switch {
		case !a.ok:
			if c && risky.MatchString(a.raw) {
				return unread("the shell runs a script it can't expand")
			}
			return ""
		case a.s == "-o" || a.s == "+o" || a.s == "-O" || a.s == "+O" || a.s == "--rcfile" || a.s == "--init-file":
			i++
		case strings.HasPrefix(a.s, "--"):
		case len(a.s) > 1 && (a.s[0] == '-' || a.s[0] == '+'):
			c = c || a.s[0] == '-' && strings.Contains(a.s, "c")
		case c:
			return g.script(a.s)
		default:
			return "" // a script file
		}
	}
	return ""
}

// at is the folder dir moves to for v, lost when v can't be read. ~ is the home folder when the command never
// sets HOME, and $HOME, $GH_CONFIG_DIR and $XDG_CONFIG_HOME are expanded the same way.
func (g *guard) at(dir string, lost bool, v word) (string, bool) {
	p, ok := v.s, v.ok
	if !ok && v.pathOK {
		p, ok = v.path, true
	}
	p = g.home(p)
	switch {
	case !ok || p == "-" || strings.HasPrefix(p, "~"):
		return "", true
	case filepath.IsAbs(p):
		return filepath.Clean(p), false
	default:
		return filepath.Join(dir, p), lost
	}
}

// current is the branch checked out in dir when the command reaches it.
func (g *guard) current(dir string, lost bool) (string, bool) {
	if lost {
		return "", false
	}
	if b, ok := g.branches[dir]; ok {
		return b.s, b.ok
	}
	if g.git.Branch == nil {
		return "", false
	}
	b := g.git.Branch(dir)
	return b, b != ""
}

func (g *guard) gitCommand(args []word) string {
	dir, lost := g.dir, g.lost
	config := false
	for len(args) > 0 && args[0].ok && strings.HasPrefix(args[0].s, "-") {
		a := args[0].s
		args = args[1:]
		flag, value, eq := strings.Cut(a, "=")
		switch flag {
		case "-C", "--git-dir", "--work-tree":
			v := word{s: value, ok: true}
			if !eq {
				if len(args) == 0 {
					return ""
				}
				v, args = args[0], args[1:]
			}
			dir, lost = g.at(dir, lost, v)
		case "-c", "--config-env", "--namespace", "--super-prefix":
			if !eq && len(args) > 0 {
				key := strings.ToLower(args[0].s)
				config = config || !args[0].ok || strings.HasPrefix(key, "push.") || strings.HasPrefix(key, "remote.") || strings.HasPrefix(key, "alias.")
				args = args[1:]
			}
		}
	}
	if len(args) == 0 || !args[0].ok {
		return ""
	}
	switch args[0].s {
	case "push":
		if config {
			return unread("it sets push or remote config for this push")
		}
		return g.push(args[1:], dir, lost)
	case "switch", "checkout":
		g.switched(args[0].s, args[1:], dir, lost)
	}
	return ""
}

// switched notes the branch a git switch or checkout leaves in dir.
func (g *guard) switched(verb string, args []word, dir string, lost bool) {
	if lost {
		return
	}
	var pos []word
	for i := 0; i < len(args); i++ {
		a := args[i]
		switch {
		case !a.ok:
			pos = append(pos, a)
		case a.s == "--":
			return // paths: no branch moves
		case slices.Contains([]string{"-c", "-C", "-b", "-B", "--create", "--force-create", "--orphan"}, a.s) && i+1 < len(args):
			g.branches[dir] = args[i+1]
			return
		case a.s == "--detach" || a.s == "-d":
			g.branches[dir] = word{}
			return
		case !strings.HasPrefix(a.s, "-"):
			pos = append(pos, a)
		}
	}
	if len(pos) > 0 && (verb == "switch" || len(pos) == 1) {
		g.branches[dir] = pos[0]
	}
}

func (g *guard) push(args []word, dir string, lost bool) string {
	var pos []word
	flags := true
	for i := 0; i < len(args); i++ {
		a := args[i]
		switch {
		case !a.ok || !flags || !strings.HasPrefix(a.s, "-"):
			pos = append(pos, a)
		case a.s == "--":
			flags = false
		case a.s == "--all" || a.s == "--branches" || a.s == "--mirror":
			return denyMain
		case a.s == "--tags" || a.s == "--follow-tags":
			return denyTag
		case slices.Contains([]string{"--repo", "-o", "--push-option", "--receive-pack", "--exec"}, a.s):
			i++
		}
	}
	if len(pos) <= 1 {
		branch, ok := g.current(dir, lost)
		switch {
		case !ok:
			return unread("it can't tell which branch is checked out where the push runs")
		case isMain(branch):
			return denyMain
		case g.git.PushesTo != nil && isMain(g.git.PushesTo(dir, branch)):
			return denyMain
		}
		return ""
	}
	if len(pos) > 2 && pos[1].ok && pos[1].s == "tag" {
		return denyTag // git push origin tag v1
	}
	for _, ref := range pos[1:] {
		if !ref.ok {
			return unread("the push's refspec " + ref.raw + " holds a variable or $( )")
		}
		spec := strings.TrimPrefix(ref.s, "+")
		if spec == ":" || strings.Contains(spec, "*") {
			return denyMain // matching and wildcard refspecs reach main too
		}
		src, dst, _ := strings.Cut(spec, ":")
		dst = cmp.Or(dst, src)
		if isTagRef(src) || isTagRef(dst) {
			return denyTag
		}
		if dst == "HEAD" || dst == "@" {
			branch, ok := g.current(dir, lost)
			if !ok {
				return unread("it can't tell which branch " + dst + " is where the push runs")
			}
			dst = branch
		}
		if isMain(dst) {
			return denyMain
		}
		// A bare name is a tag's name when the push's folder holds that tag: git then sends it under refs/tags.
		for _, side := range []string{src, dst} {
			if side == "" || side == "HEAD" || side == "@" || strings.HasPrefix(side, "refs/") || strings.HasPrefix(side, "heads/") {
				continue
			}
			tag, ok := g.tag(dir, lost, side)
			if !ok {
				return unread("it can't tell whether " + side + " is a tag where the push runs")
			}
			if tag {
				return denyTag
			}
		}
	}
	return ""
}

// remembered asks git each question once per call: a script can name the same ref hundreds of times, each
// question is a git process, and a guard that runs past the hook's timeout lets claude run the tool unchecked.
// The script hasn't run yet, so every answer is about the folder as it is now.
func (g Git) remembered() Git {
	type tagAnswer struct{ tag, ok bool }
	out := Git{}
	if g.Branch != nil {
		out.Branch = remember(g.Branch)
	}
	if g.PushesTo != nil {
		pushes := remember(func(k [2]string) string { return g.PushesTo(k[0], k[1]) })
		out.PushesTo = func(dir, branch string) string { return pushes([2]string{dir, branch}) }
	}
	if g.Tag != nil {
		tags := remember(func(k [2]string) tagAnswer {
			tag, ok := g.Tag(k[0], k[1])
			return tagAnswer{tag, ok}
		})
		out.Tag = func(dir, name string) (bool, bool) {
			a := tags([2]string{dir, name})
			return a.tag, a.ok
		}
	}
	return out
}

// remember is ask answering each key once.
func remember[K comparable, V any](ask func(K) V) func(K) V {
	seen := map[K]V{}
	return func(k K) V {
		v, ok := seen[k]
		if !ok {
			v = ask(k)
			seen[k] = v
		}
		return v
	}
}

// tag tells whether name is a tag in dir, and not ok when the guard can't ask.
func (g *guard) tag(dir string, lost bool, name string) (tag, ok bool) {
	if lost || g.git.Tag == nil {
		return false, false
	}
	return g.git.Tag(dir, name)
}

func isMain(ref string) bool {
	ref = strings.TrimPrefix(ref, "refs/")
	ref = strings.TrimPrefix(ref, "heads/")
	return ref == "main" || ref == "master"
}

// isTagRef is a refspec side written out as a tag's ref, as refs/tags/v1 or tags/v1.
func isTagRef(ref string) bool {
	return strings.HasPrefix(strings.TrimPrefix(ref, "refs/"), "tags/")
}

var (
	mergeMutation  = regexp.MustCompile(`mergePullRequest|enablePullRequestAutoMerge|mergeBranch|enqueuePullRequest`)
	refMutation    = regexp.MustCompile(`\bupdateRefs?\b`)
	mergeEndpoint  = regexp.MustCompile(`(^|/)pulls/[^/]+/merge$|(^|/)merges$`)
	mainRef        = regexp.MustCompile(`(^|/)git/refs/heads/(main|master)$`)
	dispatch       = regexp.MustCompile(`(^|/)actions/workflows/[^/]+/dispatches$`)
	productionWord = regexp.MustCompile(`(?i)(^|[^a-z])prod`)
	tagEndpoint    = regexp.MustCompile(`(^|/)(releases|git/tags|git/refs/tags)($|/)`)
	refsEndpoint   = regexp.MustCompile(`(^|/)git/refs$`)
)

func (g *guard) gh(args []word) string {
	var pos []int
	for i := 0; i < len(args); i++ {
		switch a := args[i]; {
		case a.ok && (a.s == "-R" || a.s == "--repo"):
			i++
		case !a.ok || !strings.HasPrefix(a.s, "-"):
			pos = append(pos, i)
		}
	}
	if len(pos) < 2 {
		return ""
	}
	area, verb := args[pos[0]], args[pos[1]]
	if !area.ok || !verb.ok {
		if risky.MatchString(area.raw + " " + verb.raw) {
			return unread("gh is given a command it can't expand")
		}
		return ""
	}
	switch {
	case area.s == "pr" && verb.s == "merge":
		return denyMerge
	case area.s == "release" && slices.Contains([]string{"create", "edit", "upload", "delete", "delete-asset"}, verb.s):
		return denyTag
	case area.s == "workflow" && verb.s == "run":
		return workflowRun(args[pos[1]+1:])
	case area.s == "api":
		return g.api(args[pos[0]+1:])
	case area.s == "alias" && verb.s == "set" && len(pos) >= 4:
		// An alias runs later under another name, so what it expands to is read now.
		if x := args[pos[3]]; !x.ok {
			return unread("the alias expands to a word it can't read")
		} else if script, ok := strings.CutPrefix(x.s, "!"); ok {
			return g.script(script)
		} else {
			return g.script("gh " + x.s)
		}
	}
	return ""
}

func workflowRun(args []word) string {
	for i, a := range args {
		if !a.ok {
			return unread("the workflow run is given " + a.raw)
		}
		if productionWord.MatchString(a.s) {
			return denyProduction
		}
		if ref, ok := strings.CutPrefix(a.s, "--ref="); ok && isMain(ref) || (a.s == "--ref" || a.s == "-r") && i+1 < len(args) && isMain(args[i+1].s) {
			return denyProduction
		}
	}
	return ""
}

// apiValued are gh api's flags that take the next word as their value.
var apiValued = []string{"-X", "--method", "-f", "--raw-field", "-F", "--field", "-H", "--header", "--input", "-q", "--jq", "-t", "--template", "--hostname", "--cache", "-p", "--preview"}

// api reads gh api's endpoint, method and GraphQL query.
func (g *guard) api(args []word) string {
	var endpoint *word
	method, fields, tagged := "", false, false
	var queries []word
	for i := 0; i < len(args); i++ {
		a := args[i]
		flag, value, eq := strings.Cut(a.s, "=")
		val := word{s: value, raw: value, ok: a.ok}
		if a.ok && !eq && slices.Contains(apiValued, flag) {
			if i+1 >= len(args) {
				break
			}
			i++
			val = args[i]
		}
		switch {
		case endpoint == nil && (!a.ok || !strings.HasPrefix(a.s, "-")):
			endpoint = &args[i]
		case flag == "-X" || flag == "--method":
			method = strings.ToUpper(val.s)
		case flag == "-f" || flag == "--raw-field" || flag == "-F" || flag == "--field":
			fields = true
			k, v, _ := strings.Cut(val.s, "=")
			file, isFile := strings.CutPrefix(v, "@")
			switch {
			case k != "query":
			case !val.ok:
				queries = append(queries, word{raw: val.raw})
			case isFile && (flag == "-F" || flag == "--field"):
				queries = append(queries, word{raw: file})
			default:
				queries = append(queries, word{s: v, ok: true})
			}
		case flag == "--input":
			fields = true
			in := val.s
			if !val.ok {
				in = val.raw
			}
			queries = append(queries, word{raw: in})
		}
		if mergeMutation.MatchString(a.s) || mergeMutation.MatchString(val.s) {
			return denyMerge
		}
		tagged = tagged || strings.Contains(val.s, "refs/tags/")
	}
	if endpoint == nil {
		return ""
	}
	if !endpoint.ok {
		if risky.MatchString(endpoint.raw) || strings.Contains(endpoint.raw, "graphql") {
			return unread("the API endpoint " + endpoint.raw + " holds a variable or $( )")
		}
		return ""
	}
	path, _, _ := strings.Cut(strings.TrimPrefix(endpoint.s, "/"), "?")
	if method == "" && fields {
		method = "POST"
	}
	switch {
	case mergeEndpoint.MatchString(path):
		return denyMerge
	case mainRef.MatchString(path) && method != "" && method != "GET":
		return denyMain
	case dispatch.MatchString(path):
		return denyProduction
	case method != "" && method != "GET" && (tagEndpoint.MatchString(path) || refsEndpoint.MatchString(path) && tagged):
		return denyTag
	case path != "graphql":
		return ""
	}
	for _, q := range queries {
		text := q.s
		if !q.ok {
			b, ok := g.read(q.raw)
			if !ok {
				return unread("it can't read the GraphQL query from " + q.raw)
			}
			text = b
		}
		if mergeMutation.MatchString(text) {
			return denyMerge
		}
		if refMutation.MatchString(text) {
			return denyMain
		}
	}
	return ""
}

// read is the file a command names, as it would find it.
func (g *guard) read(name string) (string, bool) {
	if name == "" || name == "-" || strings.ContainsAny(name, "$`") {
		return "", false
	}
	if !filepath.IsAbs(name) {
		if g.lost {
			return "", false
		}
		name = filepath.Join(g.dir, name)
	}
	b, err := os.ReadFile(name)
	return string(b), err == nil
}

// Hook is the guard as a PreToolUse hook: what it prints for the hook's input (a deny or an ask), or nothing to let
// the call go on as if there were no hook. Input it can't read is let through.
func Hook(input []byte, s Session) []byte {
	var c Call
	if json.Unmarshal(input, &c) != nil {
		return nil
	}
	decision, why := Decide(c, s)
	if decision == "" {
		return nil
	}
	out, _ := json.Marshal(map[string]any{"hookSpecificOutput": map[string]string{
		"hookEventName": "PreToolUse", "permissionDecision": decision, "permissionDecisionReason": why,
	}})
	return out
}
