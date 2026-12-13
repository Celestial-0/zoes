package move

import (
	"strings"
	"testing"
)

func TestAHostWithACloneOfTheSameOriginIsReady(t *testing.T) {
	src, from, dst, project := repos(t)
	origin := git(t, from, "remote", "get-url", "origin")
	p := Check(dst, []string{project}, Wanted{Origin: origin, Repo: "app", Branch: "feat"}, func(oid string) bool { return Holds(src, from, oid) })
	if !p.Ready() || p.Project != project {
		t.Fatalf("%+v", p)
	}
	p = Check(dst, nil, Wanted{Origin: origin, Repo: "app", Branch: "feat"}, func(oid string) bool { return Holds(src, from, oid) })
	if !p.Ready() {
		t.Fatal(p)
	}
}
func TestADivergedOrCheckedOutBranchIsTaken(t *testing.T) {
	src, from, dst, project := repos(t)
	origin := git(t, from, "remote", "get-url", "origin")
	git(t, project, "branch", "feat", "main")
	check := func() Probe {
		return Check(dst, []string{project}, Wanted{Origin: origin, Repo: "app", Branch: "feat"}, func(oid string) bool { return Holds(src, from, oid) })
	}
	if !check().Ready() {
		t.Fatal(check())
	}
	git(t, project, "checkout", "-q", "feat")
	if check().Ready() {
		t.Fatal("checked out branch accepted")
	}
	write(t, project+"/b.txt", "b")
	git(t, project, "add", ".")
	git(t, project, "commit", "-qm", "theirs")
	git(t, project, "checkout", "-q", "main")
	if check().Ready() {
		t.Fatal("diverged branch accepted")
	}
}
func TestAHostWithoutTheProjectNamesWhereToCloneIt(t *testing.T) {
	_, _, dst, project := repos(t)
	p := Check(dst, []string{project}, Wanted{Origin: "git@github.com:me/other.git", Repo: "other", Branch: "feat"}, func(string) bool { return true })
	if len(p.Problems) != 1 || p.Problems[0].Into != dst.Home+"/code/other" || !p.ReadyFor(true) {
		t.Fatal(p)
	}
}
func TestGitHubOriginsMatchAcrossSSHAndHTTPS(t *testing.T) {
	if !sameOrigin("git@github.com:me/app.git", "https://github.com/ME/app/") || sameOrigin("git@gitlab.com:me/app", "https://gitlab.com/me/app") {
		t.Fatal("origin matching")
	}
}
func TestASummaryNamesTheBranchLastRequestAndProgress(t *testing.T) {
	want := "We're continuing “Fix stale reveal” on branch fix/reveal, with 3 changed files.\n\nLast request:\nFix it\n\nWhere it got to:\nMoved the reveal.\n\nPick up from here."
	if got := Draft(Known{"Fix stale reveal", "fix/reveal", 3, "Fix it", "Moved the reveal."}); got != want {
		t.Fatal(got)
	}
	if Draft(Known{Title: "t", Branch: "b"}) != "" {
		t.Fatal("invented context")
	}
}

func TestOriginTextCannotRunAnExternalTransportOrCarryCredentials(t *testing.T) {
	for _, origin := range []string{"ext::sh -c touch /tmp/sent", "https://token:secret@github.com/me/app", "ssh://git:secret@github.com/me/app", "https://github.com/me/app?token=secret", "--upload-pack=oops", "git@host:repo\ncommand"} {
		if validOrigin(origin) == nil {
			t.Fatal(origin)
		}
	}
	for _, origin := range []string{"git@github.com:me/app.git", "ssh://git@github.com/me/app", "https://github.com/me/app.git", "/tmp/origin.git", ""} {
		if err := validOrigin(origin); err != nil {
			t.Fatal(origin, err)
		}
	}
}

func TestASummaryCutsALongReplyOnACharacterBoundary(t *testing.T) {
	text := Draft(Known{Title: "t", Branch: "b", Files: 1, Asked: "go", Replied: strings.Repeat("界", 5000)})
	if !strings.Contains(text, "with 1 changed file.") || strings.Count(text, "界") != 1200 || !strings.Contains(text, "界…") {
		t.Fatal("reply was not bounded")
	}
}
