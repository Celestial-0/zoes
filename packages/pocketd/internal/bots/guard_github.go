package bots

import (
	"encoding/json"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"

	"mvdan.cc/sh/v3/syntax"

	"pocketd/internal/botstore"
)

// The guard's GitHub rules (decisions 22-23). No bot or worker ever reads a GitHub token, whatever identity it
// acts as: git and gh sign in for it. A bot that acts as the owner changes GitHub only through an allow-list.
// They plug into Guard through its seams.
func init() {
	callRules = append(callRules, tokenFileRule)
	commandRules = append(commandRules, tokenCommandRule, ownLoginRule)
}

const denyIdentity = "Zoes sets the GitHub identity this run acts as through its env (GH_CONFIG_DIR, GH_TOKEN, GITHUB_TOKEN, GH_HOST, GH_ENTERPRISE_TOKEN, and git's GIT_CONFIG_*, GIT_ASKPASS and GIT_SSH_COMMAND): a command never sets, unsets or clears them, nor runs with an emptied env (env -i). Run gh and git as they are; if the run needs another GitHub identity, ask the owner."

const denyTokenRead = "Bots never read a GitHub token or a file that holds one: git and gh already sign in as the GitHub identity the owner chose for this bot. If a command needs more access, say what it needs and ask the owner."

// tokenFiles are file names that hold a GitHub token wherever they are: git's stored credentials and .netrc.
// gh's hosts.yml is one only inside a gh folder (see namesToken).
var tokenFiles = []string{".git-credentials", ".netrc", "_netrc"}

// tokenHomes are the paths under a home folder that hold a GitHub token, matched however the command spells
// the home folder ($HOME reaches the guard as nothing).
var tokenHomes = []string{".config/gh", ".git-credentials", ".netrc", ".config/git/credentials"}

// tokenDir is pocketd's folder of the App's gh config folders, one per repository (<home>/state/bots-github).
const tokenDir = "bots-github"

// tokenEnv are the env vars gh and other tools take a GitHub token from.
var tokenEnv = []string{"GH_TOKEN", "GITHUB_TOKEN", "GH_ENTERPRISE_TOKEN", "GITHUB_ENTERPRISE_TOKEN"}

// recursiveReaders are commands that read every file under a folder they are given.
var recursiveReaders = []string{"grep", "egrep", "fgrep", "rg", "ag", "ack", "tar", "zip", "7z", "cp", "rsync", "scp", "find"}

// recursiveFlags are the short and long flags without which a copy or archive reads no folder's files: cp x ~/
// writes into the home folder and reads none of ~/.config/gh.
var recursiveFlags = map[string]struct {
	short string
	long  []string
}{
	"cp":    {"rRa", []string{"--recursive", "--archive"}},
	"scp":   {"r", nil},
	"rsync": {"ra", []string{"--recursive", "--archive"}},
	"zip":   {"rR", []string{"--recurse-paths", "--recurse-patterns"}},
}

// readsFolders is whether name, run with args, reads every file under a folder it is given. A flag the guard
// can't read (a $VAR or a substitution) may be a recursive one.
func readsFolders(name string, args []string) bool {
	if !slices.Contains(recursiveReaders, name) {
		return false
	}
	f, ok := recursiveFlags[name]
	if !ok {
		return true
	}
	for _, a := range args {
		switch long, _, _ := strings.Cut(a, "="); {
		case a == "--":
			return false
		case strings.ContainsAny(a, "$`"):
			return true
		case strings.HasPrefix(a, "--"):
			if slices.Contains(f.long, long) {
				return true
			}
		case strings.HasPrefix(a, "-") && strings.ContainsAny(a[1:], f.short):
			return true
		}
	}
	return false
}

// fileTools are claude's tools that take a path, and whether they read everything under a folder.
var fileTools = map[string]bool{"Read": false, "Write": false, "Edit": false, "MultiEdit": false,
	"NotebookEdit": false, "NotebookRead": false, "Grep": true, "Glob": true, "LS": true}

// secretState is pocketd's state folder as the guard was told it: its secrets.json (connector secrets where no
// keyring answers) and mcp/ (each run's MCP config, its secrets filled) hold secrets no bot reads (decision 25).
var secretState struct {
	sync.Mutex
	dir string
}

// SecretsUnder tells the guard pocketd's state folder; "" forgets it.
func SecretsUnder(state string) {
	secretState.Lock()
	secretState.dir = state
	secretState.Unlock()
}

// tokenPaths are the absolute folders and files that hold a GitHub token on this machine, as the guard finds
// them in the bot's own env, each also as it lands once its links are followed.
func tokenPaths() []string {
	gh, x := os.Getenv("GH_CONFIG_DIR"), os.Getenv("XDG_CONFIG_HOME")
	home, _ := os.UserHomeDir()
	secretState.Lock()
	st := secretState.dir
	secretState.Unlock()
	key := home + "\x00" + x + "\x00" + gh + "\x00" + st
	tokenPathsMemo.Lock()
	defer tokenPathsMemo.Unlock()
	if tokenPathsMemo.key == key && tokenPathsMemo.paths != nil {
		return tokenPathsMemo.paths
	}
	ps := []string{}
	add := func(p string) {
		if filepath.IsAbs(p) && p != "/dev/null" {
			p = filepath.Clean(p)
			ps = append(ps, p)
			if real, ok := resolve(p); ok && real != p {
				ps = append(ps, real)
			}
		}
	}
	if home != "" {
		for _, h := range tokenHomes {
			add(filepath.Join(home, filepath.FromSlash(h)))
		}
	}
	if x != "" {
		add(filepath.Join(x, "gh"))
		add(filepath.Join(x, "git", "credentials"))
	}
	add(gh)
	// An App-mode bot's gh config sits in pocketd's folder of every repository's token: all of it is guarded.
	sep := string(filepath.Separator)
	if i := strings.Index(gh, sep+tokenDir+sep); i >= 0 {
		add(gh[:i+1+len(tokenDir)])
	}
	if st != "" {
		add(filepath.Join(st, "secrets.json"))
		add(filepath.Join(st, "mcp"))
	}
	tokenPathsMemo.key, tokenPathsMemo.paths = key, ps
	return ps
}

// tokenPathsMemo keeps tokenPaths for the env it was found in: the guard asks for every word of a command.
var tokenPathsMemo struct {
	sync.Mutex
	key   string
	paths []string
}

// namesToken is whether p, as a command or tool names it, is or holds a GitHub token. recursive is a reader
// that reads everything under a folder, for which a folder holding a token counts too. Names are compared in
// any case (macOS's disk ignores it), an absolute p also as it lands once its links are followed, and a p with
// glob characters as every path it could name: by its pattern and by what it matches on disk.
func namesToken(p string, recursive bool) bool {
	if p == "" {
		return false
	}
	if p == "~" || strings.HasPrefix(p, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			p = home + p[1:]
		}
	}
	if tokenShaped(p, recursive) {
		return true
	}
	if !filepath.IsAbs(p) {
		return false
	}
	if real, ok := resolve(p); ok && tokenShaped(real, recursive) {
		return true
	}
	if !hasGlob(p) {
		return false
	}
	budget := maxGlobReads
	matches, whole := globPaths(p, &budget)
	if !whole {
		return true // too wide to read through: it might name one
	}
	for _, m := range matches {
		if tokenShaped(m, recursive) {
			return true
		}
		if real, ok := resolve(m); ok && tokenShaped(real, recursive) {
			return true
		}
	}
	return false
}

// tokenShaped is whether p, by its name alone, is or holds a token. Each part is compared in lower case, and a
// glob part matches the names it could expand to. A part that is only wildcards (*, ?, [..]) doesn't count where
// a token name can sit in any folder, or `cat *` would be a token read everywhere; what it matches on disk does.
func tokenShaped(p string, recursive bool) bool {
	p = filepath.Clean(p)
	segs := strings.Split(strings.ToLower(filepath.ToSlash(p)), "/")
	n := len(segs)
	base := segs[n-1]
	for _, f := range tokenFiles {
		if segIs(base, f, false) {
			return true
		}
	}
	rooted := n == 2 && segs[0] == "" // "$GH_CONFIG_DIR"/hosts.yml reaches the guard as /hosts.yml
	if segIs(base, "hosts.yml", true) && (rooted || n >= 2 && segIs(segs[n-2], "gh", true) &&
		(segIs(base, "hosts.yml", false) || segIs(segs[n-2], "gh", false))) {
		return true
	}
	for _, s := range segs {
		if segIs(s, tokenDir, false) {
			return true
		}
	}
	for _, h := range tokenHomes {
		hs := strings.Split(h, "/")
		for i := 0; i+len(hs) <= n; i++ {
			if segsAre(segs[i:i+len(hs)], hs, false) {
				return true
			}
		}
	}
	if !filepath.IsAbs(p) {
		return false
	}
	for _, t := range tokenPaths() {
		ts := strings.Split(strings.ToLower(filepath.ToSlash(t)), "/")
		if len(segs) >= len(ts) && segsAre(segs[:len(ts)], ts, true) || recursive && len(ts) >= len(segs) && segsAre(segs, ts[:len(segs)], true) {
			return true
		}
	}
	return false
}

// segsAre is whether each part of pats matches the name in names at its place.
func segsAre(pats, names []string, wild bool) bool {
	for i := range pats {
		if !segIs(pats[i], names[i], wild) {
			return false
		}
	}
	return true
}

// segIs is whether the path part pat, in lower case, is or as a glob could be name, as the shell matches it: a
// wildcard doesn't match a leading dot. wild lets a part that is only wildcards count.
func segIs(pat, name string, wild bool) bool {
	if !hasGlob(pat) {
		return pat == name
	}
	if !wild && !literalIn(pat) {
		return false
	}
	if strings.HasPrefix(name, ".") && !strings.HasPrefix(pat, ".") {
		return false
	}
	ok, err := filepath.Match(pat, name)
	return ok || err != nil && pat == name // a pattern the shell can't read it takes as it is
}

// literalIn is whether a glob part has a character outside its wildcards other than a dot.
func literalIn(pat string) bool {
	for i := 0; i < len(pat); i++ {
		switch c := pat[i]; c {
		case '*', '?', '.':
		case '[':
			if j := strings.IndexByte(pat[i+1:], ']'); j >= 0 {
				i += j + 1
			}
		default:
			return true
		}
	}
	return false
}

// hasGlob is whether p has a character the shell expands as a glob.
func hasGlob(p string) bool { return strings.ContainsAny(p, "*?[") }

const (
	maxGlobReads = 256 // the folders one glob may read on disk before the guard calls it a token
	maxGlobPaths = 4096
)

// globPaths are the paths the absolute glob pattern matches on disk, each name matched in any case. false when
// it reads more than budget folders or makes too many paths.
func globPaths(pattern string, budget *int) ([]string, bool) {
	segs := strings.Split(filepath.ToSlash(filepath.Clean(pattern)), "/")
	paths := []string{string(filepath.Separator)}
	for _, s := range segs[1:] {
		if s == "" {
			continue
		}
		var next []string
		for _, dir := range paths {
			if !hasGlob(s) {
				next = append(next, filepath.Join(dir, s))
				continue
			}
			if *budget--; *budget < 0 {
				return nil, false
			}
			entries, err := os.ReadDir(dir)
			if err != nil {
				continue
			}
			for _, e := range entries {
				if segIs(strings.ToLower(s), strings.ToLower(e.Name()), true) {
					next = append(next, filepath.Join(dir, e.Name()))
				}
			}
		}
		if len(next) > maxGlobPaths {
			return nil, false
		}
		paths = next
	}
	return paths, true
}

// within is whether p is dir or inside it.
func within(p, dir string) bool {
	sep := string(filepath.Separator)
	return p == dir || strings.HasPrefix(p, strings.TrimSuffix(dir, sep)+sep)
}

// argPath is the path a command's argument names: a flag's value after "=", or curl's "@file".
func argPath(a string) string {
	if strings.HasPrefix(a, "-") {
		_, v, ok := strings.Cut(a, "=")
		if !ok {
			return ""
		}
		a = v
	}
	return strings.TrimPrefix(a, "@")
}

// positional are args that are not flags.
func positional(args []string) []string {
	var pos []string
	for _, a := range args {
		if !strings.HasPrefix(a, "-") {
			pos = append(pos, a)
		}
	}
	return pos
}

// gitSub is git's subcommand past its own flags, and what follows it.
func gitSub(args []string) (string, []string) {
	for i := 0; i < len(args); i++ {
		switch a := args[i]; {
		case a == "-C" || a == "-c" || a == "--git-dir" || a == "--work-tree" || a == "--namespace":
			i++
		case strings.HasPrefix(a, "-"):
		default:
			return a, args[i+1:]
		}
	}
	return "", nil
}

// tokenCommandRule denies a command that prints a GitHub token or reads a file that holds one.
func tokenCommandRule(_ Session, args []string) string {
	if len(args) == 0 {
		return ""
	}
	name, rest := filepath.Base(args[0]), args[1:]
	if readsToken(name, rest) {
		return denyTokenRead
	}
	recursive := readsFolders(name, rest)
	if args[0] == "" {
		// A name the guard can't read may be any of the commands that print a token, or a recursive reader.
		for _, n := range unreadTokenReaders {
			// security alone reads its commands from stdin, but so does any command with no args.
			if readsToken(n, rest) && (n != "security" || len(rest) > 0) {
				return denyTokenRead
			}
		}
		recursive = true
	}
	for _, a := range rest {
		if namesToken(argPath(a), recursive) {
			return denyTokenRead
		}
	}
	return ""
}

// unreadTokenReaders are the token printers a command whose name can't be read is checked as. secret-tool and
// git's credential-* helpers are left out: their "lookup", "search" and "get" are what many other commands take.
var unreadTokenReaders = []string{"gh", "git", "security", "printenv", "pocketd"}

// readsToken is whether the command name runs with args prints a token: gh's, git's credential helpers',
// the keychain's, a token var, or pocketd's own credential helper.
func readsToken(name string, args []string) bool {
	pos := positional(args)
	at := func(i int) string {
		if i < len(pos) {
			return pos[i]
		}
		return ""
	}
	switch name {
	case "gh":
		switch at(0) + " " + at(1) {
		case "auth token", "auth git-credential":
			return true
		case "auth status":
			return slices.ContainsFunc(args, func(a string) bool {
				return a == "-t" || a == "--show-token" || strings.HasPrefix(a, "--show-token=")
			})
		case "config get":
			return slices.ContainsFunc(pos[2:], func(a string) bool { return strings.Contains(strings.ToLower(a), "token") })
		}
	case "git":
		sub, rest := gitSub(args)
		return sub == "credential" && slices.Contains(positional(rest), "fill") ||
			strings.HasPrefix(sub, "credential-") && slices.Contains(positional(rest), "get")
	case "security":
		// With no subcommand, or -i or -p (a prompt) before it, security reads its commands from stdin.
		v := at(0)
		for _, a := range args {
			if !strings.HasPrefix(a, "-") {
				break
			}
			if strings.ContainsAny(a[1:], "ip") {
				return true
			}
		}
		return v == "" || strings.HasPrefix(v, "find-") && strings.HasSuffix(v, "-password") || v == "dump-keychain" || v == "export"
	case "secret-tool":
		return at(0) == "lookup" || at(0) == "search"
	case "printenv":
		return slices.ContainsFunc(pos, func(a string) bool { return slices.Contains(tokenEnv, a) })
	case "pocketd", "zoes", "anywhere":
		return at(0) == "git-credential"
	}
	return strings.HasPrefix(name, "git-credential-") && slices.Contains(pos, "get")
}

// tokenFileRule denies a file tool a path that is or holds a GitHub token.
func tokenFileRule(_ Session, c Call) string {
	recursive, ok := fileTools[c.Tool]
	if !ok {
		return ""
	}
	var in struct {
		FilePath     string `json:"file_path"`
		NotebookPath string `json:"notebook_path"`
		Path         string `json:"path"`
		Pattern      string `json:"pattern"`
	}
	json.Unmarshal(c.Input, &in)
	paths := []string{in.FilePath, in.NotebookPath, in.Path}
	if recursive && in.Path == "" {
		paths = append(paths, c.Cwd)
	}
	if c.Tool == "Glob" {
		paths = append(paths, globRoot(in.Pattern))
	}
	for _, p := range paths {
		if p != "" && !filepath.IsAbs(p) && !strings.HasPrefix(p, "~") {
			base := c.Cwd
			if in.Path != "" && p != in.Path {
				base = in.Path
			}
			p = filepath.Join(base, p)
		}
		if namesToken(p, recursive) {
			return denyTokenRead
		}
	}
	return ""
}

// globRoot is the folder a glob pattern searches from: its segments before the first wildcard.
func globRoot(pattern string) string {
	segs := strings.Split(pattern, "/")
	for i, s := range segs {
		if strings.ContainsAny(s, "*?[{") {
			if i == 0 {
				return ""
			}
			return strings.Join(segs[:i], "/")
		}
	}
	return pattern
}

// The own-login rules (decision 23). A run whose GitHub identity is the owner signs in to GitHub as the owner,
// so GitHub can't tell its writes from the owner's own. The guard lets it change GitHub only by the writes on an
// allow-list: push a branch of its own, open or edit a pull request or issue, comment, label, react. In this
// mode the guard is a seatbelt, not a sandbox: a script file, an interpreter's own HTTP client or a build tool
// still reaches GitHub as the owner.

const (
	denyOwnApprove    = "Bots never approve a pull request. This bot acts on GitHub as the owner, so its approval would count as the owner's own: report that the pull request is ready for the owner's review instead."
	denyOwnWrite      = "This bot acts on GitHub as the owner, so the guard lets it change GitHub only by pushing a branch of its own, opening or editing a pull request or issue, commenting and labelling. Ask the owner to do this themselves: "
	denyOwnUnreadName = "This bot acts on GitHub as the owner, and the guard cannot check a command whose name it cannot read. Write the command name literally (gh, curl, git, ...), not through a variable or a substitution."
	denyOwnUnread     = "This bot acts on GitHub as the owner, and the guard could not read where this command writes on GitHub, so it is denied. Use gh pr, gh issue, or a gh api call with its endpoint, method and fields written out."
)

// ownLogin is whether s acts on GitHub as the owner: an owner-identity run, or no run at all (fail closed).
func ownLogin(s Session) bool {
	return s.Run == nil || s.Run.Identity == botstore.IdentityOwner
}

// ownLoginRule denies an own-login run a GitHub write off the allow-list, by gh, curl, wget or httpie, and a
// command whose name the guard can't read (args[0] == ""), since it may be any of them.
func ownLoginRule(s Session, args []string) string {
	if len(args) == 0 || !ownLogin(s) {
		return ""
	}
	if args[0] == "" {
		return denyOwnUnreadName
	}
	name, rest := filepath.Base(args[0]), args[1:]
	switch name {
	case "gh":
		return ownLoginGH(rest)
	case "curl":
		return ownLoginHTTP(curlRequest(rest))
	case "wget":
		return ownLoginHTTP(wgetRequest(rest))
	case "http", "https", "xh", "xhs":
		return ownLoginHTTP(httpieRequest(rest))
	}
	return ""
}

// ghWords are gh's args that are not flags, past -R/--repo's value: its command, subcommand and operands.
func ghWords(args []string) []string {
	var w []string
	for i := 0; i < len(args); i++ {
		switch a := args[i]; {
		case a == "-R" || a == "--repo":
			i++
		case strings.HasPrefix(a, "-"):
		default:
			w = append(w, a)
		}
	}
	return w
}

// ownLoginGH denies gh's commands that change what guards a repository or the owner's account, an approving
// review, and an api call off the allow-list.
func ownLoginGH(args []string) string {
	words := ghWords(args)
	at := func(i int) string {
		if i < len(words) {
			return words[i]
		}
		return ""
	}
	cmd, sub := at(0), at(1)
	switch {
	case slices.Contains([]string{"secret", "variable", "ruleset", "extension", "ext"}, cmd),
		cmd == "repo" && slices.Contains([]string{"edit", "delete", "rename", "archive", "unarchive", "deploy-key"}, sub),
		cmd == "auth" && slices.Contains([]string{"login", "logout", "refresh", "switch", "setup-git"}, sub),
		(cmd == "ssh-key" || cmd == "gpg-key") && (sub == "add" || sub == "delete"):
		return denyOwnWrite + strings.TrimSpace("gh "+cmd+" "+sub) + "."
	case cmd == "pr" && sub == "review" && approves(args):
		return denyOwnApprove
	case cmd == "api":
		return ownLoginAPI(args[slices.Index(args, "api")+1:])
	}
	return ""
}

// approves is whether gh pr review's args approve: --approve, or -a alone or in a group of short flags.
func approves(args []string) bool {
	return slices.ContainsFunc(args, func(a string) bool {
		return a == "--approve" || strings.HasPrefix(a, "--approve=") ||
			len(a) > 1 && a[0] == '-' && a[1] != '-' && strings.Contains(a[1:], "a")
	})
}

// ghAPIValued are gh api's flags that take a value, other than the method, fields and input.
var ghAPIValued = []string{"-H", "--header", "-q", "--jq", "-t", "--template", "--hostname", "--cache", "-p", "--preview"}

// ownLoginAPI decides a gh api call: a read passes, a GraphQL mutation must be on the allow-list, a REST write
// must match ownLoginWrites.
func ownLoginAPI(args []string) string {
	var endpoint, method string
	var fields []string
	methodSet, input := false, false
	for i := 0; i < len(args); i++ {
		a := args[i]
		value := func() string {
			if i+1 < len(args) {
				i++
				return args[i]
			}
			return ""
		}
		switch {
		case a == "-X" || a == "--method":
			method, methodSet = value(), true
		case strings.HasPrefix(a, "--method="):
			method, methodSet = strings.TrimPrefix(a, "--method="), true
		case strings.HasPrefix(a, "-X"):
			method, methodSet = a[2:], true
		case a == "-f" || a == "-F" || a == "--field" || a == "--raw-field":
			fields = append(fields, value())
		case strings.HasPrefix(a, "--field=") || strings.HasPrefix(a, "--raw-field="):
			_, v, _ := strings.Cut(a, "=")
			fields = append(fields, v)
		case strings.HasPrefix(a, "-f") || strings.HasPrefix(a, "-F"):
			fields = append(fields, a[2:])
		case a == "--input":
			input = true
			value()
		case strings.HasPrefix(a, "--input="):
			input = true
		case slices.Contains(ghAPIValued, a):
			value()
		case strings.HasPrefix(a, "-"):
		case endpoint == "":
			endpoint = a
		}
	}
	if methodSet && method == "" {
		return denyOwnUnread
	}
	endpoint = strings.TrimPrefix(endpoint, "https://api.github.com")
	endpoint, query, _ := strings.Cut(strings.TrimPrefix(endpoint, "/"), "?")
	body := len(fields) > 0 || input
	fields = append(queryFields(query), fields...)
	if endpoint == "" || strings.Contains(endpoint, "//") {
		return denyOwnUnread
	}
	if endpoint == "graphql" {
		return ownLoginGraphQL(fields, input)
	}
	method = strings.ToUpper(method)
	if method == "" {
		method = "GET"
		if body {
			method = "POST"
		}
	}
	if method == "GET" || method == "HEAD" {
		return ""
	}
	return ownLoginREST(method, endpoint, fields, input)
}

// queryFields are an endpoint's query parameters as key=value fields: GitHub reads them as it reads the body's.
func queryFields(query string) []string {
	var fields []string
	for _, kv := range strings.FieldsFunc(query, func(r rune) bool { return r == '&' || r == ';' }) {
		if u, err := url.QueryUnescape(kv); err == nil {
			kv = u
		}
		fields = append(fields, kv)
	}
	return fields
}

// reviewFields are the fields a pull request review takes; comments' own keys are nested under "comments[".
var reviewFields = []string{"body", "event", "commit_id"}

// reviewEvents are the events of a review that doesn't approve.
var reviewEvents = []string{"COMMENT", "REQUEST_CHANGES", "PENDING"}

// fieldValue is the value of the last key=value field named key.
func fieldValue(fields []string, key string) (string, bool) {
	v, ok := "", false
	for _, f := range fields {
		if k, val, has := strings.Cut(f, "="); has && k == key {
			v, ok = val, true
		}
	}
	return v, ok
}

// ownLoginWrites are the GitHub REST writes an own-login run may make, as "METHOD path" with the path past
// api.github.com/.
var ownLoginWrites = regexp.MustCompile(`^(` + strings.Join([]string{
	`POST repos/[^/]+/[^/]+/pulls`,
	`PATCH repos/[^/]+/[^/]+/pulls/\d+`,
	`POST repos/[^/]+/[^/]+/pulls/\d+/comments(/\d+/replies)?`,
	`(POST|DELETE) repos/[^/]+/[^/]+/pulls/\d+/requested_reviewers`,
	`POST repos/[^/]+/[^/]+/pulls/\d+/reviews`,
	`POST repos/[^/]+/[^/]+/issues`,
	`PATCH repos/[^/]+/[^/]+/issues/\d+`,
	`POST repos/[^/]+/[^/]+/issues/\d+/comments`,
	`(PATCH|DELETE) repos/[^/]+/[^/]+/(issues|pulls)/comments/\d+`,
	`(POST|PUT|DELETE) repos/[^/]+/[^/]+/issues/\d+/labels(/[^/]+)?`,
	`POST repos/[^/]+/[^/]+/(issues/\d+|issues/comments/\d+|pulls/comments/\d+)/reactions`,
	`DELETE repos/[^/]+/[^/]+/(issues/\d+|issues/comments/\d+|pulls/comments/\d+)/reactions/\d+`,
	`POST repos/[^/]+/[^/]+/git/refs`,
	`(PATCH|DELETE) repos/[^/]+/[^/]+/git/refs/heads/.+`,
}, "|") + `)$`)

// ownLoginREST decides a REST write: on the allow-list, a review that doesn't approve, a ref that is a branch
// other than main or master.
func ownLoginREST(method, endpoint string, fields []string, input bool) string {
	line := method + " " + endpoint
	if !ownLoginWrites.MatchString(line) {
		return denyOwnWrite + line + "."
	}
	switch {
	case strings.HasSuffix(endpoint, "/reviews"):
		// Every field must be one a review takes, with its key read, and every event one that doesn't approve.
		if input {
			return denyOwnUnread
		}
		unread := false
		for _, f := range fields {
			k, v, ok := strings.Cut(f, "=")
			switch {
			case !ok || !slices.Contains(reviewFields, k) && !strings.HasPrefix(k, "comments["):
				unread = true
			case !strings.EqualFold(k, "event"):
			case strings.EqualFold(v, "APPROVE"):
				return denyOwnApprove
			case !slices.ContainsFunc(reviewEvents, func(e string) bool { return strings.EqualFold(e, v) }):
				unread = true
			}
		}
		if unread {
			return denyOwnUnread
		}
	case strings.Contains(endpoint, "/git/refs"):
		ref, _ := fieldValue(fields, "ref")
		if _, rest, ok := strings.Cut(endpoint, "/git/refs/"); ok {
			ref = "refs/" + rest
		} else if input {
			return denyOwnUnread
		}
		if branch, ok := strings.CutPrefix(ref, "refs/heads/"); !ok || branch == "main" || branch == "master" {
			return denyOwnWrite + line + " (" + ref + ")."
		}
	}
	return ""
}

// ownLoginMutations are the GraphQL mutations an own-login run may call: the GraphQL forms of the REST
// allow-list.
var ownLoginMutations = []string{"addComment", "updateIssueComment", "deleteIssueComment", "createPullRequest",
	"updatePullRequest", "addPullRequestReviewComment", "addPullRequestReviewThreadReply", "createIssue",
	"updateIssue", "closeIssue", "reopenIssue", "addLabelsToLabelable", "removeLabelsFromLabelable",
	"requestReviews", "addReaction", "removeReaction", "markPullRequestReadyForReview", "convertPullRequestToDraft"}

// ownLoginGraphQL decides a gh api graphql call by its query field: every mutation it calls must be on the
// allow-list. A query from --input, stdin or a relative file is unread.
func ownLoginGraphQL(fields []string, input bool) string {
	q, ok := fieldValue(fields, "query")
	if input || !ok {
		return denyOwnUnread
	}
	if path, isFile := strings.CutPrefix(q, "@"); isFile {
		if !filepath.IsAbs(path) {
			return denyOwnUnread
		}
		b, err := os.ReadFile(path)
		if err != nil {
			return denyOwnUnread
		}
		q = string(b)
	}
	names, ok := mutationFields(q)
	if !ok || strings.TrimSpace(q) == "" {
		return denyOwnUnread
	}
	for _, n := range names {
		if !slices.Contains(ownLoginMutations, n) {
			return denyOwnWrite + "the GraphQL mutation " + n + "."
		}
	}
	return ""
}

// mutationFields are the top-level fields of every mutation operation in a GraphQL document, with aliases
// resolved; ok is false when the document can't be read (unbalanced, an unterminated string, a mutation with
// no field).
func mutationFields(q string) (names []string, ok bool) {
	depth, parens, mutations := 0, 0, 0
	op, mutation := "", false
	for i := 0; i < len(q); {
		c := q[i]
		switch {
		case c == '#':
			for i < len(q) && q[i] != '\n' {
				i++
			}
		case c == '"':
			if i = stringEnd(q, i); i < 0 {
				return nil, false
			}
		case c == '(':
			parens++
			i++
		case c == ')':
			if parens--; parens < 0 {
				return nil, false
			}
			i++
		case parens > 0:
			i++
		case c == '{':
			if depth == 0 {
				mutation = op == "mutation"
				if mutation {
					mutations++
				}
			}
			depth++
			i++
		case c == '}':
			if depth--; depth < 0 {
				return nil, false
			}
			if depth == 0 {
				op = ""
			}
			i++
		case nameStart(c):
			j := i
			for j < len(q) && (nameStart(q[j]) || '0' <= q[j] && q[j] <= '9') {
				j++
			}
			name := q[i:j]
			i = j
			switch {
			case depth == 0 && op == "":
				op = name
			case depth == 1 && mutation:
				k := i
				for k < len(q) && strings.IndexByte(" \t\r\n,", q[k]) >= 0 {
					k++
				}
				if k < len(q) && q[k] == ':' {
					i = k + 1 // an alias: the field's own name follows
				} else {
					names = append(names, name)
				}
			}
		default:
			i++
		}
	}
	if depth != 0 || parens != 0 || mutations > 0 && len(names) == 0 {
		return nil, false
	}
	return names, true
}

// nameStart is whether c may start a GraphQL name.
func nameStart(c byte) bool {
	return c == '_' || 'a' <= c && c <= 'z' || 'A' <= c && c <= 'Z'
}

// stringEnd is the index just past the GraphQL string (or block string) that opens at q[i]; -1 when it never
// closes.
func stringEnd(q string, i int) int {
	if strings.HasPrefix(q[i:], `"""`) {
		if j := strings.Index(q[i+3:], `"""`); j >= 0 {
			return i + 3 + j + 3
		}
		return -1
	}
	for j := i + 1; j < len(q); j++ {
		switch q[j] {
		case '\\':
			j++
		case '"':
			return j + 1
		case '\n':
			return -1
		}
	}
	return -1
}

// httpRequest is what an HTTP client command sends: its method, upper-cased, and the URLs it names. unread is
// set when part of the request comes from somewhere the guard can't read (a config file, a URL list, a method
// whose variable the parse dropped).
type httpRequest struct {
	method string
	urls   []string
	unread bool
}

// ownLoginHTTP denies a request that may write to GitHub: a method other than GET or HEAD to github.com or a
// subdomain, or to a URL whose host the guard can't read.
func ownLoginHTTP(r httpRequest) string {
	switch {
	case r.unread:
		return denyOwnUnread
	case r.method == "GET" || r.method == "HEAD":
		return ""
	case len(r.urls) == 0:
		return denyOwnUnread
	}
	for _, u := range r.urls {
		host := urlHost(u)
		if host == "" {
			return denyOwnUnread
		}
		if host == "github.com" || strings.HasSuffix(host, ".github.com") {
			return denyOwnWrite + r.method + " " + u + "."
		}
	}
	return ""
}

// urlHost is the host a URL as typed names, lower-cased: past its scheme and user, before its port and path.
func urlHost(u string) string {
	if _, rest, ok := strings.Cut(u, "://"); ok {
		u = rest
	}
	if i := strings.IndexAny(u, "/?#"); i >= 0 {
		u = u[:i]
	}
	if i := strings.LastIndex(u, "@"); i >= 0 {
		u = u[i+1:]
	}
	if i := strings.Index(u, ":"); i >= 0 {
		u = u[:i]
	}
	return strings.TrimSuffix(strings.ToLower(u), ".")
}

// curl's options that take a value: short ones (whose value may follow in the same word) and long ones.
const curlValuedShort = "AbcCdDeEFHKmoPQrtTuUwxXyYz"

var curlValuedLong = []string{"--header", "--output", "--user", "--user-agent", "--referer", "--cookie",
	"--cookie-jar", "--write-out", "--max-time", "--proxy", "--range", "--cert", "--key", "--cacert", "--capath",
	"--connect-timeout", "--retry", "--retry-delay", "--retry-max-time", "--resolve", "--connect-to", "--interface",
	"--limit-rate", "--max-filesize", "--oauth2-bearer", "--dump-header", "--continue-at", "--pass", "--proxy-user",
	"--trace", "--trace-ascii", "--unix-socket", "--abstract-unix-socket", "--output-dir", "--variable",
	"--aws-sigv4", "--stderr", "--ciphers", "--max-redirs", "--noproxy", "--proto", "--proto-redir",
	"--speed-limit", "--speed-time", "--time-cond", "--quote"}

// curlData are curl's long options that send a body, which makes the method POST unless -G.
var curlData = []string{"--data", "--data-ascii", "--data-binary", "--data-raw", "--data-urlencode", "--json",
	"--form", "--form-string", "--upload-file"}

// curlRequest reads curl's args: -X/--request, a body (POST unless -G), -I (HEAD), -K (unread), and its URLs.
func curlRequest(args []string) httpRequest {
	var r httpRequest
	data, get, head, methodSet := false, false, false, false
	for i := 0; i < len(args); i++ {
		a := args[i]
		value := func() string {
			if i+1 < len(args) {
				i++
				return args[i]
			}
			return ""
		}
		switch {
		case !strings.HasPrefix(a, "-") || a == "-":
			r.urls = append(r.urls, a)
		case a == "--request":
			r.method, methodSet = value(), true
		case a == "--url":
			r.urls = append(r.urls, value())
		case a == "--config":
			r.unread = true
			value()
		case a == "--get":
			get = true
		case a == "--head":
			head = true
		case slices.Contains(curlData, a):
			data = true
			value()
		case slices.Contains(curlValuedLong, a):
			value()
		case strings.HasPrefix(a, "--"):
		default:
			for j := 1; j < len(a); j++ {
				c := a[j]
				if strings.IndexByte(curlValuedShort, c) < 0 {
					get = get || c == 'G'
					head = head || c == 'I'
					continue
				}
				v := a[j+1:]
				if v == "" {
					v = value()
				}
				switch c {
				case 'X':
					r.method, methodSet = v, true
				case 'K':
					r.unread = true
				case 'd', 'F', 'T':
					data = true
				}
				break
			}
		}
	}
	switch {
	case methodSet && r.method == "":
		r.unread = true
	case methodSet:
		r.method = strings.ToUpper(r.method)
	case head:
		r.method = "HEAD"
	case data && !get:
		r.method = "POST"
	default:
		r.method = "GET"
	}
	return r
}

// wget's options: those that send a body (POST), those that take a value, and those that read the request
// from a file (unread).
var (
	wgetData        = []string{"--post-data", "--post-file", "--body-data", "--body-file"}
	wgetValuedShort = []string{"-O", "-o", "-a", "-U", "-P", "-t", "-T", "-w", "-Q", "-B", "-l", "-D", "-I", "-X", "-A", "-R"}
	wgetValuedLong  = []string{"--header", "--user-agent", "--output-document", "--output-file", "--append-output",
		"--user", "--password", "--http-user", "--http-password", "--referer", "--load-cookies", "--save-cookies",
		"--timeout", "--tries", "--directory-prefix", "--wait", "--quota"}
	wgetUnread = []string{"-i", "--input-file", "-e", "--execute", "--config"}
)

// wgetRequest reads wget's args: --method, a body (POST), a request read from a file (unread), and its URLs.
func wgetRequest(args []string) httpRequest {
	var r httpRequest
	data, methodSet := false, false
	for i := 0; i < len(args); i++ {
		a := args[i]
		name, v, hasValue := strings.Cut(a, "=")
		value := func() string {
			if hasValue {
				return v
			}
			if i+1 < len(args) {
				i++
				return args[i]
			}
			return ""
		}
		switch {
		case !strings.HasPrefix(a, "-"):
			r.urls = append(r.urls, a)
		case name == "--method":
			r.method, methodSet = value(), true
		case slices.Contains(wgetData, name):
			data = true
			value()
		case slices.Contains(wgetUnread, name) || strings.HasPrefix(a, "-i") || strings.HasPrefix(a, "-e"):
			r.unread = true
		case slices.Contains(wgetValuedShort, a) || slices.Contains(wgetValuedLong, name):
			value()
		}
	}
	switch {
	case methodSet && r.method == "":
		r.unread = true
	case methodSet:
		r.method = strings.ToUpper(r.method)
	case data:
		r.method = "POST"
	default:
		r.method = "GET"
	}
	return r
}

// httpieValued are httpie's (and xh's) options that take a value; --raw sends a body.
var httpieValued = []string{"-a", "--auth", "-A", "--auth-type", "-o", "--output", "--session",
	"--session-read-only", "--verify", "--cert", "--cert-key", "--cert-key-pass", "--timeout", "-p", "--print",
	"--pretty", "-s", "--style", "--proxy", "--max-redirects", "--max-headers", "--ssl", "--ciphers",
	"--default-scheme", "--format-options", "--response-charset", "--response-mime", "--boundary"}

// httpieRequest reads httpie's args: [METHOD] URL [items]. An item that sends data (field=, field:=,
// field@file) makes the default method POST; ":3000/x" is localhost.
func httpieRequest(args []string) httpRequest {
	var r httpRequest
	var pos []string
	data := false
	for i := 0; i < len(args); i++ {
		a := args[i]
		name, _, hasValue := strings.Cut(a, "=")
		switch {
		case !strings.HasPrefix(a, "-"):
			pos = append(pos, a)
		case name == "--raw":
			data = true
			if !hasValue {
				i++
			}
		case slices.Contains(httpieValued, name) && !hasValue:
			i++
		}
	}
	if len(pos) > 1 && strings.Trim(strings.ToUpper(pos[0]), "ABCDEFGHIJKLMNOPQRSTUVWXYZ") == "" {
		r.method, pos = strings.ToUpper(pos[0]), pos[1:]
	}
	if len(pos) > 0 {
		u := pos[0]
		if strings.HasPrefix(u, ":") {
			u = "localhost" + u
		}
		r.urls, pos = []string{u}, pos[1:]
	}
	for _, item := range pos {
		data = data || httpieData(item)
	}
	if r.method == "" {
		r.method = "GET"
		if data {
			r.method = "POST"
		}
	}
	return r
}

// httpieData is whether a request item sends data (field=, field:=, field@file) rather than a header (Name:v)
// or a query parameter (name==v).
func httpieData(item string) bool {
	i := strings.IndexAny(item, ":=@")
	switch {
	case i < 0:
		return false
	case item[i] == '@':
		return true
	case item[i] == '=':
		return !strings.HasPrefix(item[i:], "==")
	}
	return strings.HasPrefix(item[i:], ":=")
}

// The run's GitHub identity (decisions 22 and 24). Zoes sets it in the env claude starts with, so no command
// sets, unsets or clears the vars that choose it, in any mode, and none names the gh folder that holds its token.

// identityVars are the env vars that choose who gh and git act as on GitHub.
var identityVars = []string{"GH_CONFIG_DIR", "GH_TOKEN", "GITHUB_TOKEN", "GH_HOST", "GH_ENTERPRISE_TOKEN",
	"GITHUB_ENTERPRISE_TOKEN", "GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM", "GIT_CONFIG_NOSYSTEM", "GIT_CONFIG_COUNT",
	"GIT_CONFIG_PARAMETERS", "GIT_ASKPASS", "SSH_ASKPASS", "GIT_SSH", "GIT_SSH_COMMAND", "ZDOTDIR"}

// identityVar is whether name is one of identityVars, or one of git's numbered GIT_CONFIG_KEY_n/VALUE_n.
func identityVar(name string) bool {
	return slices.Contains(identityVars, name) ||
		strings.HasPrefix(name, "GIT_CONFIG_KEY_") || strings.HasPrefix(name, "GIT_CONFIG_VALUE_")
}

// assignName is the variable an assignment word (NAME=value, NAME+=value, NAME[i]=value) sets, read from how it
// was written; ok is false when the name holds an expansion the guard can't read.
func assignName(w word) (name string, ok bool) {
	raw, _, _ := strings.Cut(w.raw, "=")
	raw = strings.Trim(raw, `"'`)
	if strings.ContainsAny(raw, "$`\\\"'") {
		return "", false
	}
	raw = strings.TrimSuffix(raw, "+")
	raw, _, _ = strings.Cut(raw, "[")
	return raw, true
}

// setsIdentity is whether the assignment word w may set an identity var.
func setsIdentity(w word) bool {
	name, ok := assignName(w)
	return !ok || identityVar(name)
}

// identityNode denies a shell node that changes the run's GitHub identity or reaches its token by name: an
// assignment to an identity var (VAR=x cmd, export, declare, a nameref to one), ${VAR:=x} on one, an indirect
// ${!name} the guard can't follow, a token var's value, and any text naming GH_CONFIG_DIR, wherever it sits (a
// word, a for list, a redirect, a here-doc, a $( )).
func (g *guard) identityNode(n syntax.Node) string {
	switch n := n.(type) {
	case *syntax.CallExpr:
		for _, a := range n.Assigns {
			if why := g.assign(a, false); why != "" {
				return why
			}
		}
	case *syntax.DeclClause:
		for _, a := range n.Args {
			if why := g.assign(a, true); why != "" {
				return why
			}
		}
	case *syntax.ParamExp:
		switch {
		case n.Param == nil:
		case n.Exp != nil && (n.Exp.Op == syntax.AssignUnset || n.Exp.Op == syntax.AssignUnsetOrNull) && identityVar(n.Param.Value):
			return denyIdentity
		case slices.Contains(tokenEnv, n.Param.Value):
			return denyTokenRead
		case n.Excl && n.Index == nil && n.Names == 0:
			return unread("an indirect expansion (${!name}) may reach the GitHub token")
		}
	case *syntax.Lit:
		if strings.Contains(n.Value, "GH_CONFIG_DIR") {
			return denyTokenRead
		}
	case *syntax.SglQuoted:
		if strings.Contains(n.Value, "GH_CONFIG_DIR") {
			return denyTokenRead
		}
	}
	return ""
}

// assign denies an assignment to an identity var, or one to a name it points at (declare -n ref=GH_TOKEN). In a
// declaration (export, declare, local, ...) a word the guard can't read may be any assignment.
func (g *guard) assign(a *syntax.Assign, decl bool) string {
	if a.Name != nil && identityVar(a.Name.Value) {
		return denyIdentity
	}
	if a.Value == nil {
		return ""
	}
	v := g.word(a.Value)
	switch {
	case a.Name == nil && decl && (!v.ok || setsIdentity(v)):
		return denyIdentity
	case v.ok && v.s == "GH_CONFIG_DIR":
		return denyTokenRead
	case v.ok && identityVar(v.s):
		return denyIdentity
	}
	return ""
}

// varBuiltins are the shell builtins that set or unset the variables their args name.
var varBuiltins = []string{"unset", "export", "declare", "typeset", "local", "readonly", "read", "mapfile",
	"readarray", "getopts", "printf"}

// githubWords are the GitHub rules that need to know which words the guard can't read and how they were written.
func (g *guard) githubWords(w []word) string {
	if why := identityWords(w); why != "" {
		return why
	}
	if why := recursiveTokenRead(w); why != "" {
		return why
	}
	if ownLogin(g.sess) && w[0].ok && filepath.Base(w[0].s) == "gh" {
		return ownLoginGHWords(w[1:])
	}
	return ""
}

// identityWords denies a builtin that sets or unsets an identity var, or one of the vars its args name it can't
// read; a command whose name it can't read may be such a builtin. printf sets only -v's var.
func identityWords(w []word) string {
	name := filepath.Base(w[0].s)
	if w[0].ok && !slices.Contains(varBuiltins, name) {
		return ""
	}
	for i := 1; i < len(w); i++ {
		a := w[i]
		switch {
		case !w[0].ok:
			if a.ok && identityVar(a.s) {
				return denyIdentity
			}
		case name == "printf":
			if a.ok && a.s == "-v" && i+1 < len(w) {
				i++
				if setsIdentity(w[i]) {
					return denyIdentity
				}
			} else if a.ok && strings.HasPrefix(a.s, "-v") && identityVar(a.s[2:]) || !a.ok && strings.HasPrefix(a.raw, "-v") {
				return denyIdentity
			}
		case a.ok && strings.HasPrefix(a.s, "-"):
		case setsIdentity(a):
			return denyIdentity
		}
	}
	return ""
}

// envCommand reads env's flags and assignments: it denies -i, - and -u (an emptied env, or an identity var
// unset), an assignment to an identity var, and a word before the command it can't read, which may be any of
// them. It returns -S's text, which env splits into words ahead of the command, the folder -C or --chdir has the
// command run in, and the command.
func envCommand(flags, rest []word) (why string, split, chdir *word, cmd []word) {
	for i := 0; i < len(flags); i++ {
		f := flags[i]
		value := func(attached string) word {
			if attached != "" {
				return word{s: attached, raw: attached, ok: f.ok}
			}
			if i+1 < len(flags) {
				i++
				return flags[i]
			}
			return word{ok: true}
		}
		long, v, _ := strings.Cut(f.s, "=")
		switch {
		case !f.ok:
			return denyIdentity, nil, nil, nil
		case long == "--ignore-environment":
			return denyIdentity, nil, nil, nil
		case long == "--unset":
			if u := value(v); !u.ok || identityVar(u.s) {
				return denyIdentity, nil, nil, nil
			}
		case long == "--split-string":
			s := value(v)
			split = &s
		case long == "--chdir":
			d := value(v)
			chdir = &d
		case strings.HasPrefix(f.s, "--"):
		default:
			// A group of short flags: -i anywhere in it, -u, -S, -C and -P with their value attached or next.
		group:
			for j := 1; j < len(f.s); j++ {
				switch f.s[j] {
				case 'i':
					return denyIdentity, nil, nil, nil
				case 'u':
					if u := value(f.s[j+1:]); !u.ok || identityVar(u.s) {
						return denyIdentity, nil, nil, nil
					}
					break group
				case 'S':
					s := value(f.s[j+1:])
					split = &s
					break group
				case 'C':
					d := value(f.s[j+1:])
					chdir = &d
					break group
				case 'P':
					value(f.s[j+1:])
					break group
				}
			}
		}
	}
	if len(rest) > 0 && rest[0].ok && rest[0].s == "-" {
		return denyIdentity, nil, nil, nil
	}
	why, rest = assignWords(rest)
	return why, split, chdir, rest
}

// assignWords skips the NAME=value words env and sudo set before the command they run, denying one that sets an
// identity var and a word the guard can't read, which may be one.
func assignWords(w []word) (string, []word) {
	for len(w) > 0 && (!w[0].ok || strings.Contains(w[0].s, "=")) {
		if !strings.Contains(w[0].s, "=") || setsIdentity(w[0]) {
			return denyIdentity, nil
		}
		w = w[1:]
	}
	return "", w
}

// homeRef is an expansion of the home or config folder, where gh's own folder sits.
var homeRef = regexp.MustCompile(`\$\{?(HOME|XDG_CONFIG_HOME)\b`)

// recursiveTokenRead denies a recursive reader a folder the guard can't read that may hold a token folder: the
// home or config folder by its var, or anything that reads as a parent of a token home ("$X/.config").
func recursiveTokenRead(w []word) string {
	if w[0].ok && !slices.Contains(recursiveReaders, filepath.Base(w[0].s)) {
		return ""
	}
	for _, a := range w[1:] {
		if a.ok {
			continue
		}
		p := filepath.ToSlash(filepath.Clean("/" + a.s))
		if p == "/" {
			if homeRef.MatchString(a.raw) {
				return denyTokenRead
			}
			continue
		}
		for _, h := range tokenHomes {
			if within("/"+h, p) {
				return denyTokenRead
			}
		}
	}
	return ""
}

// splits is whether the word as written has an expansion outside quotes, which the shell may split into several
// words: flags among them.
func splits(raw string) bool {
	var quote byte
	for i := 0; i < len(raw); i++ {
		switch c := raw[i]; {
		case c == '\\' && quote != '\'':
			i++
		case quote != 0:
			if c == quote {
				quote = 0
			}
		case c == '\'' || c == '"':
			quote = c
		case c == '$' || c == '`':
			return true
		}
	}
	return false
}

// ghReviewValued are gh pr review's flags that take a value.
var ghReviewValued = []string{"-b", "--body", "-F", "--body-file", "-R", "--repo"}

// ownLoginGHWords denies an own-login gh call a word the guard can't read where it may change what the call does:
// gh's command or subcommand, and in gh pr review or gh api any word but a quoted flag value (an approving flag,
// a method, a field, an endpoint). An unquoted expansion may be several words, so it is never a value.
func ownLoginGHWords(args []word) string {
	positionals := func(valued []string) (pos []int) {
		for i := 0; i < len(args); i++ {
			switch a := args[i]; {
			case a.ok && (a.s == "-R" || a.s == "--repo" || slices.Contains(valued, a.s)):
				i++
			case a.ok && strings.HasPrefix(a.s, "-"):
			default:
				pos = append(pos, i)
			}
		}
		return pos
	}
	pos := positionals(nil)
	if len(pos) > 0 && args[pos[0]].ok && args[pos[0]].s == "api" {
		// A flag's value isn't gh api's endpoint, whatever it looks like.
		pos = positionals(apiValued)
	}
	at := func(n int) word {
		if n < len(pos) {
			return args[pos[n]]
		}
		return word{ok: true}
	}
	if !at(0).ok || !at(1).ok {
		return denyOwnUnread
	}
	valued, endpoint := ghReviewValued, -1
	switch {
	case at(0).s == "pr" && at(1).s == "review":
	case at(0).s == "api":
		valued = apiValued
		if len(pos) > 1 {
			endpoint = pos[1]
		}
	default:
		return ""
	}
	for i := 0; i < len(args); i++ {
		a := args[i]
		switch {
		case a.ok && slices.Contains(valued, a.s):
			if i+1 < len(args) && !args[i+1].ok && splits(args[i+1].raw) {
				return denyOwnUnread
			}
			i++
		case a.ok:
		case splits(a.raw):
			return denyOwnUnread
		case strings.HasPrefix(a.s, "-"):
			// A flag with its value attached is read as long as its name is: --field="body=$MSG".
			if name, ok := assignName(a); !ok || !strings.Contains(a.s, "=") || len(name) < 2 {
				return denyOwnUnread
			}
		case i != endpoint:
			// gh api's quoted endpoint is left to ownLoginAPI, which judges what of it it reads.
			return denyOwnUnread
		}
	}
	return ""
}
