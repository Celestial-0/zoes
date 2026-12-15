//go:build unix

package github

import (
	"slices"
	"strings"
	"testing"

	"pocketd/internal/proto"
)

const (
	cliHead = "5f85ec828f6d2fe28d81ba71a61b8a2181edfb6a"
	cliEnds = cliHead + " bagtoad/artifact-skill-docs"
)

func TestAPRIsProvedFromWhatGitHubSaysOfItNow(t *testing.T) {
	f := newFake(t)
	f.put("view.json", fixture(t, "cli.json"))
	f.put("threads.json", fixture(t, "threads.json"))
	f.put("behind", "3\n")
	f.put("ends", cliEnds+"\n")
	f.put("files.json", `[{"filename":"a.test.ts","patch":"@@ -1 +1 @@\n+it.skip('a', () => {"}][{"filename":"new.go","previous_filename":"old.go"}]`)
	_, tree, reg := repo(t, false)
	p, problem := New(f.env(true), reg).Proof(ctx(t), tree)
	if problem != "" || p.PR == nil || p.PR.Number != 14580 || p.Behind != 3 || !slices.Equal(p.Files, []string{"a.test.ts", "new.go", "old.go"}) || !slices.Equal(p.Skipped, []string{"a"}) {
		t.Fatalf("%q %+v", problem, p)
	}
	if !f.called("api repos/{owner}/{repo}/compare/bagtoad%2Fartifact-skill-docs..." + cliHead) {
		t.Fatal(f.calls())
	}
}

func TestAPRThatCantBeReadWholeIsAProblemNotACleanProof(t *testing.T) {
	f := newFake(t)
	f.put("view.json", fixture(t, "cli.json"))
	f.put("threads.json", fixture(t, "threads.json"))
	_, tree, reg := repo(t, false)
	s := New(f.env(true), reg)
	for _, c := range []struct {
		name, behind, files, ends, fail string
		want                            Problem
	}{
		{"GitHub down", "0\n", "[]", cliEnds, "HTTP 502\n", Failed},
		{"signed out", "0\n", "[]", cliEnds, "please run: gh auth login\n", SignedOut},
		{"no count", "", "[]", cliEnds, "", Failed},
		{"half a file list", "0\n", `[{"filename":"a"`, cliEnds, "", Failed},
		{"a push while it was read", "0\n", "[]", "0000 bagtoad/artifact-skill-docs", "", Failed},
		{"another base while it was read", "0\n", "[]", cliHead + " release", "", Failed},
		{"more files than GitHub lists", "0\n", "[" + strings.Repeat("{},", maxFiles-1) + "{}]", cliEnds, "", Failed},
	} {
		f.put("behind", c.behind)
		f.put("files.json", c.files)
		f.put("ends", c.ends)
		f.drop("fail")
		if c.fail != "" {
			f.put("fail", c.fail)
		}
		if p, problem := s.Proof(ctx(t), tree); problem != c.want || p.PR == nil || p.PR.Number != 14580 {
			t.Errorf("%s: %q %+v", c.name, problem, p)
		}
	}
}

func TestABranchWithNoPRHasNothingToProve(t *testing.T) {
	f := newFake(t)
	f.put("view.err", "no pull requests found for branch \"fix\"\n")
	_, tree, reg := repo(t, false)
	if p, problem := New(f.env(true), reg).Proof(ctx(t), tree); problem != NoPR || p.PR != nil {
		t.Fatalf("%q %+v", problem, p)
	}
}

func TestOnlyAPullRequestsLinkNamesOne(t *testing.T) {
	if got := Ref("https://github.com/cli/cli/pull/9", 9); got != (proto.PRRef{Repo: "cli/cli", Number: 9}) {
		t.Fatal(got)
	}
	if got := Ref("u", 9); got != (proto.PRRef{}) {
		t.Fatal(got)
	}
}

func TestATestAPRSkipsIsFoundInEachLanguage(t *testing.T) {
	for _, c := range []struct {
		name, file, patch string
		want              []string
	}{
		{"it.skip", "a.test.ts", "@@ -1 +1 @@\n-it('retries twice', () => {\n+it.skip('retries twice', () => {", []string{"retries twice"}},
		{"describe.skip", "a.test.tsx", "@@ -1 +1 @@\n+describe.skip(\"uploads\", () => {", []string{"uploads"}},
		{"a modifier before .skip", "a.spec.js", "@@ -1 +1 @@\n+test.concurrent.skip(`runs`, () => {", []string{"runs"}},
		{"xit", "a.test.js", "@@ -1 +1 @@\n+  xit('logs in', () => {", []string{"logs in"}},
		{"xdescribe", "a.test.js", "@@ -1 +1 @@\n+xdescribe('billing', () => {", []string{"billing"}},
		{"a name on the next line", "a.test.js", "@@ -1 +1 @@\n+it.skip(\n+  'long', () => {", []string{"it.skip("}},
		{"Rust", "src/a.rs", "@@ -1,2 +1,3 @@\n #[test]\n+#[ignore]\n fn folds_rows() {", []string{"folds_rows"}},
		{"Rust with a reason", "src/a.rs", "@@ -1,2 +1,3 @@\n+#[ignore = \"slow\"]\n async fn folds_rows() {", []string{"folds_rows"}},
		{"Go", "a_test.go", "@@ -1,2 +1,3 @@\n func TestMerges(t *testing.T) {\n+\tt.Skip(\"flaky\")", []string{"TestMerges"}},
		{"Go, named by the hunk's header", "a_test.go", "@@ -9,2 +9,3 @@ func TestMerges(t *testing.T) {\n \tx := 1\n+\tt.Skip()", []string{"TestMerges"}},
		{"Go, its test out of sight", "a_test.go", "@@ -9,2 +9,3 @@\n \tx := 1\n+\tt.Skip()", []string{"t.Skip()"}},
		{"pytest", "test_a.py", "@@ -1 +1,2 @@\n+@pytest.mark.skip(reason=\"later\")\n def test_login():", []string{"test_login"}},
		{"a bare Python @skip", "test_a.py", "@@ -1 +1,2 @@\n+@skip\n def test_login():", []string{"test_login"}},

		{"a Rust iterator", "src/a.rs", "@@ -1 +1 @@\n+let rest = rows.iter().skip(2);", nil},
		{"a JavaScript iterator", "a.ts", "@@ -1 +1 @@\n+const rest = rows.skip(2)", nil},
		{"a skip taken away", "a.test.ts", "@@ -1 +1 @@\n-it.skip('a', () => {\n+it('a', () => {", nil},
		{"a skip already there", "a.test.ts", "@@ -1 +1 @@\n it.skip('a', () => {", nil},
		{"a skip only moved", "a.test.ts", "@@ -1 +1 @@\n-it.skip('a', () => {\n@@ -9 +9 @@\n+  it.skip('a', () => {", nil},
		{"a skip moved to another test", "a_test.go", "@@ -1,6 +1,6 @@\n func TestA(t *testing.T) {\n-\tt.Skip(\"flaky\")\n }\n func TestB(t *testing.T) {\n+\tt.Skip(\"flaky\")\n }", []string{"TestB"}},
		{"a skipped test moved whole", "a_test.go", "@@ -1,3 +1 @@\n-func TestA(t *testing.T) {\n-\tt.Skip()\n-}\n@@ -9 +7,4 @@\n+func TestA(t *testing.T) {\n+\tt.Skip()\n+}", nil},
		{"two on one line", "a.test.ts", "@@ -1 +1 @@\n+it.skip('a', f); it.skip('b', f);", []string{"a", "b"}},
		{"a skip whose condition changed", "test_a.py", "@@ -1,2 +1,2 @@\n-@pytest.mark.skipif(False)\n+@pytest.mark.skipif(True)\n def test_login():", []string{"test_login"}},
		{"another language's skip", "a_test.go", "@@ -1 +1 @@\n+\tpatch := \"it.skip('a')\"", nil},
		{"prose", "README.md", "@@ -1 +1 @@\n+Use it.skip('a') to skip.", nil},
	} {
		if got := skippedTests([]changedFile{{Name: c.file, Patch: c.patch}}); !slices.Equal(got, c.want) {
			t.Errorf("%s: %q, want %q", c.name, got, c.want)
		}
	}
}
