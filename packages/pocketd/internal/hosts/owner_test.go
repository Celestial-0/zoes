package hosts

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"

	"pocketd/internal/config"
)

func TestTheOwnerTokenFileIsOnlyTheUsers(t *testing.T) {
	path := filepath.Join(t.TempDir(), "hosts", "pc.token")
	os.MkdirAll(filepath.Dir(path), 0o755)
	os.WriteFile(path, []byte("old"), 0o644)
	owner := Owner{Token: "t1", Port: 4519}
	if err := saveOwner(path, owner); err != nil {
		t.Fatal(err)
	}
	if st, _ := os.Stat(path); runtime.GOOS != "windows" && st.Mode().Perm() != 0o600 {
		t.Fatalf("mode %v", st.Mode())
	}
	if got, ok := loadOwner(path); !ok || got != owner {
		t.Fatalf("%+v %v", got, ok)
	}
}

func TestAnOwnerFileWithoutATokenAndPortIsNotAnOwner(t *testing.T) {
	path := filepath.Join(t.TempDir(), "pc.token")
	for _, content := range []string{"", "{", `{}`, `{"token":"t"}`, `{"port":4519}`} {
		os.WriteFile(path, []byte(content), 0o600)
		if got, ok := loadOwner(path); ok {
			t.Errorf("%q loaded as %+v", content, got)
		}
	}
	if _, ok := loadOwner(filepath.Join(t.TempDir(), "none")); ok {
		t.Error("a missing file loaded")
	}
}

func TestPairReadsTheTokenAndPortPastAnyLoginNoise(t *testing.T) {
	out := "Welcome to the box\r\n{\"token\":\"abc\",\"id\":\"45bd\",\"port\":4519}\r\n"
	if got, ok := parsePair(out); !ok || got != (Owner{Token: "abc", Port: 4519}) {
		t.Fatalf("%+v %v", got, ok)
	}
	for _, noise := range []string{"ownerListen is off; set it in config.json\n", `{"error":"no owner"}` + "\n", ""} {
		if got, ok := parsePair(noise); ok {
			t.Errorf("%q paired as %+v", noise, got)
		}
	}
}

func TestThePairCommandNamesThisMacInAsciiForCmd(t *testing.T) {
	got := decoded(t, pairCommand(".coding-pocket", "Mingo\u2019s \u00e9 \"Mac\""))
	want := `& (Join-Path $HOME '.coding-pocket\bin\pocketd.cmd') pair --json --name 'Mingo''s ? ?Mac?'; exit $LASTEXITCODE`
	if got != want {
		t.Fatalf("%s", got)
	}
}

// pairingPocketd is a pocketd in home/.zoes/bin that pairs only once ownerListen is set, and logs each call.
func pairingPocketd(t *testing.T, ownerListen, upgradeFails bool) (home string, log func() string) {
	t.Helper()
	home = t.TempDir()
	bin := filepath.Join(home, ".zoes", "bin")
	if err := os.MkdirAll(bin, 0o755); err != nil {
		t.Fatal(err)
	}
	state := filepath.Join(home, "listen")
	if ownerListen {
		if err := os.WriteFile(state, nil, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	upgrade := "true"
	if upgradeFails {
		upgrade = "exit 1"
	}
	script := `#!/bin/sh
echo "$POCKET_HOME $*" >> "` + filepath.Join(home, "calls") + `"
case "$1" in
pair) [ -e "` + state + `" ] || { echo "ownerListen is off" >&2; exit 1; }; echo '{"token":"t","id":"i","port":4519}' ;;
config) if [ "$4" = off ]; then rm -f "` + state + `"; else touch "` + state + `"; fi ;;
upgrade) ` + upgrade + ` ;;
esac
`
	if err := os.WriteFile(filepath.Join(bin, "pocketd"), []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	return home, func() string {
		raw, _ := os.ReadFile(filepath.Join(home, "calls"))
		return strings.ReplaceAll(string(raw), home, "~")
	}
}

func runPair(t *testing.T, home string) string {
	t.Helper()
	out, err := pairOn(home)
	if err != nil {
		t.Fatal(err)
	}
	return out
}

func pairOn(home string) (string, error) {
	cmd := exec.Command("sh", "-c", unixPairCommand(".zoes", "Mingo’s 'Mac'"))
	cmd.Env = []string{"HOME=" + home, "PATH=/usr/bin:/bin"}
	out, err := cmd.Output()
	return string(out), err
}

func TestTheUnixPairCommandTurnsTheOwnerPortBackOffWhenPocketdCantRestart(t *testing.T) {
	home, _ := pairingPocketd(t, false, true)
	if _, err := pairOn(home); err == nil {
		t.Fatal("paired though pocketd never restarted onto the port")
	}
	if _, err := os.Stat(filepath.Join(home, "listen")); !os.IsNotExist(err) {
		t.Fatalf("ownerListen left on: %v", err)
	}
}

func TestTheUnixPairCommandTurnsTheOwnerPortOnAndRestartsPocketdWhenItIsOff(t *testing.T) {
	home, calls := pairingPocketd(t, false, false)
	if got, ok := parsePair(runPair(t, home)); !ok || got != (Owner{Token: "t", Port: 4519}) {
		t.Fatalf("%+v %v", got, ok)
	}
	want := "~/.zoes pair --json --name Mingo’s 'Mac'\n" +
		"~/.zoes config set ownerListen 127.0.0.1:" + strconv.Itoa(config.DefaultOwnerPort()) + "\n" +
		"~/.zoes upgrade\n" +
		"~/.zoes pair --json --name Mingo’s 'Mac'\n"
	if got := calls(); got != want {
		t.Fatalf("%s", got)
	}
}

func TestTheUnixPairCommandLeavesAPocketdWithItsOwnerPortOnAlone(t *testing.T) {
	home, calls := pairingPocketd(t, true, false)
	if _, ok := parsePair(runPair(t, home)); !ok {
		t.Fatal("not paired")
	}
	if got := calls(); got != "~/.zoes pair --json --name Mingo’s 'Mac'\n" {
		t.Fatalf("%s", got)
	}
}
