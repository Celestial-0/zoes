package design

import (
	"fmt"
	"os"
	"strings"
	"testing"
)

const foldTable = "../../../desktop/crates/agents/src/design/fold.txt"

// generatedFoldTable lists every character fold changes, as "from to" in hex, for the desktop's folder-name check.
func generatedFoldTable() string {
	var b strings.Builder
	for r := rune(0); r <= 0x10FFFF; r++ {
		if r >= 0xD800 && r < 0xE000 {
			continue
		}
		if f := []rune(fold(string(r)))[0]; f != r {
			fmt.Fprintf(&b, "%X %X\n", r, f)
		}
	}
	return b.String()
}

func TestTheDesktopsFoldTableIsWhatFoldDoes(t *testing.T) {
	want := generatedFoldTable()
	if os.Getenv("UPDATE_FOLD_TABLE") != "" {
		if err := os.WriteFile(foldTable, []byte(want), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	got, err := os.ReadFile(foldTable)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != want {
		t.Fatalf("%s is stale; run UPDATE_FOLD_TABLE=1 go test ./internal/design -run TheDesktopsFoldTable", foldTable)
	}
}

// folderNameCases is mirrored by folder_names_are_checked_the_way_pocketd_checks_them in the desktop's agents crate.
var folderNameCases = []struct {
	name    string
	others  []string
	problem bool
}{
	{"Summer", []string{"Editorial", " Launch assets "}, false},
	{"<b>x</b>", nil, false},
	{"   ", nil, true},
	{"bad\x00name", nil, true},
	{"bad\u007fname", nil, true},
	{"bad\u0085name", nil, true},
	{"\u0085Trimmed\u0085", nil, false},
	{"unfiled", nil, true},
	{"UNFILED ", nil, true},
	{"unf\u0131led", nil, false},
	{"editorial", []string{"Editorial"}, true},
	{"launch ASSETS", []string{" Launch assets "}, true},
	{"STRASSE", []string{"straße"}, false},
	{"straße", []string{"STRASSE"}, false},
	{"STRAẞE", []string{"straße"}, true},
	{"İstanbul", []string{"istanbul"}, false},
	{"ıstanbul", []string{"ISTANBUL"}, false},
	{"istanbul", []string{"İstanbul"}, false},
	{"ΟΔΟΣ", []string{"οδος"}, true},
	{"οδοσ", []string{"οδος"}, true},
	{"\u212A", []string{"k"}, true},
	{"\u017F", []string{"S"}, true},
	{"µ", []string{"μ"}, true},
	{"ǅ", []string{"ǆ"}, true},
	{strings.Repeat("é", 60), nil, false},
	{strings.Repeat("é", 61), nil, true},
}

func TestFolderNamesFollowTheTableTheDesktopMirrors(t *testing.T) {
	for _, c := range folderNameCases {
		name, err := cleanName(c.name)
		problem := err != nil
		for _, o := range c.others {
			problem = problem || fold(name) == fold(strings.TrimSpace(o))
		}
		if problem != c.problem {
			t.Errorf("%q against %q: problem %v, want %v", c.name, c.others, problem, c.problem)
		}
	}
}
