package botstore

import (
	"cmp"
	"crypto/rand"
	"encoding/base32"
	"slices"
	"strings"
)

// idEncoding writes ids: base32 with no padding, lower-cased by NewID.
var idEncoding = base32.StdEncoding.WithPadding(base32.NoPadding)

// NewID is prefix and n random bytes from crypto/rand in lower-case base32 with no padding. A run id,
// NewID("run_", 16), carries 128 bits, so a bot can't guess another run's.
func NewID(prefix string, n int) string {
	b := make([]byte, n)
	rand.Read(b) // crypto/rand.Read never returns an error since Go 1.24; it crashes instead
	return prefix + strings.ToLower(idEncoding.EncodeToString(b))
}

// modeRank orders the permission modes from strictest to loosest. "settings" (the agent's own settings)
// counts as ask: pocketd can't see what they allow.
var modeRank = map[string]int{"settings": 0, "ask": 0, "edits": 1, "auto": 2, "full": 3}

// Strictest is the narrowest of modes, ask < edits < auto < full. An empty mode is skipped; one it doesn't
// know counts as ask, and so does none at all.
func Strictest(modes ...string) string {
	out, rank := "ask", len(modeRank)
	for _, m := range modes {
		if m == "" {
			continue
		}
		r, ok := modeRank[m]
		if !ok || m == "settings" {
			m, r = "ask", 0
		}
		if r < rank {
			out, rank = m, r
		}
	}
	return out
}

// ResolveIdentity is the GitHub identity a run of b takes: b's own override, else that of the group via it
// came through, else that of its only group, else the App.
func ResolveIdentity(b Bot, via string, groups []Group) string {
	if b.GitHubIdentity != "" {
		return b.GitHubIdentity
	}
	if i := slices.IndexFunc(groups, func(g Group) bool { return g.ID == via }); i >= 0 {
		return cmp.Or(groups[i].GitHubIdentity, IdentityApp)
	}
	if len(groups) == 1 {
		return cmp.Or(groups[0].GitHubIdentity, IdentityApp)
	}
	return IdentityApp
}

// NarrowTools is the tools in both have and want, in have's order. A nil list allows every tool, so nil
// with nil is nil; an empty result is empty, not nil: no tool at all.
func NarrowTools(have, want []string) []string {
	switch {
	case want == nil:
		return slices.Clone(have)
	case have == nil:
		return slices.Clone(want)
	}
	out := []string{}
	for _, t := range have {
		if slices.Contains(want, t) {
			out = append(out, t)
		}
	}
	return out
}
