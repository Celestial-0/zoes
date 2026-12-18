package wsserver

import (
	"context"
	"encoding/json"
	"net"
	"net/http"
	"slices"

	"github.com/coder/websocket"
	"pocketd/internal/browser"
	"pocketd/internal/peer"
	"pocketd/internal/proto"
)

// Linux and macOS identify the owner by PID. The Windows desktop
// authenticates with its owner token over a local AF_UNIX socket.
func browserOwner(who peer.Principal, ctx context.Context) bool {
	if who.Kind != peer.Owner {
		return false
	}
	if who.Pid > 0 {
		return true
	}
	addr, ok := ctx.Value(http.LocalAddrContextKey).(net.Addr)
	return who.TokenID != "" && ok && addr.Network() == "unix"
}

func (c *conn) helloBrowser() {
	if c.s.Browser == nil || c.clientID != proto.ClientDesktop || !slices.Contains(c.caps, proto.CapBrowser) {
		if c.stopBrowser != nil {
			c.stopBrowser()
			c.stopBrowser = nil
			c.browser = nil
		}
		return
	}
	if c.browser != nil {
		return
	}
	c.browser = &browser.Desktop{Done: c.ctx.Done(), Send: func(ctx context.Context, request browser.Request) error {
		raw, err := json.Marshal(request)
		if err != nil {
			return err
		}
		return c.ws.Write(ctx, websocket.MessageText, raw)
	}}
	c.stopBrowser = c.s.Browser.Connect(c.browser)
}

func (c *conn) answerBrowser(m proto.ClientMessage) error {
	var result browser.Result
	if c.browser == nil || json.Unmarshal(m.BrowserResult, &result) != nil {
		c.send(proto.NewError(m.ID, "No desktop browser request"))
		return nil
	}
	c.s.Browser.Answer(c.browser, m.ID, result)
	c.send(proto.NewAck(m.ID))
	return nil
}
