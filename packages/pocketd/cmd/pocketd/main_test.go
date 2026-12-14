package main

import (
	"path/filepath"
	"runtime"
	"slices"
	"testing"
)

func TestTheAnywhereCommandIsKnownWhereverItIsInstalled(t *testing.T) {
	argv0s := []string{"anywhere", filepath.FromSlash("/usr/local/bin/anywhere")}
	if runtime.GOOS == "windows" {
		argv0s = append(argv0s, `C:\Program Files\Anywhere\anywhere.exe`, "Anywhere.EXE")
	}
	for _, argv0 := range argv0s {
		if got := command(argv0); got != "anywhere" {
			t.Errorf("%s runs as %q", argv0, got)
		}
	}
	if got := command(filepath.FromSlash("/usr/local/bin/pocketd")); got != "pocketd" {
		t.Errorf("pocketd runs as %q", got)
	}
}

func TestPocketdRunsTheZoesCommandUnderItsOwnName(t *testing.T) {
	pocketd := filepath.FromSlash("/opt/Zoes/pocketd")
	for _, tc := range []struct {
		args []string
		want []string
		ok   bool
	}{
		{[]string{pocketd, "zoes", "host", "add", "box"}, []string{"host", "add", "box"}, true},
		{[]string{filepath.FromSlash("/usr/local/bin/zoes"), "session", "list"}, []string{"session", "list"}, true},
		{[]string{pocketd, "serve"}, nil, false},
		{[]string{pocketd}, nil, false},
	} {
		if got, ok := zoesArgs(tc.args); ok != tc.ok || !slices.Equal(got, tc.want) {
			t.Errorf("%v: got %v %v", tc.args, got, ok)
		}
	}
}
