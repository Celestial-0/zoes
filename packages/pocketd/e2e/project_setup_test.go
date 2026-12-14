//go:build unix

package e2e

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"testing"

	"pocketd/internal/proto"
)

func TestAProjectRemovedFromAMachineIsSetUpAgainInTheFolderItLeft(t *testing.T) {
	h := Start(t)
	dir := filepath.Join(h.Home, "code", "app")
	for _, args := range [][]string{
		{"init", "-q", "-b", "main", dir},
		{"-C", dir, "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "one"},
		{"-C", dir, "remote", "add", "origin", "https://github.com/me/app.git"},
	} {
		if out, err := exec.Command("git", args...).CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, out)
		}
	}
	notes := filepath.Join(dir, "notes.txt")
	if err := os.WriteFile(notes, []byte("mine\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	listed := func(n int) func(proto.RegistryList) bool {
		return func(l proto.RegistryList) bool { return len(l.Projects) == n }
	}
	owner := h.Owner("registry.v2", proto.CapProjectSetup)
	owner.Send(map[string]any{"type": "project.add", "id": "add", "path": dir})
	registryList(owner, "the project", listed(1))
	owner.Send(map[string]any{"type": "project.remove", "id": "remove", "path": dir})
	registryList(owner, "the project gone", listed(0))

	owner.Send(map[string]any{"type": "project.setup", "id": "setup", "requestId": "setup", "origin": "git@github.com:me/app.git", "path": "~/code/app", "branch": "main"})
	end := owner.WaitFor("the setup's end", func(m Message) bool {
		return m.Type == "project.setup.done" || m.Type == "project.setup.failed"
	})
	var done proto.SetupResult
	if err := json.Unmarshal([]byte(end.Raw), &done); err != nil || end.Type != "project.setup.done" || done.Path != dir || done.ProjectID == "" {
		t.Fatalf("%s", end.Raw)
	}
	if b, err := os.ReadFile(notes); err != nil || string(b) != "mine\n" {
		t.Fatalf("notes.txt = %q, %v", b, err)
	}
}
