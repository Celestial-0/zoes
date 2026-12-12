package mcp

import (
	"context"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"pocketd/internal/bots"
	"pocketd/internal/botstore"
	"pocketd/internal/orch"
	"pocketd/internal/proto"
	"pocketd/internal/timeline"
)

func init() { botToolLists = append(botToolLists, cardTools) }

func cardTools() []Tool {
	return []Tool{{Name: "send_file", Group: "bots",
		Description: "Bots only, from your Home chat. Give your owner a file, such as a report, an export or a screenshot, up to 8 MB. " +
			"It shows as a card in this chat that they can open or save.",
		Schema: `{"type":"object","required":["path"],"properties":{"path":{"type":"string","description":"The file, absolute or relative to your folder."}}}`,
		Run:    sendFile}, {Name: "request_connector", Group: "bots",
		Description: "Bots only, from your Home chat. Ask your owner for a connector your job needs, such as Jira or Slack. " +
			"It shows a card in this chat; the owner adds the connector, with any secret. You can't add one yourself, and you never ask for a secret.",
		Schema: `{"type":"object","required":["name","reason"],"properties":{"name":{"type":"string","description":"A short name for the connector: letters, digits, - and _."},"reason":{"type":"string","description":"What you would use it for, in a sentence."}}}`,
		Run:    requestConnector}}
}

// homeBot is the calling bot, when the call comes from its Home chat, where the owner reads its cards.
func homeBot(c *Call) (*botstore.Store, string, error) {
	s, err := botStore(c)
	if err != nil {
		return nil, "", err
	}
	bot, err := callerBot(c)
	if err != nil {
		return nil, "", err
	}
	if run := c.Host.Engine().Bots(c.Caller.ID, "").Caller; run.Kind != botstore.KindChat {
		return nil, "", fail(orch.CodeForbidden, "Call this from your Home chat; say what you need in your reply instead")
	}
	return s, bot, nil
}

func requestConnector(_ context.Context, c *Call) (any, error) {
	var p proto.ConnectorRequest
	if err := c.args(&p); err != nil {
		return nil, err
	}
	if p.Reason = strings.TrimSpace(p.Reason); p.Reason == "" || !botstore.ConnectorName(p.Name) {
		return nil, fail(orch.CodeInvalid, "Give a name (letters, digits, - and _) and the reason you need it")
	}
	s, bot, err := homeBot(c)
	if err != nil {
		return nil, err
	}
	have, err := s.Connectors(bot)
	if err != nil {
		return nil, err
	}
	if slices.ContainsFunc(have, func(x botstore.Connector) bool { return x.Name == p.Name }) {
		return map[string]any{"status": "added", "next": "You already have this connector."}, nil
	}
	if err := c.Host.Record(c.Caller.ID, timeline.Event{Kind: "connector_request", ConnectorRequest: &p}); err != nil {
		return nil, err
	}
	return map[string]any{"status": "asked", "next": "The owner sees the request. Say what you do meanwhile."}, nil
}

func sendFile(_ context.Context, c *Call) (any, error) {
	var p struct {
		Path string `json:"path"`
	}
	if err := c.args(&p); err != nil {
		return nil, err
	}
	s, bot, err := homeBot(c)
	if err != nil {
		return nil, err
	}
	groups, err := s.GroupsOf(bot)
	if err != nil {
		return nil, err
	}
	own := []string{s.Dir(bot)}
	for _, g := range groups {
		own = append(own, botstore.GroupDir(s.State(), g))
	}
	path, err := bots.MaySend(*c.Host.Engine().Bots(c.Caller.ID, "").Caller, s.State(), own, c.Caller.Cwd, p.Path)
	if err != nil {
		return nil, fail(orch.CodeForbidden, err.Error())
	}
	data, err := readUpTo(path, proto.MaxSentFile)
	if err != nil {
		return nil, fail(orch.CodeInvalid, err.Error())
	}
	name := filepath.Base(path)
	id, err := s.KeepFile(bot, name, data)
	if err != nil {
		return nil, err
	}
	card := &proto.SentFile{BotID: bot, FileID: id, Name: name, Size: int64(len(data))}
	if err := c.Host.Record(c.Caller.ID, timeline.Event{Kind: "file", File: card}); err != nil {
		return nil, err
	}
	return map[string]any{"sent": name, "size": card.Size}, nil
}

func readUpTo(path string, max int) ([]byte, error) {
	// Before opening: a pipe would hold the open until somebody writes to it.
	if info, err := os.Stat(path); err != nil || !info.Mode().IsRegular() {
		return nil, errors.New("Send a regular file")
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	data, err := io.ReadAll(io.LimitReader(f, int64(max)+1))
	if err == nil && len(data) > max {
		err = fmt.Errorf("A file you send holds at most %d MB", max>>20)
	}
	return data, err
}
