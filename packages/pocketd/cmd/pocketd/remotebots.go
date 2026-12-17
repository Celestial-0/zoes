package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"maps"
	"sync"
	"time"

	"pocketd/internal/botstore"
	"pocketd/internal/hosts"
	"pocketd/internal/orch"
	"pocketd/internal/registry"
	"pocketd/internal/secrets"
	"pocketd/internal/wsserver"
)

// remoteBots runs the bots their owner set to run on a linked host (launch.RemoteHomes): it ships each to its host
// when its Home chat opens, takes its folder and facts back after each of its turns there, and says when its host
// can't be reached. The bot store here stays the bot's source of truth.
type remoteBots struct {
	hosts   *hosts.Manager // nil until the hosts open
	bots    *botstore.Store
	secrets secrets.Store
	reg     *registry.Registry
	chats   *orch.Store
	from    string // this computer's host id

	mu sync.Mutex
	// failed is why each bot's last open failed. The files each host last had of a bot are the store's Shipped.
	failed map[string]string
	busy   map[string]bool
}

// Open is launch.RemoteHomes.
func (r *remoteBots) Open(b botstore.Bot, group string) (string, error) {
	if r.hosts == nil {
		return "", errors.New("Linked hosts are off on this computer")
	}
	sh, err := r.bots.Ship(b.ID)
	if err != nil {
		return "", err
	}
	if f := r.reg.Load(); b.Project != "" {
		for _, p := range f.Projects {
			if f.Repos[p].ID == b.Project {
				sh.Project = f.Name(p)
			}
		}
	}
	lent := map[string]string{}
	for _, c := range sh.Connectors {
		for _, key := range botstore.SecretKeys(c.Config) {
			item := botstore.SecretItem(b.ID, c.Name, key)
			if r.secrets == nil {
				break
			}
			if v, err := r.secrets.Get(item); err == nil {
				lent[item] = v
			}
		}
	}
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	msg := map[string]any{"type": "bot.host.open", "from": r.from, "shipment": sh, "groupId": group, "secrets": lent}
	agent, err := "", fitsAFrame(msg)
	if err == nil {
		agent, err = r.hosts.OpenBot(ctx, b.RunsOn, msg)
	}
	r.mu.Lock()
	if err != nil {
		r.failed[b.ID] = r.why(b.RunsOn, err)
	} else {
		if err := r.bots.SetShipped(b.ID, botstore.Revisions(sh.Files)); err != nil {
			log.Printf("bots: keeping what %s sent %s: %v", b.RunsOn, b.ID, err)
		}
		delete(r.failed, b.ID)
	}
	why := r.failed[b.ID]
	r.mu.Unlock()
	r.bots.Touch()
	if err != nil {
		return "", errors.New(why)
	}
	return agent, nil
}

var errShipmentTooBig = errors.New("The bot's folder is too big to open on another computer")

// fitsAFrame is nil when msg, as it goes out, is a message the host takes: it reads one message whole and refuses it
// over wsserver.MaxFrame, which a folder of files grown by base64 can pass long before botstore.MaxShipment.
func fitsAFrame(msg map[string]any) error {
	raw, err := json.Marshal(msg)
	if err != nil {
		return err
	}
	if len(raw) > wsserver.MaxFrame {
		return fmt.Errorf("%w: %d KB to send, %d KB the most", errShipmentTooBig, len(raw)>>10, wsserver.MaxFrame>>10)
	}
	return nil
}

// Live is launch.RemoteHomes: the chat hasn't closed, whether or not its host is online now.
func (r *remoteBots) Live(agent string) bool {
	s, err := r.chats.Session(agent)
	return err == nil && s != nil && s.ClosedAt == 0 && s.Status != "closed"
}

// Close is launch.RemoteHomes. A host that can't be reached keeps the chat.
func (r *remoteBots) Close(agent string) {
	host, theirs := hosts.Untag(agent)
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
		defer cancel()
		if err := r.hosts.Send(ctx, host, map[string]any{"type": "agent.close", "agentId": theirs}); err != nil {
			log.Printf("bots: closing %s: %v", agent, err)
		}
	}()
}

// why is what a bot on host shows when opening it there failed: its host can't be reached, or the host's refusal.
func (r *remoteBots) why(host string, err error) string {
	if errors.Is(err, errShipmentTooBig) {
		return err.Error()
	}
	if ref, ok := errors.AsType[hosts.Refusal](err); ok {
		return ref.Reply.Message
	}
	return "Couldn't reach " + r.hostName(host)
}

func (r *remoteBots) hostName(id string) string {
	if r.hosts != nil {
		for _, h := range r.hosts.List() {
			if h.ID == id {
				return h.Name
			}
		}
	}
	return id
}

// online says host's link is up.
func (r *remoteBots) online(host string) bool {
	if r.hosts == nil {
		return false
	}
	for _, h := range r.hosts.List() {
		if h.ID == host {
			return h.Link.State == hosts.StateOnline
		}
	}
	return false
}

// HostError is why bot b's host can't be reached, "" while it can: its last open failed, or its link is down.
func (r *remoteBots) HostError(b botstore.Bot) string {
	r.mu.Lock()
	why := r.failed[b.ID]
	r.mu.Unlock()
	if why == "" && !r.online(b.RunsOn) {
		why = "Couldn't reach " + r.hostName(b.RunsOn)
	}
	return why
}

// homeOf is the bot whose Home chat on a host session is.
func (r *remoteBots) homeOf(session string) (botstore.Bot, bool) {
	if !hosts.Tagged(session) {
		return botstore.Bot{}, false
	}
	all, err := r.bots.Bots()
	if err != nil {
		return botstore.Bot{}, false
	}
	for _, b := range all {
		if b.RunsOn != "" && b.RemoteHome == session {
			return b, true
		}
	}
	return botstore.Bot{}, false
}

// Waiting says session is the Home chat of a bot whose host can't be reached: what is sent to it is held until the
// host is back.
func (r *remoteBots) Waiting(session string) bool {
	b, ok := r.homeOf(session)
	return ok && !r.online(b.RunsOn)
}

// Linked is host's link back up: each of its bots is shown reachable again.
func (r *remoteBots) Linked(host string) []string {
	var ids []string
	all, _ := r.bots.Bots()
	r.mu.Lock()
	for _, b := range all {
		if b.RunsOn == host {
			delete(r.failed, b.ID)
			ids = append(ids, b.ID)
		}
	}
	r.mu.Unlock()
	r.bots.Touch()
	return ids
}

// Status hears each mirrored session's status: a bot's Home chat on a host whose turn ended, or that closed, gives its
// folder and facts back.
func (r *remoteBots) Status(session, status string) {
	busy := status == "working" || status == "needsYou"
	r.mu.Lock()
	was := r.busy[session]
	if busy {
		r.busy[session] = true
	} else {
		delete(r.busy, session)
	}
	r.mu.Unlock()
	if was && !busy {
		if b, ok := r.homeOf(session); ok {
			go r.pull(b)
		}
	}
}

// pull takes back what bot b's run on its host changed. A pull that fails changes nothing here; the next one, after
// the bot's next turn, takes it all.
func (r *remoteBots) pull(b botstore.Bot) {
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	sh, err := r.hosts.PullBot(ctx, b.RunsOn, b.ID)
	if err != nil {
		log.Printf("bots: taking back %s from %s: %v", b.ID, b.RunsOn, err)
		return
	}
	sent, err := r.bots.Shipped(b.ID)
	if err != nil {
		log.Printf("bots: taking back %s from %s: %v", b.ID, b.RunsOn, err)
		return
	}
	if _, err := r.bots.TakeBack(b.ID, sent, sh); err != nil {
		log.Printf("bots: taking back %s from %s: %v", b.ID, b.RunsOn, err)
		return
	}
	if err := r.bots.SetShipped(b.ID, botstore.Revisions(sh.Files)); err != nil {
		log.Printf("bots: keeping what %s sent %s: %v", b.RunsOn, b.ID, err)
	}
}

// watch tells the bot list each time a host's link goes up or down, until ctx ends, so each of its bots shows
// whether it can be reached.
func (r *remoteBots) watch(ctx context.Context) {
	was := map[string]bool{}
	for {
		changed := r.hosts.Changed()
		now := map[string]bool{}
		for _, h := range r.hosts.List() {
			now[h.ID] = h.Link.State == hosts.StateOnline
		}
		if !maps.Equal(now, was) {
			r.bots.Touch()
		}
		was = now
		select {
		case <-ctx.Done():
			return
		case <-changed:
		}
	}
}
