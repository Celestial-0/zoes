package proto

// CapSim gates sim.open: this machine streams its devices and simulators to a page pocketd serves.
const CapSim = "sim.v1"

var simVerbs = map[string]verbDecoder{
	"sim.open": func(fields, *ClientMessage) bool { return true },
}

// SimOpened answers sim.open with the page that shows and drives the Simulator. Its URL carries the token the page's
// requests need, so it is only for the peer that asked.
type SimOpened struct {
	Type string `json:"type"`
	ID   string `json:"id"`
	URL  string `json:"url"`
}

func NewSimOpened(id, url string) SimOpened { return SimOpened{"sim.opened", id, url} }
