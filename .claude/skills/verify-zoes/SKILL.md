---
name: verify-zoes
description: Drive the Zoes desktop app (pocket-desktop, Rust/GPUI) like a user and capture proof — real keystrokes and clicks against a disposable fake pocketd, with screenshots, the frames the app sent to pocketd, and the fixture repos' git state. Use to prove a desktop change works end to end (new session, chat, palette, Changes, settings, board), not just that it compiles or unit-tests pass.
---

# Verify Zoes (desktop)

The primary surface is the macOS desktop app in `packages/desktop` (binary `pocket-desktop`). It is driven through its own **capture mode** (`--capture`, `crates/pocket/src/capture.rs`) against the **fake pocketd** in `.ui-review/fixture/fixture.ts`, which serves the daemon's socket and websocket, seeds git repos and agents, and answers prompts like an agent would. Nothing touches the user's real pocketd, `~/.anywhere`, `~/.coding-pocket*`, or `$HOME`.

Not covered here: the Go daemon on its own (`packages/pocketd`, has its own e2e under `packages/pocketd/e2e`), the `zoes` CLI, and the iOS app (`packages/ios`).

Read `features/README.md` before driving; each feature file is the recipe.

## Helpers

All four are in `scripts/` and run from any directory.

| Script | Does |
|---|---|
| `scripts/doctor.sh [evidence-root]` | Read-only readiness check. Exit 1 on any `FAIL`. |
| `scripts/drive.sh [--serve] <scenario> <out-dir> <spec> …` | Build (incremental), start a fresh fixture, drive the app through each spec (a script file or `<name>=<step>,…`), write evidence to `<out-dir>`, stop what it started, delete scratch. |
| `scripts/ctl.sh <out-dir> <line> …` | Sends script lines to the app a `drive.sh --serve` run keeps open, one JSON answer each. |
| `scripts/cleanup.sh [evidence-root]` | Stops runs that `drive.sh` left alive (it was killed mid-run) and deletes their scratch dirs. Evidence stays. |

`evidence-root` defaults to `.ui-review/shots/verify` (gitignored).

## Launch

Each `drive.sh` call is one isolated launch.

```sh
S=.claude/skills/verify-zoes/scripts
OUT=.ui-review/shots/verify/new-session-$(date +%Y%m%d-%H%M%S)
$S/drive.sh sessions "$OUT" .ui-review/scenarios/new-session-typed.txt
```

To try lines one at a time without relaunching, serve. Run `drive.sh --serve` in the background; it returns when a `quit` line ends the app:

```sh
$S/drive.sh --serve sessions "$OUT" &          # optional specs run first
$S/ctl.sh "$OUT" "key cmd-n" "click #new-session-body #input-state" "type Fix the parser test"
$S/ctl.sh "$OUT" "shot typed"                  # {"ok":true,"png":…,"layout":…}
$S/ctl.sh "$OUT" quit
```

Served lines go on from where the specs left the window, or from a reset when there are none. Each answer is `{"ok":true}`, a shot's paths (`png_error` in place of `png` on Linux), or `{"ok":false,"error":…}`; `ctl.sh` exits 1 at the first that isn't ok.

What it does, in order:

1. `cargo build -q --release -p pocket --features capture` in `packages/desktop`, on half the cores (`-j`), and only one such build at a time across the machine (a `lockf`, or `flock` on Linux, on `$TMPDIR/verify-zoes-build.lock`; other runs wait). Cold build is several minutes; then seconds. Judge speed only in release.
2. Unsets `POCKETD_SOCK`: inside a Zoes terminal it points at the user's live pocketd and would win over `POCKET_HOME`.
3. Starts `bun .ui-review/fixture/fixture.ts <scenario> <scratch>` with `FIXTURE_LOG=<out>/pocketd-frames.jsonl`, and waits for its `ready` line (30s cap). The scratch dir is `$TMPDIR/verify-zoes.XXXXXX`, holding `home/code/<repo>` git repos and worktrees plus `pocket/` (socket, config, `desktop.json`).
4. Runs `HOME=<scratch>/home POCKET_HOME=<scratch>/pocket pocket-desktop --capture <out> <specs…>`. The window is off-screen and unfocused, 1440×900 points, light theme. It quits after the last screen.
5. Reads git state, then kills the fixture and deletes the scratch dir.

Ready means the app has printed a screenshot path per screen and exited 0. A non-zero exit or a missing `impl-<name>.png` means the run failed; `desktop.log` says why (an unknown step name lists every known one).

Scenarios (fixture data):

- `sessions`: five repos, `app-android` with six worktree sessions. "Fix stale terminal reveal" has 3 uncommitted files and an Allow-command prompt; a needs-you badge shows 3.
- `worktrees`: like `sessions`, with extra sessions per worktree and a merged branch.
- `chat`: one Claude session, "Refactor the transcript fold", with a full transcript.
- `agents` and `agents-chat`: all ten providers installed.
- `restored`: sessions after a pocketd restart (resumed, interrupted, failed).

Every scenario also has automations, runs, and 12 board tickets.

## Doctor

Run `scripts/doctor.sh` first, and again whenever a run misbehaves. It checks: `bun` and `cargo` exist; the fixture exists; the binary exists **and was built with `--features capture`** (a build without it can't save screenshots); the binary is newer than every crate `.rs` file (warns if stale; `drive.sh` rebuilds); `POCKETD_SOCK` (warns; `drive.sh` unsets it); and leftover live runs or scratch dirs recorded in `run.pid` files.

## Drive

A spec is a script file, one line per step (`.ui-review/scenarios/*.txt`; the full grammar heads `crates/pocket/src/capture/script.rs`), or `<name>=<step>,<step>,…`, which is a script of argument-free steps ending in `shot <name>`. Before each spec the app is **reset** (overlays closed, back to the Sessions screen, light theme), so a spec must replay its whole journey from launch; a script can `reset` midway too. Each `shot <name>` writes `impl-<name>.png` and `impl-<name>.layout.json`.

```text
# New session: the prompt typed, then sent.
fixture sessions
key cmd-n
click #new-session-body #input-state
type Fix the parser test
shot typed
key enter
wait 900
shot sent
```

`fixture` and `env VAR=value …` lines are read by `drive.sh` (the scenario must match its argument; the env reaches the fixture and the app). A bad line fails the run before the window opens.

Prove things through the **input lines**. They dispatch real GPUI input events, so the input goes through the same key bindings, focus and hit-testing a user's does. `<at>` is `<x> <y>` in window points, or `#<id>`:

| Line | Does |
|---|---|
| `key <combo>` | a GPUI keystroke: `cmd-n`, `enter`, `cmd-shift-j`, `escape` |
| `type <text>` | the rest of the line, typed one character at a time |
| `click <at>` | a left click |
| `right-click <at>` | a right click, with a frame drawn while the button is down |
| `jiggle-click <at>` | a click whose pointer moves 2pt while the button is down |
| `hand-click <at>` | a click with a frame drawn while the button is down, as a real click gets; use it for anything a press changes before the release (popovers) |
| `move <at>` | hover |
| `drop <at> <file>` / `drag <at> <file>` | a Finder drop / a held drag |
| `paste-image <png>` | the PNG pasted with Cmd+V |
| `pan <at> <dx> <dy>` / `pinch <at> <delta>` | a left-button drag / a trackpad pinch |
| `slow-pan <at> <dx> <dy>` | a left-button drag over a second of the app's own frames, held half a second, then let go; follow it with `wait 2000`. For recordings of what a drag animates; `desktop.log` gets `[slow-pan] released <unix ns>` at the release, to line an outside recorder's frames up with it |
| `scroll <at> <dx> <dy>` | a trackpad scroll of that many pixels; negative dy moves the content up |
| `wait <ms>` | lets the window settle that long; every line already settles 300ms |
| `bench` | times whole-window frames, each after a notify, and prints `[bench] p50/p90/max` to `desktop.log` (`CAPTURE_BENCH_FRAMES`, default 60); `FIXTURE_SESSIONS=n` and `FIXTURE_CHANGED=n` make the fixture big |

**Targets by id.** `#row` is the center of the topmost element painted with id `row`; `#sidebar #row` is one inside an element with id `sidebar`, at any depth. `*` in an id matches any text, for ids that hold a run's scratch path (`#aside-tree:*/fix-ota-resume`). A shot's layout file lists every element with an id, in paint order: its own `id`, its `path` of ids from the outermost, and its shown bounds in window points. Find a target there (on Linux too, where no PNG is written) rather than measuring a screenshot. A missing id fails the line. Ids made from entity numbers (`view-4294967297`, `input-4294967570`) change between runs; name the stable ids around them.

The reset does not clear everything. The New session composer keeps its draft from one spec to the next, so typing again doubles the text. When a journey types a draft, put its before and after states in **separate `drive.sh` runs** (`$OUT/before`, `$OUT/after`) or one script with a single journey. Separate runs are cheap: about 10s each once built.

Stable handles, best first:

1. **Key bindings** (`crates/pocket/src/actions.rs`): `cmd-k` palette, `cmd-n` new session, `cmd-,` settings, `cmd-shift-a` automations, `cmd-b` sidebar, `cmd-.` focus, `cmd-j` next needs-you, `cmd-t` new tab, `cmd-d` split.
2. **The palette by name**: `cmd-k`, then type a session title, project, or a `>`-prefixed action, then `enter`. Its input focuses itself.
3. **Clicks by id** (`click #new-session-body #input-state`), from the shot's layout file.
4. **Clicks by point**, where nothing there has an id: window points = screenshot pixels ÷ 2. The screenshots are 2880×1800 for 1440×900 points. Measure from a fresh screenshot of the same state, and re-measure after any layout change.

Text inputs other than the palette **need a click to take focus** before `type` lands.

The named, non-input steps in `capture.rs` (`session`, `chat`, `compose`, …) call internal methods directly. Use them only to reach a precondition the fixture can't provide, and never as the step that proves the feature.

Fixture knobs: prompt a chat with `/fixture permission|question|exit|clear|restart|stream-code|<chat/NAME>` to make the fake agent ask, quit or replay a transcript. Env: `FIXTURE_CHAT=<name>` (starting transcript), `FIXTURE_REFUSE=1`, `FIXTURE_REFUSE_STOP=1`, `FIXTURE_STOP_MS`, `FIXTURE_ECHO_MS`, `FIXTURE_CHUNKS`, `FIXTURE_SEND_NOW=1`, `FIXTURE_IDLE=1`, `FIXTURE_OBSERVE=1` (observe-only scopes). The header of `fixture.ts` documents each one.

## Evidence

`drive.sh` leaves everything in `<out-dir>`; use `.ui-review/shots/verify/<feature>-<timestamp>/`:

| File | Proves |
|---|---|
| `impl-<name>.png` | What the user saw at that `shot` (macOS; Linux writes none) |
| `impl-<name>.layout.json` | Every element with an id at that `shot`: id path, `x`, `y`, `w`, `h` in window points |
| `pocketd-frames.jsonl` | Every websocket frame the app sent to pocketd: the side effect of a send, approve, create or stop |
| `git-state.txt` | `git log -3` and `git status --short` for every fixture repo and worktree, after the app quit |
| `tree.txt` | Directories under `home/code` (worktrees created) |
| `steps.txt` | The specs, each script's text, and every `CAPTURE_*` / `FIXTURE_*` value, so the run can be replayed |
| `desktop.log` | The app's stdout/stderr |
| `link.log` | The app's own `logs/desktop.log`: link drops, reconnects, resent prompts, prompts not delivered |

Proof standards:

- Drive the user's path: key bindings, palette, clicks. Never prove a feature with a named capture step that calls an internal method.
- Capture the action *and* the result. Take one spec before the commit point (form filled, menu open) and one after it (sent, saved, opened).
- Check side effects next to pixels. A send or create must show up as its frame in `pocketd-frames.jsonl` (`agent.create`, `agent.prompt`, `permission.resolve`, `agent.interrupt`, …), with the exact text or ids. A git action must show in `git-state.txt`.
- The fake pocketd is the only mock, and it sits where production already has a process boundary: the pocketd protocol. Anything the desktop does itself (git, files, rendering) is real. The fixture never runs a real agent: it creates the worktree dir for `agent.create` but doesn't run `git worktree add`, so prove worktree creation by the request, not by `git worktree list`.
- Capture mode never writes `desktop.json` (`remember_chrome` returns early when capturing). Settings persistence across restarts can't be proved here; prove the toggle's visible state and its effect within the run.
- Read every screenshot you cite. A path printed doesn't mean the screen shows what you expect.

## Cleanup

`drive.sh` cleans up after itself on exit, Ctrl-C or failure. It kills the two pids it started (fixture, app) and deletes its scratch dir and `run.pid`. If it was killed with SIGKILL, or the session died, run:

```sh
.claude/skills/verify-zoes/scripts/cleanup.sh            # or pass the evidence root
```

It kills only pids recorded in `run.pid` that are still `fixture.ts` or `pocket-desktop`, and removes only `verify-zoes.*` scratch dirs. Never `pkill pocket-desktop` or `pkill bun`: the user's own Zoes and other agents' fixtures share those names. Evidence directories are never deleted by cleanup; delete old ones by hand when no longer needed.

## Isolation

Runs are independent. Each gets its own scratch `HOME`/`POCKET_HOME`, a random fixture port (45000–49999), and its own unix socket, so parallel runs and the user's running Zoes don't collide. Give parallel runs different `<out-dir>`s. `CAPTURE_HOLD=1` keeps the window shown and the app running after the last screen. `drive.sh` then waits forever, so don't use it with the helper; use `--serve` to keep a run open.
