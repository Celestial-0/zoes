# Host web preview: a host's dev server in this desktop's browser

A project lives on a host (say a Mac) and the desktop runs on Linux. A dev server started in one of the host's Terminals listens on its `localhost:5173`. Clicking that port in the Ports panel opens it in an in-app tab. The page loads at `http://localhost:5173` as if it ran here: absolute asset paths, HMR websockets, cookies and Origin checks work unchanged, because only the network layer moves.

## How

```
CEF tab (host profile) ─socks5─▶ pocketd here: SOCKS listener for host H (loopback only, this user only)
   ─new conn on H's forwarded socket (a new SSH channel)─▶ pocketd on H: {"op":"port.dial","port":5173} → ok → raw bytes ⇄ 127.0.0.1:5173
```

- The tab uses a CEF request context of its own for host H. It has its own cookie store, and its proxy sends only loopback traffic (`bypass_list: "*,<-loopback>"`) to pocketd's SOCKS listener for H. All other traffic goes direct.
- For each SOCKS CONNECT, pocketd here opens a connection to H's forwarded socket (`hosts.Paths.Socket(id)`). That connection is a new channel on the ssh the link supervisor already runs, so there is no new handshake. It sends `port.dial`, then pipes bytes both ways.
- H's pocketd checks the request and dials its own loopback.

## What exists

- **Per-host port lists:**
  - pocketd's `ports` Monitor scans the servers under each Terminal.
  - Every host's list already reaches the desktop as `agents.ports[host_id]` (`agents/src/agents.rs:128`).
  - The Ports panel reads only `""`, this machine (`pocket/src/side_panel/ports.rs:128`), and hardcodes `http://localhost:{port}`.
- **Transport:**
  - Every host link, Direct and Boat included, is one long-lived `ssh` that forwards the host's pocketd socket to `~/.zoes/hosts/<id>.sock` (`hosts/link.go:216`).
  - Windows hosts forward the owner TCP port instead and need an `auth` token first.
- **Host op server:** `ops.Server` reads line-delimited JSON (`ops/ops.go`).
  - A peer reached through the forwarded socket classifies as the owner, because sshd runs outside every Terminal.
  - A process inside a Terminal is `PTY`, with `Observe` only.
  - Ops missing from `peer.Needs` are refused.
- **In-app browser on Linux:**
  - CEF 158, drawn offscreen.
  - It runs one global profile (`web/src/page/chromium/engine.rs:193`).
  - `open()` passes no request context (`web/src/page/chromium.rs:137`).
  - `cef` exposes `request_context_create_context` and `set_preference`.

## Security model

Who can open a tunnel, and to what:

| Gate | Where | Rule |
|---|---|---|
| Op scope | host pocketd, `peer.Needs` | `"ops:port.dial": Own`. Processes in the host's Terminals (`PTY`) and MCP tokens are refused. |
| Target host | host pocketd | The message carries a port only. pocketd dials `127.0.0.1`, then `::1`, never a name or another address. |
| Target port | host pocketd | **Only ports a process of pocketd's own user listens on** (`ports.Monitor.Dialable`), in a Terminal or not, so a server started through `systemd-run`, `setsid` or another login previews too. Each dial scans again, and is refused when the scan fails. Everything else gets `port_unknown`. Other users' services (a system Postgres, Redis run as `redis`) are unreachable. When a Terminal's server holds the port, only it is dialled, so another program of the user on the same number (AirPlay on 5000) can't shadow it. A pocketd running as root keeps to servers under Terminals. Stopping a server (`port.stop`) still keeps to servers under Terminals. |
| pocketd's own ports | host pocketd | Always refused, even if listed: the phones port (`reach`), `ownerListen`, and the owner TCP port. These are taken from the live listeners, not from config defaults. |
| SOCKS listener | pocketd here | Binds `127.0.0.1:0` only. One listener per online host whose pocketd has `port.tunnel.v1`. |
| Local user | pocketd here | Each accepted conn's peer is looked up in `/proc/net/tcp{,6}`, or on macOS among the sockets this user's processes hold. It must be ours, or the conn is closed before any SOCKS byte is read. |
| SOCKS request | pocketd here | CONNECT only. The target must be `localhost`, `*.localhost`, `127.0.0.0/8` or `::1`. BIND, UDP and other hosts are refused. Only the port goes into `port.dial`. |
| Lifetime | pocketd here | When H's link drops, the listener and all of its tunnels close. A new listener gets a new port, and the desktop gets the new port or none. |
| Limits | host pocketd | 5s dial timeout. At most 64 concurrent tunnels per connection source; new ones are refused past that. |

Accepted, stated plainly:

- **Same-user processes on this machine can use the listener.** That is parity with today: such a process can already open `~/.zoes/hosts/<id>.sock` and act as the owner on H. Tightening that socket is a separate issue.
- **Any page in the host profile can reach H's listed dev ports.** That includes an outside site the tab navigated to. This is what a browser on H itself could do, limited further to this user's own listeners.

The desktop must fail closed:

- A host tab is never created on the global context.
- If the request context or its proxy preference can't be set, the tab shows an error and loads nothing. Otherwise it would load this machine's `localhost:5173` with H's cookies.
- Popups and `window.open` from a host tab inherit its `Reach`.
- When H's port is gone, the context's proxy is set to a dead endpoint (`socks5://127.0.0.1:1`) until a new one arrives, so a reused local port never gets H's traffic.

## Plan

Each wire change gets Go goldens, `packages/protocol` schemas and ZoesKit decoding (CLAUDE.md).

- [ ] 0. **CEF spike (throwaway branch, no merge).** With `ssh -D 1080 <mac>` by hand, patch `chromium.rs` to create a request context under `root_cache_path/hosts/spike` and set `proxy` = `{mode: "fixed_servers", server: "socks5://127.0.0.1:1080", bypass_list: "*,<-loopback>"}`, then open the Mac's Vite app. Confirm:
  - (a) CEF 158 accepts `proxy` on a non-global context, and it applies before the first navigation;
  - (b) `localhost` and `127.0.0.1` go through the proxy with this bypass list;
  - (c) HMR reloads on edit;
  - (d) popups open on the same context.

  **Everything below assumes the spike passes.** If (a) or (b) fails, stop and redesign.

### pocketd, host side

- [ ] 1. **`port.dial` op** in `ops.handle`.
  - Add `"ops:port.dial": Own` to `peer.Needs`.
  - Request: `{"op":"port.dial","id","port"}`. Reply `{"ev":"ok"}`, or an error with `port_unknown` / `port_refused` / `port_busy` (tunnel cap).
  - After `ok` the conn is a raw pipe to the dialled socket.
  - The client sends nothing after the request until `ok`. The server still prepends `dec.Buffered()`, so `Conn` must keep its `bufio.Reader` to hand both over.
  - Half-close each direction on EOF. Close both when either side errors.
- [ ] 2. **Port gate.**
  - `ops.Server` gets the `ports.Monitor` (wired in `serve.go` next to `ws.Ports`) and a `Own func() []int` that returns the ports of pocketd's live listeners.
  - A port is allowed when it is in `Monitor.Dialable()`, a new scan of this user's listeners but pocketd's own, and is not in `Own()`.
- [ ] 3. **Cap** `port.tunnel.v1` in `ops.HostCaps`.
- [ ] 4. **Tests:**
  - an owner dials a listed port and bytes round-trip, including bytes sent right after `ok`;
  - a PTY peer is refused;
  - an unlisted port is refused;
  - pocketd's own port is refused even when listed;
  - `::1` fallback;
  - the tunnel cap;
  - a closed upstream closes the conn.

### pocketd, viewer side

- [ ] 5. **`internal/preview` package, Linux and macOS** (`preview.go`, with the owner check per OS in `owner_*.go`; Windows starts nothing).
  - `Serve(ctx, dial func() (net.Conn, error)) (port int, err error)` runs one SOCKS5 listener for one host.
  - It does no-auth negotiation, CONNECT only, with the loopback target check from the table.
  - On Linux it does the uid check through a new `/proc/net/tcp{,6}` reader, on macOS through libproc. `ports/procfs.go` parses listeners without uids, so this is new code with its own tests over fixture files.
- [ ] 6. **Hook into the link supervisor.**
  - On `StateOnline`, if the host's status lists `port.tunnel.v1`, start `preview.Serve`. Its `dial` opens `Paths.Socket(id)` and, on Windows hosts, sends `auth` with the owner token first.
  - Stop it when the link leaves `online`.
- [ ] 7. **Wire field:**
  - `proto.Host` gets `Preview int `json:"preview,omitempty"``, the local SOCKS port, set only while online.
  - Update `host.list` / `host.update` goldens, `protocol/src/hosts.ts`, and the ZoesKit `Host` decoding (ignored on iOS).
- [ ] 8. **Tests:**
  - CONNECT to `localhost:N` reaches a fake host's `port.dial`;
  - non-loopback, BIND and UDP are refused;
  - a conn from another uid is closed (fixture-driven);
  - the listener closes when the link drops.

### Desktop

- [ ] 9. **`agents`:** `Host.preview: Option<u16>` from the wire field.
- [ ] 10. **`web`:**
  - A host's reach: `pub struct Reach { pub host: String, pub socks: Option<u16> }`, and `Page::new(url, parent, reach: Option<&Reach>, sink)`.
  - In Chromium, `engine` keeps `HashMap<String, RequestContext>`, with each `cache_path` under `root_cache_path/hosts/<id>`.
  - The proxy preference is set and confirmed before `browser_host_create_browser_sync`, with an error instead of a tab on failure.
  - `web::set_reach(host, socks)` re-points a live context: a dead endpoint when the port is `None`.
  - New browsers opened from a host page (`on_before_popup`) get the same context.
  - On Windows, and on macOS without the `cef` feature, `reach` is unsupported: `Page::new` returns an error for `Some(reach)`.
  - Test that one context belongs to each host and that a `None` port maps to the dead endpoint (plain functions, no CEF).
- [ ] 11. **`pocket`, Ports panel:**
  - `side_ports_shown` reads `agents.ports[host]`, with `host = handoff::machine_of(project)`.
  - A host row opens a tab with a `Reach`.
  - `0.0.0.0` becomes `localhost` in the URL.
  - If the host has no `preview` port, the row explains why and doesn't open: "Update Zoes on {host} to open its pages here", or "{host} is offline".
  - On a desktop where `web` can't reach hosts, the row does the same.
- [ ] 12. **`pocket`, browser tab:**
  - `Browser` gets `reach: Option<web::Reach>`.
  - `open_port` matches an open tab on host *and* URL.
  - The tab label shows the host name.
  - `web::set_reach` runs when a host's `preview` changes.
- [ ] 13. **Verify end to end** with `verify-anywhere` against a fake pocketd for the panel and tab states. Then on a real Linux desktop linked to a real Mac:
  - `pnpm dev` on the Mac in a Terminal; open the port from Linux;
  - edit a file and see HMR;
  - confirm `curl --socks5-hostname 127.0.0.1:<P> localhost:6379` is refused when Redis runs as another user;
  - confirm another Linux user can't connect to `<P>`.

## Not in this plan

- **macOS builds without Chromium, and Windows, as the viewer.** A macOS build with the `cef` feature opens a host's ports (`2026-12-14-chromium-on-macos.md`).
- **Opening a host's port in the system browser** (a same-port local forward).
- **Tightening who may open `~/.zoes/hosts/<id>.sock`** locally (see Security model).
