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
	"pocketd/internal/proto"
)

// hostAddWithin is how long `host add` waits for this machine's pocketd to answer.
const hostAddWithin = 30 * time.Second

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
		return err
	}
	if *asJSON {
		return printJSON(stdout, map[string]string{"id": h.ID, "name": h.Name, "link": h.Link.State})
	}
	_, err = fmt.Fprintln(stdout, h.ID)
	return err
}

// addHost adds the ssh alias as a host, or takes the host already added for it, and has pocketd installed there unless
// its link is online. It doesn't wait for the install: pocketd runs it on its own and the desktop shows how it goes.
func addHost(c *client, alias, name string) (proto.Host, error) {
	h, err := aliasHostOrAdd(c, alias, name)
	if err != nil || h.Link.State == proto.LinkOnline {
		return h, err
	}
	_, err = c.call("ack", map[string]any{"type": "host.install", "hostId": h.ID})
	var r refused
	if errors.As(err, &r) && r.code == proto.CodeHostBusy {
		return h, nil
	}
	return h, err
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
