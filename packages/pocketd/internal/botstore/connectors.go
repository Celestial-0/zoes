package botstore

import (
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"net/netip"
	"net/url"
	"regexp"
	"slices"
	"strings"
)

// Connector is one MCP server a bot runs with (decision 25): its key in mcpServers and its entry. The entry holds
// {{secret:KEY}} where a secret goes, never the secret: secrets stay in pocketd's secret store under SecretItem.
type Connector struct {
	Name   string
	Config json.RawMessage
}

var (
	connectorName = regexp.MustCompile(`^[A-Za-z0-9_-]{1,64}$`)
	secretMarker  = regexp.MustCompile(`\{\{secret:([A-Za-z0-9_.-]{1,64})\}\}`)
	// reservedConnectors are pocketd's own servers, which every chat gets from orchhost.
	reservedConnectors = []string{"zoes", "zoes-direct", "anywhere", "anywhere-direct"}
	// connectorKeys are the parts of an mcpServers entry a connector may set.
	connectorKeys = []string{"type", "command", "args", "env", "url", "headers"}
)

// ConnectorName says whether name can name a connector.
func ConnectorName(name string) bool {
	return connectorName.MatchString(name) && !slices.Contains(reservedConnectors, strings.ToLower(name))
}

// SecretItem is the secret store's name for key of bot's connector.
func SecretItem(botID, connector, key string) string {
	return "connector/" + botID + "/" + connector + "/" + key
}

// SecretKeys are the secret keys config names, sorted, each once.
func SecretKeys(config json.RawMessage) []string {
	var keys []string
	var e ConnectorConfig
	if json.Unmarshal(config, &e) != nil {
		return nil
	}
	for _, m := range []map[string]string{e.Env, e.Headers} {
		for _, v := range m {
			for _, found := range secretMarker.FindAllStringSubmatch(v, -1) {
				if !slices.Contains(keys, found[1]) {
					keys = append(keys, found[1])
				}
			}
		}
	}
	slices.Sort(keys)
	return keys
}

// ConnectorConfig is a connector's config as the launch writes it.
type ConnectorConfig struct {
	Type    string            `json:"type,omitempty"`
	Command string            `json:"command,omitempty"`
	Args    []string          `json:"args,omitempty"`
	Env     map[string]string `json:"env,omitempty"`
	URL     string            `json:"url,omitempty"`
	Headers map[string]string `json:"headers,omitempty"`
}

// CheckConnector refuses a connector launch could not run, one named as pocketd's own server, and one whose secret
// would land in argv or a URL, where ps and logs show it.
func CheckConnector(c Connector) error {
	if !ConnectorName(c.Name) {
		return fmt.Errorf("%q can't name a connector: use letters, digits, - and _, and not anywhere", c.Name)
	}
	var raw map[string]json.RawMessage
	if err := json.Unmarshal(c.Config, &raw); err != nil || raw == nil {
		return fmt.Errorf("%s: a connector's config is one MCP server entry, a JSON object", c.Name)
	}
	for k := range raw {
		if !slices.Contains(connectorKeys, k) {
			return fmt.Errorf("%s: a connector's config can't set %q", c.Name, k)
		}
	}
	var e ConnectorConfig
	if err := json.Unmarshal(c.Config, &e); err != nil {
		return fmt.Errorf("%s: %w", c.Name, err)
	}
	switch e.Type {
	case "", "stdio":
		if e.Command == "" || e.URL != "" || e.Headers != nil {
			return fmt.Errorf("%s: a stdio server needs a command, and no url or headers", c.Name)
		}
	case "http", "sse":
		if !strings.HasPrefix(e.URL, "https://") && !strings.HasPrefix(e.URL, "http://") || e.Command != "" || e.Args != nil {
			return fmt.Errorf("%s: an %s server needs an http(s) url, and no command", c.Name, e.Type)
		}
	default:
		return fmt.Errorf("%s: a connector's type is stdio, http or sse", c.Name)
	}
	if e.Type != "" && e.Type != "stdio" && hasSecret(e.Headers) {
		if u, err := url.Parse(e.URL); err != nil || u.Scheme != "https" && !isLoopback(u.Hostname()) {
			return fmt.Errorf("%s: a secret in headers is sent only to an https url, or one on this computer", c.Name)
		}
	}
	shows := append([]string{e.Command, e.URL}, e.Args...)
	for _, s := range shows {
		if strings.Contains(s, "{{secret:") {
			return fmt.Errorf("%s: a secret goes in env or headers only: a command, its args and a url show in ps and logs", c.Name)
		}
	}
	for _, m := range []map[string]string{e.Env, e.Headers} {
		for _, v := range m {
			if strings.Count(v, "{{secret:") != len(secretMarker.FindAllString(v, -1)) {
				return fmt.Errorf("%s: a secret is written {{secret:KEY}}, KEY in letters, digits, ., - and _", c.Name)
			}
		}
	}
	return nil
}

func hasSecret(m map[string]string) bool {
	for _, v := range m {
		if secretMarker.MatchString(v) {
			return true
		}
	}
	return false
}

func isLoopback(host string) bool {
	if host == "localhost" {
		return true
	}
	ip, err := netip.ParseAddr(host)
	return err == nil && ip.IsLoopback()
}

// Connectors are botID's servers in their order.
func (s *Store) Connectors(botID string) ([]Connector, error) {
	rows, err := s.db.Query(`SELECT name, config FROM bot_connectors WHERE bot_id = ? ORDER BY position, name`, botID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []Connector{}
	for rows.Next() {
		var c Connector
		var config string
		if err := rows.Scan(&c.Name, &config); err != nil {
			return nil, err
		}
		c.Config = json.RawMessage(config)
		out = append(out, c)
	}
	return out, rows.Err()
}

// ConnectorNames are every bot's connector names in their order, by bot id; a bot with none is absent.
func (s *Store) ConnectorNames() (map[string][]string, error) {
	rows, err := s.db.Query(`SELECT bot_id, name FROM bot_connectors ORDER BY bot_id, position, name`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := map[string][]string{}
	for rows.Next() {
		var bot, name string
		if err := rows.Scan(&bot, &name); err != nil {
			return nil, err
		}
		out[bot] = append(out[bot], name)
	}
	return out, rows.Err()
}

// SetConnector adds c to botID's servers, or replaces the config of the one with its name in its place.
func (s *Store) SetConnector(botID string, c Connector) error {
	if err := CheckConnector(c); err != nil {
		return err
	}
	return s.change(func() error {
		return s.inTx(func(tx *sql.Tx) error {
			var n, same int
			err := tx.QueryRow(`SELECT (SELECT COUNT(*) FROM bot_connectors WHERE bot_id = ?1),
				(SELECT COUNT(*) FROM bot_connectors WHERE bot_id = ?1 AND name = ?2)
				FROM bots WHERE id = ?1`, botID, c.Name).Scan(&n, &same)
			if errors.Is(err, sql.ErrNoRows) {
				return ErrUnknown
			}
			if err != nil {
				return err
			}
			if same == 0 && n >= maxConnectors {
				return fmt.Errorf("a bot has at most %d connectors", maxConnectors)
			}
			_, err = tx.Exec(`INSERT INTO bot_connectors (bot_id, name, config, position)
				VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position) + 1, 0) FROM bot_connectors WHERE bot_id = ?1))
				ON CONFLICT (bot_id, name) DO UPDATE SET config = excluded.config`, botID, c.Name, string(c.Config))
			return err
		})
	})
}

// DeleteConnector removes botID's server named name; its secrets are the caller's to delete (SecretKeys).
func (s *Store) DeleteConnector(botID, name string) error {
	return s.change(func() error {
		res, err := s.db.Exec(`DELETE FROM bot_connectors WHERE bot_id = ? AND name = ?`, botID, name)
		if err != nil {
			return err
		}
		if n, _ := res.RowsAffected(); n == 0 {
			return ErrUnknown
		}
		return nil
	})
}

// RenderConnectors are botID's connectors as mcpServers entries with every secret filled from secret (called with
// SecretItem's name). A connector whose secret secret can't give is left out and named in skipped: a server that
// starts without its sign-in only fails later, in the bot's chat.
func RenderConnectors(botID string, cs []Connector, secret func(item string) (string, error)) (servers map[string]ConnectorConfig, skipped []string) {
	servers = map[string]ConnectorConfig{}
	for _, c := range cs {
		var e ConnectorConfig
		if CheckConnector(c) != nil || json.Unmarshal(c.Config, &e) != nil {
			skipped = append(skipped, c.Name)
			continue
		}
		ok := true
		fill := func(m map[string]string) {
			for k, v := range m {
				m[k] = secretMarker.ReplaceAllStringFunc(v, func(mark string) string {
					got, err := secret(SecretItem(botID, c.Name, secretMarker.FindStringSubmatch(mark)[1]))
					if err != nil {
						ok = false
					}
					return got
				})
			}
		}
		fill(e.Env)
		fill(e.Headers)
		if !ok {
			skipped = append(skipped, c.Name)
			continue
		}
		servers[c.Name] = e
	}
	return servers, skipped
}
