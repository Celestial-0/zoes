package proc

import (
	"os"
	"slices"
	"strconv"
	"testing"
	"time"
)

// churn is a shell that keeps starting processes, some with children, some that end at once, some left to init.
const churn = `while :; do sleep 0.0$((RANDOM % 9)) & (sleep 0.05 & sleep 0.02) & sh -c "sleep 0.1 &"; sleep 0.01; done`

func TestAGroupAgreesWithAWalkOfItsTreeWhileProcessesComeAndGo(t *testing.T) {
	if _, err := lastPid(); err != nil {
		t.Skip("this kernel doesn't tell its last pid")
	}
	roots := make([]int, 4)
	groups := make([]Group, len(roots))
	for i := range roots {
		roots[i] = start(t, "bash", "-c", churn).Process.Pid
	}
	at, compared, grew, blinked := time.Now(), 0, 0, 0
	for end := at.Add(6 * time.Second); time.Now().Before(end); time.Sleep(5 * time.Millisecond) {
		for i, root := range roots {
			// A walk on each side: what both list was there all along, so the look between them must too. now stays put, so
			// no rescan covers for a process the look missed. What only the look lists isn't wrong: it came and went between
			// the walks, or the kernel's list of children skipped it, as it does when another child ends.
			before, err1 := groupUnder(root, root)
			got, err := groups[i].under(root, root, at)
			after, err2 := groupUnder(root, root)
			if err != nil || err1 != nil || err2 != nil {
				t.Fatal(err, err1, err2)
			}
			if len(got) > 1 {
				grew++
			}
			compared++
			for _, pid := range before {
				if !slices.Contains(after, pid) || slices.Contains(got, pid) {
					continue
				}
				// One read of a live process may fail, for a walk as for a look; the next look has it again.
				again, _ := groups[i].under(root, root, at)
				if still, _ := groupUnder(root, root); slices.Contains(still, pid) && !slices.Contains(again, pid) {
					t.Fatalf("after %d looks: %v then %v miss %d, a walk of the tree %v", compared, got, again, pid, still)
				}
				blinked++
			}
			for _, pid := range got {
				if s, err := readStat(pid); err == nil && s.state != 'Z' && s.pgrp > 0 && s.pgrp != root {
					t.Fatalf("after %d looks: %v holds %d of group %d", compared, got, pid, s.pgrp)
				}
			}
		}
	}
	if compared < 50 || grew < 50 {
		t.Fatalf("only %d looks compared, %d of a tree with children", compared, grew)
	}
	t.Logf("%d looks agreed, %d at the second read", compared, blinked)
}

func TestAThreadIsNoProcess(t *testing.T) {
	tasks, err := os.ReadDir("/proc/self/task")
	if err != nil || len(tasks) < 2 {
		t.Skip("this test runs on one thread")
	}
	for _, task := range tasks {
		tid, _ := strconv.Atoi(task.Name())
		s, err := readStat(tid)
		if err == nil && s.thread != (tid != os.Getpid()) {
			t.Errorf("task %d of %d: thread = %v", tid, os.Getpid(), s.thread)
		}
	}
}

func TestGroupsReadTheirTreesAgainPastMoreBirthsThanKept(t *testing.T) {
	if _, err := lastPid(); err != nil {
		t.Skip("this kernel doesn't tell its last pid")
	}
	var b births
	if _, _, known := b.look(0); known {
		t.Fatal("a first look knew what came before it")
	}
	_, at, _ := b.look(0)
	if _, _, known := b.look(at); !known {
		t.Fatal("a look right after another didn't know what started")
	}
	b.last -= birthsMax + 1
	if _, _, known := b.look(at); known {
		t.Fatal("a look past birthsMax pids passed for one that read them")
	}
}

func TestAKernelThatDoesNotTellItsLastPidHasItsTreesWalked(t *testing.T) {
	was := lastPidFile
	lastPidFile = "/proc/none"
	t.Cleanup(func() { lastPidFile = was })
	pgid := start(t, "sh", "-c", "sleep 10 & sleep 10 & wait").Process.Pid
	eventually(t, "three members", func() bool {
		pids, _ := Members(pgid)
		return len(pids) == 3
	})
	var g Group
	at := time.Now()
	if _, err := g.Members(pgid, pgid, at); err != nil {
		t.Fatal(err)
	}
	read := table.read
	for range 5 {
		if pids, err := g.Members(pgid, pgid, at); err != nil || len(pids) != 3 {
			t.Fatalf("members = %v, %v", pids, err)
		}
	}
	if !table.read.Equal(read) {
		t.Fatal("a look between rescans read every process")
	}
}

func TestReadArgvLeavesTheEnvironmentToWithEnv(t *testing.T) {
	cmd := start(t, "sleep", "10")
	eventually(t, "sleep", func() bool {
		p, err := ReadArgv(cmd.Process.Pid)
		return err == nil && slices.Equal(p.Argv, []string{"sleep", "10"}) && p.Env == nil
	})
	p, _ := ReadArgv(cmd.Process.Pid)
	whole, err := Read(cmd.Process.Pid)
	if err != nil || len(whole.Env) == 0 || !slices.Equal(WithEnv(p).Env, whole.Env) {
		t.Fatalf("WithEnv = %d vars, Read = %d, %v", len(WithEnv(p).Env), len(whole.Env), err)
	}
}

func BenchmarkGroupLook(b *testing.B) {
	pid := os.Getppid()
	var g Group
	now := time.Now()
	for b.Loop() {
		g.under(pid, pid, now)
	}
}
