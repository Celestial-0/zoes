package projectsetup

import (
	"testing"

	"pocketd/internal/proto"
)

func TestOnlyAGitHubSshRemoteHasAnHttpsForm(t *testing.T) {
	for in, want := range map[string]string{
		"git@github.com:mingo023/zoes.git":          "https://github.com/mingo023/zoes.git",
		"git@github.com:mingo023/zoes":              "https://github.com/mingo023/zoes.git",
		"ssh://git@github.com/mingo023/zoes.git":    "https://github.com/mingo023/zoes.git",
		"  git@github.com:mingo023/zoes.git/ ":      "https://github.com/mingo023/zoes.git",
		"https://github.com/mingo023/zoes.git":      "",
		"git@gitlab.com:mingo023/zoes.git":          "",
		"git@github.com-work:mingo023/zoes.git":     "",
		"git@github.com:":                           "",
		"/srv/git/zoes.git":                         "",
		"file:///srv/git/zoes.git":                  "",
		"ssh://git@github.com.evil.example/o/r.git": "",
	} {
		got, ok := githubHTTPS(in)
		if got != want || ok != (want != "") {
			t.Errorf("githubHTTPS(%q) = %q, %v; want %q", in, got, ok, want)
		}
	}
}

func TestGitsComplaintsAreClassifiedAsNoAccessOrOther(t *testing.T) {
	for _, c := range []struct {
		name, stderr, kind, reason string
	}{
		{"ssh key refused", "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n", proto.SetupNoAccess, "git@github.com: Permission denied (publickey)."},
		{"private over ssh", "ERROR: Repository not found.\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n", proto.SetupNoAccess, "Repository not found."},
		{"private over https", "remote: Repository not found.\nfatal: repository 'https://github.com/o/r.git/' not found\n", proto.SetupNoAccess, "Repository not found."},
		{"no login over https", "fatal: could not read Username for 'https://github.com': terminal prompts disabled\n", proto.SetupNoAccess, "could not read Username for 'https://github.com': terminal prompts disabled"},
		{"bad token", "remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/o/r.git/'\n", proto.SetupNoAccess, "Invalid username or password."},
		{"forbidden", "fatal: unable to access 'https://example.com/r.git/': The requested URL returned error: 403\n", proto.SetupNoAccess, "unable to access 'https://example.com/r.git/': The requested URL returned error: 403"},
		{"host key unknown", "Host key verification failed.\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights\nand the repository exists.\n", proto.SetupOther, "Host key verification failed."},
		{"no network", "ssh: Could not resolve hostname github.com: Name or service not known\nfatal: Could not read from remote repository.\n", proto.SetupOther, "ssh: Could not resolve hostname github.com: Name or service not known"},
		{"no such path", "fatal: '/srv/none.git' does not appear to be a git repository\nfatal: Could not read from remote repository.\n", proto.SetupOther, "'/srv/none.git' does not appear to be a git repository"},
		{"disk", "fatal: could not create work tree dir '/root/x': Permission denied\n", proto.SetupOther, "could not create work tree dir '/root/x': Permission denied"},
		{"a login in the address", "fatal: unable to access 'https://ghp_secret@example.com/r.git/': Could not resolve host: example.com\n", proto.SetupOther, "unable to access 'https://example.com/r.git/': Could not resolve host: example.com"},
		{"silent", "", proto.SetupOther, "git failed"},
	} {
		got := classify(c.stderr)
		if got.kind != c.kind || got.reason != c.reason {
			t.Errorf("%s: got %s %q, want %s %q", c.name, got.kind, got.reason, c.kind, c.reason)
		}
	}
}

func TestARepositoryNameIsWhatFollowsTheLastSlashOrColon(t *testing.T) {
	for in, want := range map[string]string{
		"git@github.com:mingo023/zoes.git": "zoes",
		"https://github.com/o/r/":          "r",
		"/srv/git/zoes.git":                "zoes",
		"file:///srv/git/zoes":             "zoes",
		"zoes.git":                         "zoes",
		"git@host:..":                      "",
	} {
		if got := repoName(in); got != want {
			t.Errorf("repoName(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestABundleIsCheckedOutOnTheWantedBranchElseItsHeadElseItsFirst(t *testing.T) {
	heads := "1111 refs/heads/main\n2222 refs/heads/feat\n2222 HEAD\n"
	for _, c := range []struct{ want, branch string }{{"", "feat"}, {"main", "main"}} {
		if got, f := bundleBranch(heads, c.want); f != nil || got != c.branch {
			t.Errorf("want %q: %q, %v", c.want, got, f)
		}
	}
	if got, _ := bundleBranch("1111 refs/heads/main\n2222 refs/heads/feat\n", ""); got != "main" {
		t.Errorf("no HEAD: %q", got)
	}
	if _, f := bundleBranch("1111 refs/tags/v1\n", ""); f == nil {
		t.Error("no branch at all")
	}
}

func TestOnlyNetworkGitOriginsAreAccepted(t *testing.T) {
	for _, origin := range []string{"ext::echo", "file:/tmp/repo.git", "file:///tmp/repo.git", "/tmp/repo.git", "repo.git", "ftp://example.com/r.git", "https://example.com", "ssh://user:secret@example.com/r.git"} {
		if err := checkOrigin(origin); err == nil {
			t.Errorf("accepted %q", origin)
		}
	}
	for _, origin := range []string{"https://example.com/o/r.git", "http://example.com/r.git", "ssh://git@example.com/r.git", "git://example.com/r.git", "git@example.com:o/r.git"} {
		if err := checkOrigin(origin); err != nil {
			t.Errorf("refused %q: %v", origin, err)
		}
	}
}

func TestSetupPathsCannotTraverseParentFolders(t *testing.T) {
	m := &Manager{Home: t.TempDir()}
	for _, path := range []string{"~/../escape", "/tmp/one/../escape"} {
		if got, err := m.folder(Request{Origin: "https://example.com/r.git", Path: path}); err == nil {
			t.Errorf("accepted %q as %q", path, got)
		}
	}
}
