package mcp

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/json"
	"path/filepath"
	"strings"
	"unicode"

	"pocketd/internal/orch"
)

func secretTools() []Tool {
	return []Tool{
		{Name: "request_secret", Group: "C",
			Description: "When a password, token or code is needed, ask privately here instead of in chat. Never supply the value yourself. Specify exactly one destination: fieldRef from browser_snapshot for a password or one-time-code field (returns the tab to the user after filling), or command (Full access) as an absolute executable and literal arguments for a trusted local program that reads one line from stdin. No shell expansion or captured output. Call use_secret with the returned secretRef immediately.",
			Schema:      `{"type":"object","additionalProperties":false,"required":["label","reason"],"properties":{"label":{"type":"string","maxLength":60},"reason":{"type":"string","maxLength":180},"fieldRef":{"type":"string","maxLength":64},"command":{"type":"array","minItems":1,"maxItems":12,"items":{"type":"string","maxLength":220}}}}`,
			Run:         requestSecret},
		{Name: "use_secret", Group: "C",
			Description: "Deliver a one-use reference to the exact destination approved in this chat. Returns status only. Never include a credential in arguments.",
			Schema:      `{"type":"object","additionalProperties":false,"required":["secretRef"],"properties":{"secretRef":{"type":"string","maxLength":64}}}`,
			Run:         useSecret},
	}
}

// The desktop holds the value. Neither the tool arguments nor the reply has
// a place for it. A new MCP grant (including a provider switch) changes scope.
func secretScope(c *Call) string {
	key, _ := json.Marshal([]any{c.Grant.fingerprint, c.Grant.Terminal, c.Caller.ID, c.Caller.Provider, c.Caller.ProviderSessionID, c.Caller.Resets, c.Caller.Model, c.Caller.Access})
	return hash(string(key))
}

func safeText(s string, limit int) bool {
	return strings.TrimSpace(s) != "" && len([]rune(s)) <= limit && strings.IndexFunc(s, func(r rune) bool { return !unicode.IsPrint(r) }) < 0
}

func requestSecret(ctx context.Context, c *Call) (any, error) {
	var p struct {
		Label   string   `json:"label"`
		Reason  string   `json:"reason"`
		Field   string   `json:"fieldRef,omitempty"`
		Command []string `json:"command,omitempty"`
	}
	dec := json.NewDecoder(bytes.NewReader(c.Args))
	dec.DisallowUnknownFields()
	if len(c.Args) > 4096 || dec.Decode(&p) != nil || !safeText(p.Label, 60) || !safeText(p.Reason, 180) || (len(p.Command) == 0) == (p.Field == "") {
		return nil, fail(orch.CodeInvalid, "Give a label, reason and exactly one destination. Never send a value.")
	}
	if len(p.Command) > 0 {
		if c.Caller.Access != "full" {
			return nil, fail(orch.CodeForbidden, "A local program requires a Full access chat")
		}
		if !validCommand(p.Command) {
			return nil, fail(orch.CodeInvalid, "Use a short absolute executable path and literal arguments")
		}
	} else if !safeText(p.Field, 64) {
		return nil, fail(orch.CodeInvalid, "Use a browser snapshot field reference")
	}
	ref := "zs_" + rand.Text()
	args, _ := json.Marshal(map[string]any{"scope": secretScope(c), "secretRef": ref, "label": p.Label, "reason": p.Reason, "fieldRef": p.Field, "command": p.Command})
	if err := privateCall(ctx, c, "request_secret", args); err != nil {
		return nil, err
	}
	return map[string]any{"secretRef": ref, "expiresInSeconds": 60}, nil
}

func validCommand(argv []string) bool {
	if len(argv) == 0 || len(argv) > 12 || !filepath.IsAbs(argv[0]) || strings.HasPrefix(argv[0], `\\`) || strings.HasPrefix(argv[0], "//") {
		return false
	}
	for _, s := range argv {
		if !safeText(s, 220) {
			return false
		}
	}
	raw, _ := json.Marshal(argv)
	return len(raw) <= 240
}

func useSecret(ctx context.Context, c *Call) (any, error) {
	var p struct {
		Ref string `json:"secretRef"`
	}
	dec := json.NewDecoder(bytes.NewReader(c.Args))
	dec.DisallowUnknownFields()
	if len(c.Args) > 128 || dec.Decode(&p) != nil || len(p.Ref) < 29 || len(p.Ref) > 64 || !strings.HasPrefix(p.Ref, "zs_") || strings.TrimLeft(p.Ref[3:], "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567") != "" {
		return nil, fail(orch.CodeInvalid, "Expected a one-use secretRef from this chat")
	}
	args, _ := json.Marshal(map[string]string{"scope": secretScope(c), "secretRef": p.Ref})
	if err := privateCall(ctx, c, "use_secret", args); err != nil {
		return nil, err
	}
	return map[string]bool{"delivered": true}, nil
}

func privateCall(ctx context.Context, c *Call, tool string, args []byte) error {
	if c.Browser == nil || c.Caller.ID == "" || c.Caller.Status == "closed" || c.Grant.fingerprint == "" {
		return fail(orch.CodeUnavailable, "Open this chat on the local Zoes desktop")
	}
	result, err := c.Browser.Call(ctx, c.Caller.ID, tool, args)
	var status struct {
		OK bool `json:"ok"`
	}
	if err != nil || json.Unmarshal(result, &status) != nil || !status.OK {
		return fail(orch.CodeUnavailable, "Private request canceled, expired or unavailable. Check the local Zoes chat. Never ask for a credential in chat text.")
	}
	return nil
}
