package hosts

import (
	"context"
	"errors"
	"os/exec"
	"strconv"
	"strings"

	"pocketd/internal/proto"
)

func (m *Manager) DirectDestination(ctx context.Context, id string) (*proto.DirectDestination, error) {
	var host Host
	for _, h := range m.List() {
		if h.ID == id {
			host = h.Host
		}
	}
	if host.ID == "" || host.Windows || host.Boat != "" {
		return nil, errors.New("Direct links need an SSH host")
	}
	args := []string{"-G"}
	known := m.paths.KnownHosts(id)
	args = append(args, knownHostsOption(known)...)
	args = append(args, destination(host, "")...)
	cmd := exec.CommandContext(ctx, "ssh", args...)
	cmd.Env = m.env()
	out, err := cmd.Output()
	if err != nil {
		return nil, err
	}
	d := &proto.DirectDestination{}
	files := []string{known}
	alias := ""
	for _, line := range strings.Split(string(out), "\n") {
		key, value, ok := strings.Cut(line, " ")
		if !ok {
			continue
		}
		switch key {
		case "hostname":
			d.Address = value
		case "port":
			d.Port, err = strconv.Atoi(value)
			if err != nil {
				return nil, err
			}
		case "user":
			d.User = value
		case "hostkeyalias":
			alias = value
		case "userknownhostsfile":
			files = append(files, strings.TrimPrefix(value, known+" "))
		case "globalknownhostsfile":
			files = append(files, strings.Fields(value)...)
		case "proxycommand", "proxyjump":
			if value != "none" {
				return nil, errors.New("A direct link needs an address reachable without this Mac's SSH proxy")
			}
		}
	}
	lookup := alias
	if lookup == "" {
		lookup = d.Address
		if d.Port != 22 {
			lookup = "[" + lookup + "]:" + strconv.Itoa(d.Port)
		}
	}
	var keys []string
	revoked := map[string]bool{}
	for _, file := range files {
		cmd := exec.CommandContext(ctx, "ssh-keygen", "-F", lookup, "-f", file)
		cmd.Env = m.env()
		data, err := cmd.Output()
		if err != nil {
			continue
		}
		for _, line := range strings.Split(string(data), "\n") {
			f := strings.Fields(line)
			if len(f) >= 4 && f[0] == "@revoked" {
				revoked[f[2]+" "+f[3]] = true
			} else if len(f) >= 3 && !strings.HasPrefix(f[0], "#") && !strings.HasPrefix(f[0], "@") {
				keys = append(keys, f[1]+" "+f[2])
			}
		}
	}
	for _, key := range keys {
		if !revoked[key] {
			d.HostKey = key
			break
		}
	}
	if d.HostKey == "" {
		return nil, errors.New("The host has no saved SSH host key")
	}
	return d, nil
}
