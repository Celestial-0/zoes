package proto

const CapHostLinks = "host-links.v1"

type DirectLink struct {
	ID       string `json:"id"`
	SourceID string `json:"sourceId"`
	TargetID string `json:"targetId"`
	Enabled  bool   `json:"enabled"`
	LastUsed int64  `json:"lastUsed"`
}

type DirectLinkList struct {
	Type  string       `json:"type"`
	Links []DirectLink `json:"links"`
}

type DirectDestination struct {
	Address string `json:"address"`
	Port    int    `json:"port"`
	User    string `json:"user"`
	HostKey string `json:"hostKey"`
}

type DirectLinkConfig struct {
	SourceName  string             `json:"sourceName,omitempty"`
	TargetName  string             `json:"targetName,omitempty"`
	Action      string             `json:"action"`
	ID          string             `json:"id"`
	SourceID    string             `json:"sourceId"`
	TargetID    string             `json:"targetId"`
	PublicKey   string             `json:"publicKey,omitempty"`
	Destination *DirectDestination `json:"destination,omitempty"`
	Policy      *MachinePolicy     `json:"policy,omitempty"`
}

type DirectLinkConfigured struct {
	Type      string `json:"type"`
	ID        string `json:"id"`
	PublicKey string `json:"publicKey,omitempty"`
}

var hostLinksVerbs = map[string]verbDecoder{
	"host.links.list": func(f fields, m *ClientMessage) bool { return true },
	"host.links.set": func(f fields, m *ClientMessage) bool {
		return f.get("sourceId", &m.From) && f.get("targetId", &m.HostID) && f.get("enabled", &m.Enabled) &&
			ValidLocalID(m.From) && ValidLocalID(m.HostID) && m.From != m.HostID && len(m.From) <= 128 && len(m.HostID) <= 128
	},
	"host.links.configure": func(f fields, m *ClientMessage) bool {
		var c DirectLinkConfig
		if !f.get("config", &c) || !ValidLocalID(c.ID) || len(c.ID) > 128 || !ValidLocalID(c.SourceID) || !ValidLocalID(c.TargetID) || c.SourceID == c.TargetID {
			return false
		}
		switch c.Action {
		case "key", "accept", "connect", "revoke", "policy":
		default:
			return false
		}
		m.DirectLink = &c
		return true
	},
}
