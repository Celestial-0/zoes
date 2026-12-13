//go:build unix

package hostlink

import (
	"bytes"
	"context"
	"encoding/binary"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"os/user"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

// This fixture probes sshd before a production link dispatcher exists.
func TestHostLinkSpikeCommand(t *testing.T) {
	i := 0
	for i < len(os.Args) && os.Args[i] != "--host-link-spike" {
		i++
	}
	if i == len(os.Args) {
		return
	}
	args := os.Args[i+1:]
	if len(args) != 4 || strings.Join(args[1:], " ") != "link serve spike" {
		os.Exit(2)
	}
	fmt.Fprintln(os.Stderr, "pocketd link serve spike")
	if os.Getenv("SSH_ORIGINAL_COMMAND") != "true" {
		os.Exit(1)
	}
	for {
		var size uint32
		if binary.Read(os.Stdin, binary.BigEndian, &size) != nil || size > 1024 {
			os.Exit(1)
		}
		request := make([]byte, size)
		if _, err := io.ReadFull(os.Stdin, request); err != nil {
			os.Exit(1)
		}
		if _, err := os.Stat(args[0]); err != nil {
			os.Exit(1)
		}
		switch string(request) {
		case "start", "follow", "cancel":
			if binary.Write(os.Stdout, binary.BigEndian, size) != nil {
				os.Exit(1)
			}
			if _, err := os.Stdout.Write(request); err != nil {
				os.Exit(1)
			}
		default:
			os.Exit(1)
		}
	}
}

type spikeSSH struct {
	t                                   *testing.T
	dir, user, port, key, keys, current string
}

func spikeRun(t *testing.T, name string, args ...string) ([]byte, error) {
	t.Helper()
	ctx, cancel := context.WithTimeout(t.Context(), 10*time.Second)
	defer cancel()
	out, err := exec.CommandContext(ctx, name, args...).CombinedOutput()
	if ctx.Err() != nil {
		t.Fatalf("%s timed out: %s", name, out)
	}
	return out, err
}

func (s *spikeSSH) args() []string {
	return []string{"-F", "/dev/null", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=" + filepath.Join(s.dir, "known_hosts"), "-o", "ConnectTimeout=3", "-i", s.key, "-p", s.port}
}

func (s *spikeSSH) target() string { return s.user + "@127.0.0.1" }

func (s *spikeSSH) forced() int {
	log, err := os.ReadFile(filepath.Join(s.dir, "sshd.log"))
	if err != nil {
		s.t.Fatal(err)
	}
	return bytes.Count(log, []byte("Starting session: forced-command (key-option)"))
}

func (s *spikeSSH) command(extra ...string) *exec.Cmd {
	ctx, cancel := context.WithTimeout(s.t.Context(), 10*time.Second)
	s.t.Cleanup(cancel)
	return exec.CommandContext(ctx, "ssh", append(s.args(), extra...)...)
}

func spikeWrite(t *testing.T, path string, data []byte, mode os.FileMode) {
	t.Helper()
	if err := os.WriteFile(path, data, mode); err != nil {
		t.Fatal(err)
	}
}

func spikePort(t *testing.T) string {
	t.Helper()
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer l.Close()
	return strconv.Itoa(l.Addr().(*net.TCPAddr).Port)
}

func startSpikeSSH(t *testing.T) *spikeSSH {
	t.Helper()
	sshd, err := exec.LookPath("sshd")
	if err != nil {
		t.Skip("host-link spike requires a real sshd; sshd is not available")
	}
	for _, name := range []string{"ssh", "ssh-keygen", "scp", "sftp"} {
		if _, err := exec.LookPath(name); err != nil {
			t.Fatalf("host-link spike requires %s: %v", name, err)
		}
	}
	u, err := user.Current()
	if err != nil {
		t.Fatal(err)
	}
	dir := t.TempDir()
	s := &spikeSSH{t: t, dir: dir, user: u.Username, port: spikePort(t), key: filepath.Join(dir, "source_key"), keys: filepath.Join(dir, "authorized_keys"), current: filepath.Join(dir, "current")}
	for _, key := range []string{s.key, filepath.Join(dir, "host_key")} {
		if out, err := spikeRun(t, "ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key); err != nil {
			t.Fatalf("generate temporary key: %v: %s", err, out)
		}
		if info, err := os.Stat(key); err != nil || info.Mode().Perm() != 0600 {
			t.Fatalf("private key must be 0600: %v %v", info, err)
		}
	}
	bin, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	quote := func(s string) string { return "'" + strings.ReplaceAll(s, "'", "'\"'\"'") + "'" }
	wrapper := filepath.Join(dir, "pocketd")
	spikeWrite(t, wrapper, []byte("#!/bin/sh\nexec "+quote(bin)+" -test.run '^TestHostLinkSpikeCommand$' -- --host-link-spike "+quote(s.current)+" \"$@\"\n"), 0700)
	public, err := os.ReadFile(s.key + ".pub")
	if err != nil {
		t.Fatal(err)
	}
	spikeWrite(t, s.keys, []byte("restrict,command=\""+wrapper+" link serve spike\" "+string(public)), 0600)
	spikeWrite(t, s.current, nil, 0600)
	config := fmt.Sprintf("ListenAddress 127.0.0.1\nPort %s\nHostKey %s\nAuthorizedKeysFile %s\nPidFile %s\nStrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin yes\nAllowUsers %s\nAllowTcpForwarding yes\nAllowStreamLocalForwarding yes\nLogLevel VERBOSE\nSubsystem sftp internal-sftp\n", s.port, strconv.Quote(filepath.Join(dir, "host_key")), strconv.Quote(s.keys), strconv.Quote(filepath.Join(dir, "sshd.pid")), s.user)
	path := filepath.Join(dir, "sshd_config")
	spikeWrite(t, path, []byte(config), 0600)
	logPath := filepath.Join(dir, "sshd.log")
	daemon := exec.Command(sshd, "-D", "-e", "-f", path)
	log, err := os.Create(logPath)
	if err != nil {
		t.Fatal(err)
	}
	daemon.Stdout, daemon.Stderr = log, log
	daemon.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	if err := daemon.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		_ = syscall.Kill(-daemon.Process.Pid, syscall.SIGKILL)
		_ = daemon.Wait()
		_ = log.Close()
		if t.Failed() {
			data, _ := os.ReadFile(logPath)
			t.Logf("temporary sshd log:\n%s", data)
		}
	})
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); {
		conn, err := net.DialTimeout("tcp", "127.0.0.1:"+s.port, 100*time.Millisecond)
		if err == nil {
			conn.Close()
			return s
		}
		time.Sleep(20 * time.Millisecond)
	}
	t.Fatal("temporary sshd did not listen")
	return nil
}

func spikeFrame(verb string) []byte {
	var b bytes.Buffer
	_ = binary.Write(&b, binary.BigEndian, uint32(len(verb)))
	b.WriteString(verb)
	return b.Bytes()
}

func TestARestrictedHostKeyOnlyReachesTheTaskDispatcher(t *testing.T) {
	s := startSpikeSSH(t)
	for _, verb := range []string{"start", "follow", "cancel", "shell", "read", "../start"} {
		t.Run(verb, func(t *testing.T) {
			cmd := s.command(s.target(), "true")
			cmd.Stdin = bytes.NewReader(spikeFrame(verb))
			var stderr bytes.Buffer
			cmd.Stderr = &stderr
			out, err := cmd.Output()
			allowed := verb == "start" || verb == "follow" || verb == "cancel"
			// The fixture exits on EOF after its framed response.
			if !strings.Contains(stderr.String(), "pocketd link serve spike") || (allowed && !bytes.Equal(out, spikeFrame(verb))) || (!allowed && (err == nil || len(out) != 0)) {
				t.Fatalf("request %q: %v, stdout %q, stderr %s", verb, err, out, &stderr)
			}
		})
	}
	t.Run("interactive shell", func(t *testing.T) {
		cmd := s.command("-tt", s.target())
		out, err := cmd.CombinedOutput()
		if err == nil || !bytes.Contains(out, []byte("PTY allocation request failed")) {
			t.Fatalf("interactive shell: %v: %s", err, out)
		}
	})
	for _, legacy := range []bool{false, true} {
		t.Run(fmt.Sprintf("scp legacy %v", legacy), func(t *testing.T) {
			secret := filepath.Join(s.dir, "secret")
			spikeWrite(t, secret, []byte("host-link-secret"), 0600)
			destination := filepath.Join(s.dir, "stolen")
			args := s.args()
			args[len(args)-2] = "-P"
			if legacy {
				args = append(args, "-O")
			}
			before := s.forced()
			out, err := spikeRun(t, "scp", append(args, s.target()+":"+secret, destination)...)
			if _, stat := os.Stat(destination); err == nil || !os.IsNotExist(stat) || bytes.Contains(out, []byte("host-link-secret")) || s.forced() != before+1 {
				t.Fatalf("scp read a file: %v: %s", err, out)
			}
		})
	}
	t.Run("sftp", func(t *testing.T) {
		args := s.args()
		args[len(args)-2] = "-P"
		before := s.forced()
		out, err := spikeRun(t, "sftp", append(args, "-b", "/dev/null", s.target())...)
		if err == nil || s.forced() != before+1 {
			t.Fatalf("sftp did not fail through the forced command: %v: %s", err, out)
		}
	})
	t.Run("remote forwarding", func(t *testing.T) {
		cmd := s.command("-N", "-o", "ExitOnForwardFailure=yes", "-R", "0:127.0.0.1:1", s.target())
		out, err := cmd.CombinedOutput()
		if err == nil || !bytes.Contains(out, []byte("remote port forwarding failed")) {
			t.Fatalf("remote forwarding: %v: %s", err, out)
		}
	})
	for _, dynamic := range []bool{false, true} {
		t.Run(fmt.Sprintf("local forwarding dynamic %v", dynamic), func(t *testing.T) {
			spikeForward(t, s, dynamic, "127.0.0.1:"+s.port)
		})
	}
	t.Run("unix socket forwarding", func(t *testing.T) {
		dir, err := os.MkdirTemp("/tmp", "host-link-socket-")
		if err != nil {
			t.Fatal(err)
		}
		defer os.RemoveAll(dir)
		socket := filepath.Join(dir, "private.sock")
		listener, err := net.Listen("unix", socket)
		if err != nil {
			t.Fatal(err)
		}
		defer listener.Close()
		go func() {
			if conn, err := listener.Accept(); err == nil {
				defer conn.Close()
				_, _ = conn.Write([]byte("private socket reached"))
			}
		}()
		spikeForward(t, s, false, socket)
	})
	t.Run("revocation", func(t *testing.T) {
		spikeRevoke(t, s)
	})
}

func spikeForward(t *testing.T, s *spikeSSH, dynamic bool, target string) {
	t.Helper()
	port := spikePort(t)
	flag, spec := "-L", port+":"+target
	if dynamic {
		flag, spec = "-D", port
	}
	cmd := s.command("-vv", "-N", flag, spec, s.target())
	logPath := filepath.Join(s.dir, "forward-"+port+".log")
	log, err := os.Create(logPath)
	if err != nil {
		t.Fatal(err)
	}
	defer log.Close()
	cmd.Stderr = log
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() { _ = cmd.Process.Kill(); _ = cmd.Wait() }()
	var conn net.Conn
	for deadline := time.Now().Add(5 * time.Second); time.Now().Before(deadline); {
		conn, err = net.DialTimeout("tcp", "127.0.0.1:"+port, 100*time.Millisecond)
		if err == nil {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	if err != nil {
		t.Fatal("local forwarding listener did not open", err)
	}
	defer conn.Close()
	_ = conn.SetDeadline(time.Now().Add(3 * time.Second))
	if dynamic {
		if _, err := conn.Write([]byte{5, 1, 0}); err != nil {
			t.Fatal(err)
		}
		var greeting [2]byte
		if _, err := io.ReadFull(conn, greeting[:]); err != nil || greeting != [2]byte{5, 0} {
			t.Fatalf("SOCKS greeting %v: %v", greeting, err)
		}
		p, _ := strconv.Atoi(s.port)
		if _, err := conn.Write([]byte{5, 1, 0, 1, 127, 0, 0, 1, byte(p >> 8), byte(p)}); err != nil {
			t.Fatal(err)
		}
	}
	var b [256]byte
	n, err := conn.Read(b[:])
	if n != 0 || err == nil {
		t.Fatalf("forwarded traffic escaped: %q: %v", b[:n], err)
	}
	data, _ := os.ReadFile(logPath)
	if !bytes.Contains(data, []byte("administratively prohibited")) {
		server, _ := os.ReadFile(filepath.Join(s.dir, "sshd.log"))
		if !bytes.Contains(server, []byte("refused streamlocal port forward:")) {
			t.Fatalf("forwarding was not refused by sshd: %s", data)
		}
	}
}

func spikeRevoke(t *testing.T, s *spikeSSH) {
	t.Helper()
	cmd := s.command(s.target(), "true")
	input, err := cmd.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	output, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() { _ = cmd.Process.Kill(); _ = cmd.Wait() }()
	if _, err := input.Write(spikeFrame("start")); err != nil {
		t.Fatal(err)
	}
	want := spikeFrame("start")
	got := make([]byte, len(want))
	if _, err := io.ReadFull(output, got); err != nil || !bytes.Equal(got, want) {
		t.Fatalf("live task channel: %q: %v", got, err)
	}
	if err := os.Remove(s.current); err != nil {
		t.Fatal(err)
	}
	if _, err := input.Write(spikeFrame("follow")); err != nil {
		t.Fatal(err)
	}
	if n, err := output.Read(got); n != 0 || err == nil {
		t.Fatalf("revoked id still works on an open channel: %q: %v", got[:n], err)
	}
	spikeWrite(t, s.keys, nil, 0600)
	out, err := s.command(s.target(), "true").CombinedOutput()
	if err == nil || !bytes.Contains(out, []byte("Permission denied (publickey")) {
		t.Fatalf("removed key still authenticates: %v: %s", err, out)
	}
}
