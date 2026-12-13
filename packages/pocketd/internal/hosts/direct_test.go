package hosts

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

func TestDirectLinksPinOnlyKeysFromTheExistingConnectionsTrustSources(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	key := filepath.Join(home, "host-key")
	if out, err := exec.Command("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key).CombinedOutput(); err != nil {
		t.Fatalf("temporary host key: %v: %s", err, out)
	}
	public, err := os.ReadFile(key + ".pub")
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		name, source, entry, alias string
		hashed, allowed            bool
	}{
		{name: "app", source: "app", entry: "[build.example]:2222", allowed: true},
		{name: "user", source: "user", entry: "[build.example]:2222", allowed: true},
		{name: "hashed user", source: "user", entry: "[build.example]:2222", hashed: true, allowed: true},
		{name: "global", source: "global", entry: "[build.example]:2222", allowed: true},
		{name: "host key alias", source: "user", entry: "trusted-alias", alias: "trusted-alias", allowed: true},
		{name: "unrelated app entry", source: "app", entry: "another.example"},
		{name: "unknown", source: "user", entry: "another.example"},
		{name: "revoked", source: "user", entry: "@revoked [build.example]:2222"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			m, err := openManager(t, Paths{Home: t.TempDir()}, os.Environ, "1.2.0", "Mac")
			if err != nil {
				t.Fatal(err)
			}
			host, err := m.Add(alias("build"), "")
			if err != nil {
				t.Fatal(err)
			}
			files := map[string]string{"app": m.paths.KnownHosts(host.ID), "user": filepath.Join(home, ".ssh", "known_hosts"), "global": filepath.Join(home, "global_known_hosts")}
			for _, file := range files {
				if err := os.MkdirAll(filepath.Dir(file), 0700); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(file, nil, 0600); err != nil {
					t.Fatal(err)
				}
			}
			file := files[tc.source]
			if err := os.WriteFile(file, append([]byte(tc.entry+" "), public...), 0600); err != nil {
				t.Fatal(err)
			}
			if tc.hashed {
				if out, err := exec.Command("ssh-keygen", "-H", "-f", file).CombinedOutput(); err != nil {
					t.Fatalf("hash temporary known_hosts: %v: %s", err, out)
				}
			}
			before, err := os.ReadFile(file)
			if err != nil {
				t.Fatal(err)
			}
			bin := t.TempDir()
			config := fmt.Sprintf("hostname build.example\nport 2222\nuser builder\nhostkeyalias %s\nuserknownhostsfile %s %s\nglobalknownhostsfile %s\n", tc.alias, files["app"], files["user"], files["global"])
			script := "#!/bin/sh\ncat <<'CONFIG'\n" + config + "CONFIG\n"
			if err := os.WriteFile(filepath.Join(bin, "ssh"), []byte(script), 0700); err != nil {
				t.Fatal(err)
			}
			t.Setenv("PATH", bin+":"+os.Getenv("PATH"))
			d, err := m.DirectDestination(t.Context(), host.ID)
			if tc.allowed {
				if err != nil || d.HostKey != strings.Join(strings.Fields(string(public))[:2], " ") {
					t.Fatalf("trusted destination=%+v err=%v", d, err)
				}
				if d.Address != "build.example" || d.Port != 2222 || d.User != "builder" {
					t.Fatalf("destination=%+v", d)
				}
			} else if err == nil {
				t.Fatalf("untrusted key accepted: %+v", d)
			}
			after, err := os.ReadFile(file)
			if err != nil || string(after) != string(before) {
				t.Fatalf("trust file changed: %v", err)
			}
		})
	}
}
