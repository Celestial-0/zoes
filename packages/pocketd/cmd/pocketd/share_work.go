package main

import (
	"context"
	"encoding/json"
	"errors"
	"slices"

	"pocketd/internal/accounts"
	"pocketd/internal/ops"
	"pocketd/internal/proto"
	"pocketd/internal/sysstat"
)

type taskRuntime struct {
	moveRuntime
	accounts *accounts.Store
}

func (r taskRuntime) Reading(ctx context.Context, id, provider string) (sysstat.Stats, bool, error) {
	var st sysstat.Stats
	var list []accounts.Account
	var providers []proto.ProviderInfo
	if id == "" {
		var err error
		st, err = sysstat.Read(false)
		if err != nil {
			return st, false, err
		}
		list = r.accounts.List(func(string, string) int { return 0 })
		providers = r.o.host.Launcher.Providers()
	} else {
		hm, err := r.manager()
		if err != nil {
			return st, false, err
		}
		reply, err := hm.Operation(ctx, id, ops.Msg{Op: "stats"})
		if err != nil {
			return st, false, err
		}
		if reply.Stats == nil {
			return st, false, errors.New("Machine did not report memory")
		}
		st = *reply.Stats
		reply, err = hm.Operation(ctx, id, ops.Msg{Op: "accounts"})
		if err != nil {
			return st, false, err
		}
		list = reply.Accounts
		raw, err := hm.Call(ctx, id, "agent.providers", map[string]any{"type": "agent.providers"})
		if err != nil {
			return st, false, err
		}
		var available proto.AgentProviders
		if err = json.Unmarshal(raw, &available); err != nil {
			return st, false, err
		}
		providers = available.Providers
	}
	signed := !slices.Contains(accounts.Providers, provider)
	for _, a := range list {
		if a.Provider == provider && a.SignedIn && !a.Expired {
			signed = true
		}
	}
	installed := slices.ContainsFunc(providers, func(p proto.ProviderInfo) bool { return p.ID == provider && p.Available })
	return st, signed && installed, nil
}
