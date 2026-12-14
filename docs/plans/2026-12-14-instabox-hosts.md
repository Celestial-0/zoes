# Instabox sandboxes as Zoes hosts

Goal: InstaADE (github.com/InsForge/instaADE) can offer Zoes as an ADE. One click there makes an instabox sandbox a Zoes host: it shows in the sidebar, runs sessions, and sleeps only when no session works.

This plan is the Zoes side. The InstaADE side (`src-tauri/src/ade/zoes.rs`, a fork and a PR to them) comes after it.

## What a real sandbox showed

Tried on a free instabox sandbox (Debian 13, x86_64), from this Mac, 2026-12-14:

- SSH goes through a gateway, `ssh -p 2222 <token>@ssh.instabox.sh`. The token is the user name: no key, no password. `sudo -n` works, systemd user services run, linger is on.
- **The gateway refuses unix socket forwarding**: `channel 1: open failed: unknown channel type: channel type not supported: direct-streamlocal@openssh.com`. ssh stays up and closes each forwarded connection, so the link reads as `not_running`. TCP forwarding (`-L port:127.0.0.1:port`) works.
- pocketd 0.1.92 (`pocketd-linux-amd64` from the release) installs and runs as a user service. `zoes session list --json` answers in about 10 ms.
- `pocketd config set ownerListen 127.0.0.1:4519` then `pocketd upgrade` opens the owner port in place. A working session and its agent process survive it. `pocketd pair --json` then mints an owner token. Over a TCP forward, `hello` with that `ownerToken` gets `hello.ok` and `project.list`.
- An activity probe in `/usr/local/lib/instabox/activity.d/zoes` that reads `zoes session list --json` says busy while a session is `working` and idle otherwise. A session's `updatedAt` moves only when its status changes, so a long turn keeps its start time.

## Decisions

- **Reach the sandbox over SSH, through pocketd's owner TCP port.** Nothing of pocketd goes on the internet: the port listens on the sandbox's loopback, and reaching it takes the SSH token, then the owner token. Not a published port (T3 Code's way: one auth layer, open to anyone with the URL), not a relay (Paradev's way: needs an account service Zoes doesn't run for this).
- **Fall back, don't configure.** A Linux or Mac host whose ssh refuses the socket forward switches to the owner port by itself. No setting, no new host kind, nothing new in the UI.
- **The owner token file is the marker.** `Manager.Endpoint` already hands the token in `<id>.token` to every client (pocketd's mirror, ops, the desktop), whatever the host runs. A host that isn't Windows and has that file is reached over TCP. No schema change; `endUnpaired` removes the file and the next connect pairs again.
- **Turn the owner port on only for a host that refused the socket**, never in `bootstrap.sh` for every Linux host.
- **`zoes host add` takes an ssh alias**, which InstaADE writes in `~/.ssh/config` with the background token and keeps fresh when the token renews. An address would put the token in `pocketd.db` and leave it stale after 30 days.
- **The deep link is `zoes://host/<id>`**: the release app already registers `zoes` (`scripts/release-mac.sh`), dev builds `zoes-dev`. No code handles an opened URL yet.

## Work

### 1. TCP fallback (pocketd, `internal/hosts`)

- `ssh.go`: `refusesSocketForward(stderr)`, true for `direct-streamlocal` in ssh's stderr.
- `owner.go`: `unixPairCommand(dir, name)`, run under `sh -c` (the login shell may be fish): `pocketd pair --json --name <name>`, and when that fails, `config set ownerListen 127.0.0.1:<DefaultOwnerPort>`, `upgrade`, `pair` again. `pair` takes the command, so Windows keeps `pairCommand`.
- `link.go` `connect`: a non-Windows host with a valid token file forwards TCP to the token's port with the plain `tunnelCommand` and no heartbeat. After the tunnel ends, a non-Windows unpaired host whose watch said `not_running` and whose ssh stderr refuses the socket forward pairs with `unixPairCommand` and returns `endRetry`, so the next connect goes over TCP at once.
- Tests: the refusal is told from other stderr; the pair command, run by `sh` against a fake `pocketd`, turns the port on and upgrades only when `pair` fails, and quotes the name.
- Proof: add `zoes-probe` in the app (address `ssh.instabox.sh`, port 2222, user = token). It comes online, Explorer and git work, and a session runs there.

### 2. `zoes host add` (pocketd CLI)

`zoes host add <alias> [--name <name>] [--json]` speaks the WebSocket protocol over pocketd's socket with `hosts.v1`, like `zoes session …`:

1. `host.add` with `{"kind":"alias","name":<alias>}`.
2. `host.install` for the new id, as the desktop does after an add. It reuses a running pocketd.
3. Waits for `host.progress` to end, then for the host's link to be `online`, up to 3 minutes. Fails on an install error or a `failed` link, with its failure.
4. Prints the host (`id`, `name`, `link`) as JSON with `--json`, else its id.

An alias already added answers its existing host instead of failing, so InstaADE can call it on every Install.

Tests: the wait (`hostAdd.see`) and the alias lookup, over plain messages, beside the CLI in `cmd/pocketd`.

### 3. `zoes://host/<id>` (desktop)

- `main.rs`: `on_open_urls` on the application. A `zoes://host/<id>` (or `zoes-dev://`) activates the app and asks the window's `Desktop` to show that host.
- Showing a host: open Machines (`show_hosts`) with the host flashed as a new one is (`fleet.added`). An unknown id only activates the app.
- The link's parsing is a free function with a test (`host_link("zoes://host/a2") == Some("a2")`).

## Out of scope

- Waking a sleeping sandbox from Zoes. A background token doesn't wake it; InstaADE's **Open in Zoes** wakes it first. Zoes calling instabox's API, as it calls Boat's, can come later.
- The probe and InstaADE's module: they ship in InstaADE (`src-tauri/assets/zoes-probe`).
