package proto

// CapPorts gates ports.list and port.stop.
const CapPorts = "ports.v1"

// CapPortTunnel gates port.dial: a raw tunnel to a port the host's user listens on.
const CapPortTunnel = "port.tunnel.v1"

const (
	// CodePortUnknown: no listener the Terminals started has the pid port.stop names, or none of this user's has the port port.dial names.
	CodePortUnknown = "port_unknown"
	// CodePortRefused: port.dial named a port pocketd listens on itself.
	CodePortRefused = "port_refused"
	// CodePortBusy: port.dial found the host's tunnels at their cap.
	CodePortBusy = "port_busy"
)

var portVerbs = map[string]verbDecoder{
	"ports.list": func(fields, *ClientMessage) bool { return true },
	"port.stop": func(f fields, m *ClientMessage) bool {
		return f.integer("pid", &m.Pid, 1, maxCount)
	},
}

// Port is a TCP port a process under one of pocketd's Terminals listens on. StartedAt is in unix seconds.
type Port struct {
	Pid        int      `json:"pid"`
	Pgid       int      `json:"pgid"`
	Port       int      `json:"port"`
	Address    string   `json:"address"`
	TerminalID string   `json:"terminalId"`
	Cwd        string   `json:"cwd"`
	Argv       []string `json:"argv"`
	StartedAt  int64    `json:"startedAt"`
}

// PortList answers ports.list, and is pushed whole without an id when the ports change.
type PortList struct {
	Type  string `json:"type"`
	ID    string `json:"id,omitempty"`
	Ports []Port `json:"ports"`
}

func NewPortList(id string, ports []Port) PortList {
	if ports == nil {
		ports = []Port{}
	}
	return PortList{"ports.list", id, ports}
}

type PortStopped struct {
	Type string `json:"type"`
	ID   string `json:"id"`
	Pid  int    `json:"pid"`
}

func NewPortStopped(id string, pid int) PortStopped { return PortStopped{"port.stopped", id, pid} }
