package hostlink

import (
	"context"
	"encoding/base64"
	"encoding/binary"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"pocketd/internal/proto"
)

func validPublicKey(key string) bool {
	if len(key) > 16384 || strings.ContainsAny(key, "\r\n\x00") {
		return false
	}
	f := strings.Fields(key)
	if len(f) < 2 || !(f[0] == "ssh-ed25519" || f[0] == "ssh-rsa" || strings.HasPrefix(f[0], "ecdsa-sha2-nistp")) {
		return false
	}
	b, err := base64.StdEncoding.DecodeString(f[1])
	if err != nil || len(b) < 4 {
		return false
	}
	n := int(binary.BigEndian.Uint32(b))
	return n <= len(b)-4 && string(b[4:4+n]) == f[0]
}

func validDestination(d *proto.DirectDestination) error {
	if d == nil || d.Port < 1 || d.Port > 65535 || !validPublicKey(d.HostKey) {
		return errors.New("invalid direct destination or SSH host key")
	}
	for _, s := range []string{d.Address, d.User} {
		if s == "" || len(s) > 255 || s[0] == '-' {
			return errors.New("invalid direct address or username")
		}
		for _, c := range s {
			if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || strings.ContainsRune("._-:%", c)) {
				return errors.New("invalid direct address or username")
			}
		}
	}
	return nil
}

func shellQuote(s string) string { return "'" + strings.ReplaceAll(s, "'", "'\"'\"'") + "'" }

func privateWrite(path string, data []byte) error {
	f, err := os.CreateTemp(filepath.Dir(path), ".link-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	if _, err = f.Write(data); err != nil {
		f.Close()
		return err
	}
	if err = f.Close(); err != nil {
		return err
	}
	return os.Rename(f.Name(), path)
}

func (s *Service) keysFile() (string, error) {
	if err := os.MkdirAll(s.sshDir, 0700); err != nil {
		return "", err
	}
	info, err := os.Lstat(s.sshDir)
	if err != nil || !info.IsDir() {
		return "", errors.New("SSH directory must not be a symlink")
	}
	path := filepath.Join(s.sshDir, "authorized_keys")
	if info, err := os.Lstat(path); err == nil && !info.Mode().IsRegular() {
		return "", errors.New("authorized_keys must be a regular file")
	} else if err != nil && !errors.Is(err, os.ErrNotExist) {
		return "", err
	}
	return path, nil
}

func (s *Service) install(id, key string) error {
	path, err := s.keysFile()
	if err != nil {
		return err
	}
	bin, err := os.Executable()
	if err != nil {
		return err
	}
	for _, path := range []string{bin, s.home} {
		if !filepath.IsAbs(path) || strings.ContainsAny(path, "\r\n\x00") {
			return errors.New("invalid link command path")
		}
	}
	command := "/usr/bin/env POCKET_HOME=" + shellQuote(s.home) + " " + shellQuote(bin) + " link serve " + id
	command = strings.ReplaceAll(strings.ReplaceAll(command, `\`, `\\`), `"`, `\"`)
	f := strings.Fields(key)
	line := "restrict,command=\"" + command + "\" " + f[0] + " " + f[1] + " zoes-link:" + id + "\n"
	data, err := os.ReadFile(path)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	data = withoutKey(data, id)
	if len(data) > 0 && data[len(data)-1] != '\n' {
		data = append(data, '\n')
	}
	return privateWrite(path, append(data, line...))
}

func withoutKey(data []byte, id string) []byte {
	var out strings.Builder
	for _, line := range strings.SplitAfter(string(data), "\n") {
		if !strings.HasSuffix(strings.TrimSuffix(line, "\n"), " zoes-link:"+id) {
			out.WriteString(line)
		}
	}
	return []byte(out.String())
}

func (s *Service) removeKey(id string) error {
	path := filepath.Join(s.sshDir, "authorized_keys")
	data, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if _, err = s.keysFile(); err != nil {
		return err
	}
	return privateWrite(path, withoutKey(data, id))
}

func (s *Service) Outbound(target string) (Record, error) {
	rs, err := s.Records("out")
	for _, r := range rs {
		if r.TargetID == target {
			return s.Check(r.ID)
		}
	}
	if err != nil {
		return Record{}, err
	}
	return Record{}, errors.New("No direct link to that host")
}

func (s *Service) Call(ctx context.Context, r Record, request Request) (Reply, error) {
	if !ValidID(r.ID) || r.Role != "out" {
		return Reply{}, errors.New("invalid outbound link")
	}
	if err := validDestination(r.Destination); err != nil {
		return Reply{}, err
	}
	d := r.Destination
	known := filepath.Join(filepath.Dir(s.key(r.ID)), "known_hosts")
	if err := privateWrite(known, []byte(r.ID+" "+d.HostKey+"\n")); err != nil {
		return Reply{}, err
	}
	cmd := exec.CommandContext(ctx, "ssh", "-F", "/dev/null", "-T", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none", "-o", "ClearAllForwardings=yes", "-o", "StrictHostKeyChecking=yes", "-o", "GlobalKnownHostsFile=/dev/null", "-o", "UserKnownHostsFile="+known, "-o", "HostKeyAlias="+r.ID, "-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=5", "-o", "ServerAliveCountMax=3", "-i", s.key(r.ID), "-p", strconv.Itoa(d.Port), "-l", d.User, "--", d.Address, "pocketd link")
	input, err := cmd.StdinPipe()
	if err != nil {
		return Reply{}, err
	}
	output, err := cmd.StdoutPipe()
	if err != nil {
		return Reply{}, err
	}
	if err = cmd.Start(); err != nil {
		return Reply{}, err
	}
	defer func() { _ = cmd.Process.Kill(); _ = cmd.Wait() }()
	if err = WriteFrame(input, request); err != nil {
		return Reply{}, err
	}
	defer input.Close()
	var reply Reply
	if err = ReadFrame(output, &reply); err != nil {
		return reply, fmt.Errorf("direct task connection: %w", err)
	}
	if reply.Error != "" {
		return reply, errors.New(reply.Error)
	}
	_, err = s.db.Exec(`UPDATE host_links SET last_used=? WHERE id=? AND enabled=1`, time.Now().UnixMilli(), r.ID)
	return reply, err
}
