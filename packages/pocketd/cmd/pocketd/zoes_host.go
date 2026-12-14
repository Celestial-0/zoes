package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"time"

	"pocketd/internal/config"
	"pocketd/internal/hosts"
	"pocketd/internal/proto"
)

// hostAddWithin is how long `host add` waits for pocketd to be installed on the host and linked.
const hostAddWithin = 3 * time.Minute

func hostAddCmd(flags *flag.FlagSet, args []string, stdout io.Writer) error {
	name := flags.String("name", "", "")
	asJSON := flags.Bool("json", false, "")
	pos, err := positional(flags, args)
	if err != nil || len(pos) != 1 {
		return errUsage
	}
	ctx, cancel := context.WithTimeout(context.Background(), hostAddWithin)
	defer cancel()
	c, err := dialClient(ctx, config.Sock(), proto.CapHosts)
	if err != nil {
		return err
	}
	defer c.close()
	h, err := addHost(c, pos[0], *name)
	if err != nil {
		switch {
		// The feed sends only changes, so a link failing again the same way after the install says nothing new.
		case ctx.Err() != nil && h.Link.State == proto.LinkFailed:
			return fmt.Errorf("can't link to %s: %s", h.Name, h.Link.Failure)
		case ctx.Err() != nil:
			return fmt.Errorf("%s didn't come online within %s", pos[0], hostAddWithin)
		}
		return err
	}
	if *asJSON {
		return printJSON(stdout, map[string]string{"id": h.ID, "name": h.Name, "link": h.Link.State})
	}
	_, err = fmt.Fprintln(stdout, h.ID)
	return err
}

// addHost adds the ssh alias as a host, or takes the host already added for it, installs pocketd there and waits
// for the link to come online.
func addHost(c *client, alias, name string) (proto.Host, error) {
	h, err := aliasHostOrAdd(c, alias, name)
	if err != nil {
		return proto.Host{}, err
	}
	if h.Link.State == proto.LinkOnline {
		return h, nil
	}
	w := hostAdd{host: h}
	_, err = c.call("ack", map[string]any{"type": "host.install", "hostId": h.ID})
	var r refused
	switch {
	// Another install, as the desktop's, is already under way; its end is waited for all the same.
	case errors.As(err, &r) && r.code == proto.CodeHostBusy:
	case err != nil:
		return proto.Host{}, err
	}
	for {
		kind, _, raw, err := c.read(c.ctx)
		switch {
		case err != nil && w.installed:
			return w.host, err
		case err != nil:
			return proto.Host{}, err
		}
		if done, err := w.see(kind, raw); done || err != nil {
			return w.host, err
		}
	}
}

// aliasHostOrAdd is the host added for alias, which it adds first if none is, as another caller may have meanwhile.
func aliasHostOrAdd(c *client, alias, name string) (proto.Host, error) {
	for range 2 {
		raw, err := c.call("host.list", map[string]any{"type": "host.list"})
		if err != nil {
			return proto.Host{}, err
		}
		var l proto.HostList
		if err := json.Unmarshal(raw, &l); err != nil {
			return proto.Host{}, err
		}
		if h, found := aliasHost(l.Hosts, alias); found {
			return h, nil
		}
		raw, err = c.call("host.update", map[string]any{"type": "host.add", "target": proto.HostTarget{Kind: "alias", Name: alias}, "name": name})
		var r refused
		switch {
		case errors.As(err, &r) && r.code == proto.CodeHostExists:
			continue
		case err != nil:
			return proto.Host{}, err
		}
		var u proto.HostUpdate
		err = json.Unmarshal(raw, &u)
		return u.Host, err
	}
	return proto.Host{}, fmt.Errorf("%s is added as a host, but not as an ssh alias", alias)
}

func aliasHost(hosts []proto.Host, alias string) (proto.Host, bool) {
	for _, h := range hosts {
		if h.Target == (proto.HostTarget{Kind: "alias", Name: alias}) {
			return h, true
		}
	}
	return proto.Host{}, false
}

// hostAdd follows a host from its install to its link coming online.
type hostAdd struct {
	host      proto.Host
	installed bool
	// relinked: the link left the state it had before the install ended, so a failure now is the new link's.
	relinked bool
}

// see takes one of pocketd's messages and says whether the host is online, or why it won't be.
func (a *hostAdd) see(kind string, raw []byte) (bool, error) {
	switch kind {
	case "host.progress":
		var p proto.HostProgress
		if err := json.Unmarshal(raw, &p); err != nil || p.HostID != a.host.ID {
			return false, err
		}
		switch hosts.ProgressKind(p.Progress.Kind) {
		case hosts.ProgressError:
			return false, fmt.Errorf("can't install on %s: %s", a.host.Name, p.Progress.Text)
		case hosts.ProgressDone, hosts.ProgressRunning:
			a.installed = true
		}
		return false, nil
	case "host.update":
		var u proto.HostUpdate
		if err := json.Unmarshal(raw, &u); err != nil || u.Host.ID != a.host.ID {
			return false, err
		}
		a.host = u.Host
	case "host.list":
		var l proto.HostList
		if err := json.Unmarshal(raw, &l); err != nil {
			return false, err
		}
		for _, h := range l.Hosts {
			if h.ID == a.host.ID {
				a.host = h
			}
		}
	default:
		return false, nil
	}
	failed := a.host.Link.State == proto.LinkFailed
	switch {
	case a.host.Link.State == proto.LinkOnline:
		return true, nil
	// Until pocketd is installed and the link starts again, it fails for want of pocketd on the host.
	case a.relinked && failed:
		return false, fmt.Errorf("can't link to %s: %s", a.host.Name, a.host.Link.Failure)
	case a.installed && !failed:
		a.relinked = true
	}
	return false, nil
}
