package main

import (
	"net"
	"slices"

	"pocketd/internal/hosts"
	"pocketd/internal/machinepolicy"
	"pocketd/internal/sim"
)

// deviceHosts is the linked hosts as machines with devices.
type deviceHosts struct {
	m      *hosts.Manager
	policy *machinepolicy.Service
}

func (h deviceHosts) Online() []sim.Machine {
	var out []sim.Machine
	for _, e := range h.m.List() {
		if e.Link.State == hosts.StateOnline {
			out = append(out, sim.Machine{ID: e.ID, Name: e.Name})
		}
	}
	return out
}

func (h deviceHosts) Dial(id string) (net.Conn, error) { return h.m.DialDevices(id) }

func (h deviceHosts) Agents(id string) string {
	if !slices.ContainsFunc(h.m.List(), func(e hosts.Entry) bool { return e.ID == id }) {
		return ""
	}
	p, err := h.policy.Get(id)
	if err != nil {
		return "nothing"
	}
	return p.AgentsFromOthers
}
