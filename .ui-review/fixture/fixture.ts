// Recreates a design scenario for `pocket-desktop --capture`: git repos under <dir>/home, and a fake
// pocketd (unix socket + phone websocket) under <dir>/pocket. Usage: bun fixture.ts <scenario> <dir>
// The chat scenario's agent starts with the items of chat/$FIXTURE_CHAT.json (default every-tool-kind), or subagent-<rows>;
// prompting it "/fixture <name>" plays chat/<name>.json, perf-<items> (perf-1200, perf-5000), the "permission"/"question" ask,
// "exit" (the agent closes), "clear" (a new conversation, as after /clear), "restart" (pocketd restarts mid-turn), "stream-code" (a reply whose code block streams in over 4.5s)
// "browser" (3s later the agent drives the desktop's browser through a demo page for 40s, as browser_open, _snapshot and _act do;
// "browser-dark" does the same on a dark version of the page),
// or "delegate" (the agent hands three sessions to others: they appear under it, one asks "Which test runner?", one finishes, one fails, and pocketd tells the chat of each).
// FIXTURE_CHILD_ASK=1: the session that asks also asks to run a long Bash command, so its chat shows the permission card.
// FIXTURE_DELEGATE_WAKE=1: each delivery wakes the agent into a short reply, as pocketd does, and the session that asked finishes last, waking it to sum all three up.
// FIXTURE_REMOTE_ON=1 starts the chat agent with Remote Control already on in its summary.
// FIXTURE_CHECKPOINTS=1 speaks checkpoint.v1 for the chat agent: each of its prompts started a turn, kept as two real commits in its
// worktree; a preview says what going back would put back, and a rewind takes the timeline back to before the prompt.
// A prompt sent with the queue mode while the agent works waits in pocketd's queue (queue.list, queue.update, edit, cancel, reorder, send_now) and runs once the turn ends; a Stop holds it.
// Offers suggest.v1: agent.suggest answers "Commit it and open a PR.", or $FIXTURE_SUGGEST when set ("" for no guess), after $FIXTURE_SUGGEST_MS (default 0).
// FIXTURE_RETITLE=1 offers names.v1 and retitle.v1: agent.retitle names the agent's worktree "Regenerated title", or answers $FIXTURE_RETITLE_ERROR as its refusal.
// FIXTURE_NO_ORCHESTRATOR=1 leaves out the orchestrator capability, as an older pocketd does: the desktop then holds sends to a busy agent itself.
// pocketd links two SSH hosts: devbox (online, 1.4.2) and 10.0.4.12 (pocketd stopped there). Reconnecting 10.0.4.12 finds it refusing the
// user's keys; it takes the password hunter2; an install there stops at Verify. An added host comes online after 400ms.
// FIXTURE_HOST_ADD=connecting|failed leaves an added host linking for good, or refuses its keys, instead of coming online.
// FIXTURE_HOST_INSTALL=failed|final fails each install at Verify, retryably or as this Mac's app-owned pocketd that an update can't replace.
// host.edit moves a host to a new target under the same id, and it comes online after 400ms.
// FIXTURE_FAILED_ERROR=<text> is the error a failed session ends with, in place of "exit 1".
// FIXTURE_INSPECT_MS=<ms> delays each worktree.inspect reply, as git over a big tree does.
// FIXTURE_NO_AUTOMATIONS=1 sends no automations and no runs, as on a first launch.
// Voice dictation: voice.check succeeds and voice.stop answers $FIXTURE_VOICE_TEXT (default "Refactor the login handler to use OAuth"),
// voice.start after $FIXTURE_VOICE_START_MS (default 300). FIXTURE_VOICE=off fails the check as a machine without a Claude.ai login does;
// FIXTURE_VOICE=fail fails voice.start as a silent microphone does. Each voice op is logged to pocketd-frames-voice.jsonl.
// FIXTURE_FIRST_RUN=greeted (with FIXTURE_BOTS_V2): new bot Scout answered its kickoff with only a greeting. =asked: Scout
// greeted in its owner's language and asks, with AskUserQuestion, what to help with, offering what the owner's sessions show.
// FIXTURE_NO_HOSTS=1 leaves out hosts.v1, as a pocketd older than the hosts move, with devbox saved in desktop.json.
// FIXTURE_HOST_FILES=1 runs devbox's own pocketd on its socket, answering status, the file reads the host finder makes, file writes and git in its
// repositories; devbox's app-ios is a project, the twin of this Mac's, and 10.0.4.12 (retrying) holds one called api.
// With FIXTURE_HOST_FILES, devbox's git holds a clone unanswered, as one over a slow link would; FIXTURE_CLONE_DONE=1 lets it succeed.
// FIXTURE_HOST_DELAY_MS delays each of devbox's replies, as a host over a real link answers.
// FIXTURE_HOST_AGENTS=1 (with FIXTURE_HOST_FILES) also serves devbox's agent websocket, logged to pocketd-frames-devbox-ws.jsonl: a create there
// starts an agent and echoes its prompt. devbox lists no terminals, so its chat doesn't open.
// FIXTURE_HOST_LOCALS=1 (with FIXTURE_HOST_AGENTS) has devbox's pocketd keep Locals (locals.v1): it lists them and makes, renames and deletes them.
// FIXTURE_CHAT=host-images (with FIXTURE_ONE_SIDEBAR and FIXTURE_MOVE=moved) gives the session on devbox a chat whose images are only there.
// FIXTURE_HOST_WRITE_FAILS=1 refuses each file written to devbox's attachments folder.
// FIXTURE_HOST_GH=1 (with FIXTURE_HOST_FILES) gives devbox's app-ios a worktree, app-ios-login on fix/login, whose PR #42 only devbox's
// `gh` account `work` can see, and app-ios has `work` chosen; its active account, `me`, can't see acme/app-ios.
// FIXTURE_HOST_GH_LIMIT=n (with FIXTURE_HOST_GH) answers devbox's first n `gh pr view` runs (a poll makes two: the number, then the PR), then refuses each as a spent GraphQL rate limit.
// FIXTURE_SIM_URL=<page> offers sim.v1 and answers sim.open with that page, such as a `zoes-device serve` address.
// FIXTURE_HANDOFF=1 (sets FIXTURE_HOST_FILES and FIXTURE_HOST_AGENTS) makes devbox a real folder, <dir>/devbox, for handing "Fix stale terminal reveal"
// off to: app-android gets an origin that devbox has cloned, the Codex session a conversation on disk, and devbox's exec and files run for real there
// (its `codex login status` and `claude auth status` say signed in). A create there starts the agent in its worktree with a conversation of its own.
// FIXTURE_HANDOFF_SIGNED_OUT=1 signs Codex out on devbox; FIXTURE_HANDOFF_NO_CLONE=1 leaves app-android off it; FIXTURE_HANDOFF_SEND_FAILS=1 refuses the code sent there.
// FIXTURE_HANDOFF_HOSTS=1 adds two more real-folder hosts: mac-mini, with its own clone and Codex signed out, and gpu-box, without a clone.
// FIXTURE_HANDOFF_OFFLINE=<ms> drops devbox once the code is being sent, and brings it back after <ms>.
// FIXTURE_HANDOFF_WORKING=1 has the Codex session mid-turn; FIXTURE_HANDOFF_BRANCH_TAKEN=1 gives devbox's clone its own fix/restore-handoff;
// FIXTURE_HANDOFF_NO_HISTORY=1 starts the agent there without a conversation; FIXTURE_HANDOFF_CHAT=1 opens the Codex session as a chat;
// FIXTURE_HANDOFF_PROVIDER=<agent> runs it on that agent instead.
// FIXTURE_HANDOFF_WINDOWS=1 has devbox report Windows; FIXTURE_HANDOFF_OUTDATED=1 leaves fs.append and the portable ops out of its caps.
// FIXTURE_EXTRA_HOSTS=n adds n more hosts, box-1…box-n, all retrying.
// FIXTURE_BOAT=off|on speaks boat.v1 with the Boat account disconnected or connected, and lists cloud-1, a Boat machine asleep.
// boat.signin answers a URL and signs in a moment later; boat.create and host.wake come online after a moment through waking.
// FIXTURE_BOAT_DELETE=fail refuses host.remove of a Boat machine, as Boat does while it can't delete the sandbox.
// FIXTURE_MOVE_RUN=1 carries a session.move to devbox through packing, sending and opening to moved, as pocketd does: while it
// opens, devbox lists the worktree /home/dev/.zoes/worktrees/app-android/move-<id>, and once moved starts "moved" there.
// FIXTURE_MOVE_DETAIL=<output> (with FIXTURE_MOVE=failed) fails the move as an agent that exited 1 after printing <output>, or leaves it out when empty.
// FIXTURE_MOVE_REFUSE=<reason> refuses every session.move with that reason, as pocketd does when it can't find the session.
// FIXTURE_HOST_STATUS_FAILS=n refuses devbox's first n status asks, as a pocketd still starting does.
// This Mac and devbox answer `stats` with readings a second apart however fast they're asked: devbox runs hot (CPU near 90%, memory
// past 80%, /data 84% full); This Mac alone has a GPU, a battery and apps' energy. FIXTURE_STATS_OLD=1 leaves stats.v1 out of devbox's caps, as a pocketd too old to report metrics.
// FIXTURE_MACHINES=1 lists the Machines design's hosts instead: M1 and Linux online with readings, PC (Windows) connecting; This Mac
// reads as the design's M3 Pro and the account holds a1-free.
// FIXTURE_FIRST_LAUNCH=<unix seconds> saves that first launch in desktop.json; three days back makes the sidebar ask for a star.
// FIXTURE_BACKGROUND=<image path> saves it as the background image in desktop.json.
// FIXTURE_IGNORED=n speaks project-ignored.v1: project.ignored.list answers .env and n ignored logs, for the ignored-files list of Add to and Move.
// FIXTURE_REGISTRY=1 speaks registry.v2: pocketd sends registry.list with the scenario's repos plus app-extra, a clone desktop.json doesn't
// list, and answers project.*, worktree.track and settings.shared; devbox (with FIXTURE_HOST_AGENTS) sends an empty list.
// FIXTURE_DESIGN=1 speaks design.v1 over the six reference designs in their folders (Editorial, Launch assets, Product UI; Color studies unfiled),
// owned by the projects zoes, home and research, which the registry lists (with FIXTURE_REGISTRY) as p-zoes, p-home and p-research;
// FIXTURE_DESIGN=empty leaves the library with no designs or folders. FIXTURE_DESIGN_EXTRA=1 adds a design whose project was removed,
// a second project named zoes with a design of its own, and the empty folder Summer. design.import takes the agent's call ids starting "html", and tu-t2, the page of chat/images-and-pages.json.
// FIXTURE_DESIGNS=n (implies FIXTURE_DESIGN=1) adds n designs to the six, spread over p-zoes, p-home, p-research and no project, in 20 folders
// ("Collection 01"…"Collection 20", every seventh unfiled), newest first; design.list serves them in pages of 100.
// FIXTURE_DESIGN_CONFLICT=1 makes the first design.save of each design lose to a save "from another window": the design moves to a new revision and the save is refused with design_conflict.
// FIXTURE_DESIGN_AGENT=pointer (or review) also speaks design-agent.v1: design.bind is acked, and then the agent (the chat that bound) is shown inspecting
// #headline of the Kyoto page (a design.activity that never ends), or asked to review the page at desktop and phone (a design.review); what the desktop answers is in FIXTURE_LOG.
// Kyoto travel guide (the first design) is a real page: a unique id, repeated "Learn more" links, a button with an icon, and a paragraph of mixed text.
// FIXTURE_THREAD=1 (with FIXTURE_REGISTRY) lists ~/.anywhere/sessions/dainty-skink, a thread's folder another desktop made, so
// desktop.json doesn't mark it, with a Claude session in it.
// FIXTURE_THREAD_NAME=<name> names that folder instead.
// FIXTURE_BACK_HOST=1 (with FIXTURE_ONE_SIDEBAR, FIXTURE_REGISTRY, FIXTURE_HOST_AGENTS) has devbox list the thread calm-river until project.remove,
// and desktop.json hold it and devbox's worktree search-all as deleted while devbox was away.
// FIXTURE_LOST_HOST=1 leaves desktop.json two threads, savvy-crane and calm-river, on a machine nothing lists any more.
// FIXTURE_LOOSE=1 runs a Claude session in ~/Downloads and a shell in ~/notes, folders no project holds.
// FIXTURE_EXPIRED=1 adds two Claude accounts whose login expired: one never read, one with stale usage.
// FIXTURE_ONE_ACCOUNT=1 lists only the built-in Claude login.
// FIXTURE_ANTIGRAVITY=usage|live|out|old adds Antigravity's built-in login: read (5h full, week at 25%), as a signed-in agy 1.5.16 reported it
// (no 5h pool, week at 16%), signed out, or on an agy too old to say its usage.
// FIXTURE_DELIVERY=1 speaks delivery.v1: a prompt is acked at once, then agent.delivery says it started, FIXTURE_DELIVERED_MS later, and the
// agent takes it; a resent id gets the same answers but reaches the agent once. FIXTURE_DELIVERY_FAIL=<reason> fails each delivery with it.
// FIXTURE_DROP_FIRST_PROMPT=<ms> drops the link on the first prompt, unanswered, and refuses the socket for <ms>.
// "/compact" works for 4s, then compacts. FIXTURE_REFUSE=1 refuses every other prompt with pocketd's error frame;
// FIXTURE_SEND_NOW=1 says Claude's chat takes Send now, which ends the step underway so a steer runs at once;
// FIXTURE_STEER_WAKE=1 appends a delegated-task completion report to a steered prompt echo.
// FIXTURE_ECHO_MS delays a new session's prompt reaching its transcript, as Claude takes seconds to start;
// FIXTURE_LOST_ECHO=1 never lets it reach the transcript, as when Claude couldn't write its transcript on a full disk;
// FIXTURE_CREATE_MS holds pocketd's answer to a create that long, as starting a terminal takes a moment;
// FIXTURE_LIST_MS leaves a created terminal out of pocketd's terminal list that long after it answers;
// FIXTURE_THINK_MS holds a new session's reply that long after its prompt echoes, as Claude thinks before it answers;
// FIXTURE_REFUSE_QUEUE=1 refuses every queue edit, cancel, reorder and send-now as pocketd does once the entry went out.
// FIXTURE_REFUSE_STOP=1 refuses every stop the same way; FIXTURE_STOP_MS delays a stop's interrupted result, as Claude's lags. FIXTURE_CHUNKS sets how many 30ms chunks a reply streams in (default 40).
// FIXTURE_CLOUD=in|out|failed|kicked: signed in (default), signed out, signed out after a failed sign-in, or signed out by another device at 09:12.
// The "agents" and "agents-chat" scenarios' pocketd says all ten agents are installed; any other names none, as one older than the eight new ones.
import { appendFileSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createConnection, createServer, type Socket } from "node:net";
import { dirname, join } from "node:path";

// In the order every list shows them, as agents::providers::ALL holds them.
const PROVIDER_IDS = ["claude", "codex", "cursor", "grok", "opencode", "pi", "omp", "fx", "hermes", "antigravity", "copilot", "kimi", "cline", "vibe"] as const;
type Provider = (typeof PROVIDER_IDS)[number];
type Agent = {
  id: string; title: string; provider: Provider; repo: string; branch?: string;
  status: "running" | "idle"; ago: number; waiting?: string; failed?: boolean; model?: string; effort?: string; pinned?: boolean; activity?: string;
  diff?: [string, number, number][]; children?: string[][]; term?: string; restore?: string; cwd?: string;
};
type Scenario = { repos: string[]; merged?: string[]; agents: Agent[] };

const RESTORE: [string, number, number][] = [["hooks/use-restore-preview.ts", 28, 11], ["components/terminal-view.tsx", 11, 5], ["hooks/index.ts", 3, 1]];
const OTA: [string, number, number][] = [["src/ota/resume.ts", 60, 36], ["src/ota/store.ts", 24, 15]];
const OTHERS: Agent[] = [
  { id: "ios", title: "Fix keyboard inset", provider: "codex", repo: "app-ios", status: "idle", ago: 4, waiting: "xcodebuild test" },
  { id: "hook", title: "Retry webhook deliveries", provider: "claude", repo: "app-hook", status: "running", ago: 1 },
  { id: "mkt", title: "Draft launch post", provider: "codex", repo: "marketing", status: "running", ago: 3 },
];

const SCENARIOS: Record<string, Scenario> = {
  sessions: {
    repos: ["app-android", "app-ios", "app-hook", "marketing", "cs"],
    agents: [
      { id: "fix", title: "Fix stale terminal reveal", provider: "codex", repo: "app-android", branch: "fix/restore-handoff", status: "idle", ago: 2, waiting: "pnpm test --filter app-android", diff: RESTORE, term: "codex" },
      { id: "split", title: "Split restore hook into two files", provider: "claude", model: "opus", repo: "app-android", branch: "refactor/restore-hook", status: "running", ago: 0, children: [["2", "sub-agents"], ["pnpm", "dev"]] },
      { id: "migrate", title: "Migrate legacy hooks", provider: "codex", repo: "app-android", branch: "chore/migrate-hooks", status: "running", ago: 6 },
      { id: "crash", title: "Crash on resume after OTA", provider: "codex", repo: "app-android", branch: "fix/ota-resume", status: "idle", ago: 22, diff: OTA },
      { id: "rn", title: "Upgrade to RN 0.81", provider: "codex", repo: "app-android", branch: "chore/rn-081", status: "idle", ago: 180, failed: true },
      { id: "haptics", title: "Add haptics to approval sheet", provider: "claude", model: "opus", repo: "app-android", branch: "feat/haptics", status: "idle", ago: 300, diff: OTA },
      ...OTHERS,
    ],
  },
  worktrees: {
    repos: ["app-android", "app-ios", "shared-ui", "app-hook", "marketing", "cs"],
    merged: ["fix/ota-resume"],
    agents: [
      { id: "fix", title: "Fix stale terminal reveal", provider: "codex", repo: "app-android", branch: "fix/restore-handoff", status: "idle", ago: 2, waiting: "pnpm test --filter app-android", diff: RESTORE, term: "codex" },
      { id: "tests", title: "Write tests for restore handoff", provider: "claude", model: "opus", effort: "high", repo: "app-android", branch: "fix/restore-handoff", status: "running", ago: 0, children: [["pnpm", "test", "--watch"]] },
      { id: "callers", title: "Explore restore callers", provider: "codex", repo: "app-android", branch: "fix/restore-handoff", status: "idle", ago: 40 },
      { id: "repro", title: "Reproduce stale flash on emulator", provider: "codex", repo: "app-android", branch: "fix/restore-handoff", status: "idle", ago: 60, pinned: true },
      { id: "split", title: "Split restore hook", provider: "claude", repo: "app-android", branch: "refactor/restore-hook", status: "running", ago: 1 },
      { id: "migrate", title: "Migrate legacy hooks", provider: "codex", repo: "app-android", branch: "chore/migrate-hooks", status: "running", ago: 5 },
      { id: "ota", title: "OTA resume crash", provider: "codex", repo: "app-android", branch: "fix/ota-resume", status: "idle", ago: 90 },
      ...OTHERS,
    ],
  },
};

SCENARIOS.chat = {
  repos: ["app-android", "app-ios", "app-hook", "marketing"],
  agents: [
    { id: "parser", title: "Refactor the transcript fold", provider: "claude", model: "opus", effort: "high", repo: "app-android", branch: "refactor/fold", status: "idle", ago: 1 },
    ...OTHERS,
  ],
};

// A session of each agent pocketd runs beside Claude Code and Codex.
SCENARIOS.agents = {
  repos: SCENARIOS.sessions.repos,
  agents: [
    { id: "fix", title: "Fix stale terminal reveal", provider: "opencode", model: "anthropic/claude-sonnet-4-6", repo: "app-android", branch: "fix/restore-handoff", status: "idle", ago: 2, waiting: "pnpm test --filter app-android", diff: RESTORE },
    { id: "split", title: "Split restore hook into two files", provider: "pi", model: "openai-codex/gpt-5.4", effort: "high", repo: "app-android", branch: "refactor/restore-hook", status: "running", ago: 0 },
    { id: "migrate", title: "Migrate legacy hooks", provider: "hermes", model: "openai-codex:gpt-6-sol", repo: "app-android", branch: "chore/migrate-hooks", status: "running", ago: 6 },
    { id: "crash", title: "Crash on resume after OTA", provider: "cursor", model: "composer-2.5", repo: "app-android", branch: "fix/ota-resume", status: "idle", ago: 22, diff: OTA },
    { id: "rn", title: "Upgrade to RN 0.81", provider: "grok", model: "grok-4.6", repo: "app-android", branch: "chore/rn-081", status: "idle", ago: 180, failed: true },
    { id: "haptics", title: "Add haptics to approval sheet", provider: "antigravity", model: "gemini-3.8-flash-high", repo: "app-android", branch: "feat/haptics", status: "idle", ago: 300, diff: OTA },
    { id: "lint", title: "Fix the lint warnings", provider: "omp", repo: "app-android", status: "idle", ago: 320 },
    { id: "docs", title: "Document the restore flow", provider: "fx", model: "zai/glm-5.2-fast", repo: "app-android", status: "idle", ago: 340 },
    ...OTHERS,
  ],
};
// The chat is Pi's, which never asks before it acts.
SCENARIOS["agents-chat"] = {
  repos: SCENARIOS.chat.repos,
  agents: [{ ...SCENARIOS.chat.agents[0], provider: "pi", model: "anthropic/claude-sonnet-4-6", effort: "high" }, ...OTHERS],
};

const RESTORED: Record<string, string> = { fix: "resumed", crash: "interrupted", haptics: "access_lowered", rn: "failed" };
// Activity's card and drawer: the sessions, with what the prototype's sample data says of them (its working line, and a diff its Read and Edited counts and per-file split come out to).
const ACTIVITY_DIFF: [string, number, number][] = [["components/terminal-view.tsx", 25, 9], ["hooks/index.ts", 17, 6], ["hooks/use-restore-preview.ts", 8, 3]];
const DOING: Record<string, string> = { split: "Editing src/hooks/use-restore.ts", migrate: "Reading src/hooks/legacy.ts", hook: "Running pnpm test --filter webhooks", mkt: "Drafting the launch post" };
SCENARIOS.activity = { ...SCENARIOS.sessions, agents: SCENARIOS.sessions.agents.map((a) => ({ ...a, ...(a.id === "fix" && { diff: ACTIVITY_DIFF }), ...(DOING[a.id] && { activity: DOING[a.id] }) })) };
SCENARIOS.restored = { ...SCENARIOS.sessions, agents: SCENARIOS.sessions.agents.map((a) => ({ ...a, restore: RESTORED[a.id] })) };

const [name, arg] = process.argv.slice(2);
const ONE_SIDEBAR = !!process.env.FIXTURE_ONE_SIDEBAR;
if (ONE_SIDEBAR) {
  process.env.FIXTURE_HOST_FILES = "1";
  process.env.FIXTURE_HOST_AGENTS = "1";
}
if (process.env.FIXTURE_HANDOFF) (process.env.FIXTURE_HOST_FILES = "1"), (process.env.FIXTURE_HOST_AGENTS = "1");
const scenario = SCENARIOS[name];
if (!scenario || !arg) throw new Error(`usage: bun fixture.ts <${Object.keys(SCENARIOS).join("|")}> <dir>`);
// FIXTURE_SESSIONS=n adds n sessions, each on its own worktree, spread over the scenario's repos: a long day's sidebar.
for (let i = 0; i < Number(process.env.FIXTURE_SESSIONS ?? 0); i++)
  scenario.agents.push({ id: `load${i}`, title: `Load session ${i}`, provider: i % 2 ? "claude" : "codex", repo: scenario.repos[i % scenario.repos.length], branch: `load/s${i}`, status: i % 3 ? "idle" : "running", ago: i });
rmSync(arg, { recursive: true, force: true });
mkdirSync(join(arg, "pocket"), { recursive: true });
// git reports worktree paths resolved (/tmp → /private/tmp); agent cwds must match them.
const dir = realpathSync(arg);
const home = join(dir, "home");
const pocket = join(dir, "pocket");

function git(cwd: string, ...args: string[]) {
  const r = Bun.spawnSync(["git", "-C", cwd, ...args], { env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1" } });
  if (r.exitCode !== 0) throw new Error(`git ${args.join(" ")}: ${r.stderr}`);
}
function write(path: string, text: string) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
}
// FIXTURE_CHANGED=n changes n more files across 40 folders in the first repo's first worktree, the size of a big refactor.
// FIXTURE_BOT_MEMORY=1: the captain's home chat holds the owner's correction and its suggest_memory call, whose card the lesson draft draws.
const LESSON_CHAT = () => stamp("fix", [
  { id: "fix-m1", kind: "user", text: "no, never merge even when CI is green" },
  { id: "fix-m2", kind: "assistant", text: "Understood. I'll suggest keeping that." },
  { id: "fix-m3", kind: "tool", call: { toolUseId: "tu-fix-m3", name: "mcp__zoes__suggest_memory", detail: { kind: "other", input: {} }, status: "ok", output: '{"draftId":"drf_mem1","status":"open"}', durationMs: 40 } },
  { id: "fix-m4", kind: "result", ok: true, durationMs: 2_000 },
] as Item[]);
const CHANGED = Number(process.env.FIXTURE_CHANGED ?? 0);
const changedFile = (i: number) => `src/gen/m${i % 40}/f${i}.ts`;
const lines = (tag: string, n: number) => Array.from({ length: n }, (_, i) => `export const ${tag}${i} = ${i};`).join("\n") + "\n";
const repoPath = (r: string) => join(home, "code", r);
const treePath = (r: string, b: string) => join(home, "code", `${r}.worktrees`, b.replace("/", "-"));

const DESIGN = process.env.FIXTURE_DESIGN ?? (process.env.FIXTURE_DESIGNS ? "1" : "");
const DESIGNS = DESIGN && DESIGN !== "empty" ? Number(process.env.FIXTURE_DESIGNS ?? 0) : 0;
const DESIGN_EXTRA = DESIGN !== "" && DESIGN !== "empty" && !!process.env.FIXTURE_DESIGN_EXTRA;
const DESIGN_PROJECTS = DESIGN
  ? [["p-zoes", "code", "zoes"], ["p-home", "code", "home"], ["p-research", "code", "research"], ...(DESIGN_EXTRA ? [["p-zoes-2", "work", "zoes"]] : [])].map(([id, parent, name]) => ({ id, path: join(home, parent, name) }))
  : [];
for (const r of [...scenario.repos, ...(process.env.FIXTURE_REGISTRY ? ["app-extra"] : [])]) {
  const p = repoPath(r);
  mkdirSync(p, { recursive: true });
  git(p, "init", "-q", "-b", "main");
  git(p, "config", "user.name", "Dev User");
  git(p, "config", "user.email", "dev@example.com");
  for (const a of scenario.agents.filter((a) => a.repo === r)) for (const [f, , removed] of a.diff ?? []) write(join(p, f), lines("base", removed + 10));
  write(join(p, "README.md"), `# ${r}\n`);
  // FIXTURE_PREVIEWS=1 adds a markdown file with a mermaid diagram, a PNG and an HTML page to the first repo, for previewing.
  if (process.env.FIXTURE_PREVIEWS && r === scenario.repos[0]) {
    write(join(p, "docs/page.html"), '<body style="margin:0;height:100vh;background:linear-gradient(135deg,#3b82f6,#a855f7)"></body>\n');
    write(join(p, "docs/diagram.md"), "# Flow\n\n```mermaid\nflowchart LR\n  A[Start] --> B[Build]\n  B --> C[Ship]\n```\n\nAfter the diagram.\n");
    writeFileSync(join(p, "docs/logo.png"), Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAEklEQVR4nGP4z8DwH4YZRgUBAEZbCf8w0yX9AAAAAElFTkSuQmCC", "base64"));
  }
  if (CHANGED && r === scenario.repos[0]) for (let i = 0; i < CHANGED; i++) write(join(p, changedFile(i)), lines("base", 6));
  git(p, "add", "-A");
  git(p, "commit", "-q", "-m", "Initial commit");
}
for (const { path } of DESIGN_PROJECTS) {
  mkdirSync(path, { recursive: true });
  git(path, "init", "-q", "-b", "main");
  git(path, "config", "user.name", "Dev User");
  git(path, "config", "user.email", "dev@example.com");
  write(join(path, "README.md"), "# design project\n");
  git(path, "add", "-A");
  git(path, "commit", "-q", "-m", "Initial commit");
}
const trees = new Map<string, Agent[]>();
for (const a of scenario.agents.filter((a) => a.branch)) trees.set(`${a.repo}\t${a.branch}`, [...(trees.get(`${a.repo}\t${a.branch}`) ?? []), a]);
for (const [key, agents] of trees) {
  const [r, b] = key.split("\t");
  const w = treePath(r, b);
  git(repoPath(r), "worktree", "add", "-q", "-b", b, w, "main");
  if (!scenario.merged?.includes(b)) {
    write(join(w, "NOTES.md"), `${b}\n`);
    git(w, "add", "-A");
    git(w, "commit", "-q", "-m", `Start ${b}`);
  }
  // FIXTURE_DIFF_LINES=n makes the first worktree's first changed file n added lines, a big single-file diff.
  for (const [f, added0, removed] of agents.flatMap((a) => a.diff ?? [])) write(join(w, f), lines("next", process.env.FIXTURE_DIFF_LINES && f === RESTORE[0][0] ? Number(process.env.FIXTURE_DIFF_LINES) : added0) + lines("base", removed + 10).split("\n").slice(removed).join("\n"));
  if (CHANGED && r === scenario.repos[0] && trees.keys().next().value === key) for (let i = 0; i < CHANGED; i++) write(join(w, changedFile(i)), lines("next", 2) + lines("base", 6));
}

const devHome = join(dir, "devbox");
// The Codex session handed off: 38 messages, as the design counts.
const handoffTurns = Array.from({ length: 38 }, (_, i) => ({
  kind: i % 2 ? "assistant" : "user",
  text: i === 0 ? "The terminal reveal still shows stale output after a restore." : i === 37 ? "Fixed in <fix>/hooks/use-restore-preview.ts" : i % 2 ? `Step ${(i + 1) / 2} done.` : "Keep going.",
}));
const FIX_SESSION = "th-fix";
type HandoffHost = { id: string; home: string; os: string; signedOut: boolean; clone: boolean };
const handoffHosts: HandoffHost[] = [
  { id: "devbox", home: devHome, os: process.env.FIXTURE_HANDOFF_WINDOWS ? "windows" : "linux", signedOut: !!process.env.FIXTURE_HANDOFF_SIGNED_OUT, clone: !process.env.FIXTURE_HANDOFF_NO_CLONE },
  ...(process.env.FIXTURE_HANDOFF_HOSTS ? [{ id: "mac-mini", home: join(dir, "mac-mini"), os: "darwin", signedOut: true, clone: true }, { id: "gpu-box", home: join(dir, "gpu-box"), os: "linux", signedOut: false, clone: false }] : []),
];
if (process.env.FIXTURE_HANDOFF) {
  const origin = join(dir, "origin", "app-android.git");
  mkdirSync(origin, { recursive: true });
  git(origin, "init", "-q", "--bare", "-b", "main");
  git(repoPath("app-android"), "remote", "add", "origin", origin);
  git(repoPath("app-android"), "push", "-q", "origin", "main");
  for (const h of handoffHosts) {
    mkdirSync(join(h.home, "code"), { recursive: true });
    if (h.clone) git(join(h.home, "code"), "clone", "-q", origin, "app-android");
  }
  if (process.env.FIXTURE_HANDOFF_BRANCH_TAKEN) {
    const clone = join(devHome, "code", "app-android");
    git(clone, "checkout", "-qb", "fix/restore-handoff");
    write(join(clone, "theirs.txt"), "devbox's own work\n");
    git(clone, "add", "-A");
    git(clone, "-c", "user.name=dev", "-c", "user.email=dev@devbox", "commit", "-qm", "devbox's own fix");
    git(clone, "checkout", "-q", "main");
  }
  const fix = treePath("app-android", "fix/restore-handoff");
  const said = (role: string, text: string) => JSON.stringify({ type: "response_item", payload: { type: "message", role, content: [{ type: "input_text", text }] } });
  const lines = handoffTurns.map((t) => said(t.kind, t.text.replace("<fix>", fix)));
  write(join(home, ".codex", "sessions", "2026", "11", "21", `rollout-2026-11-21T10-00-00-${FIX_SESSION}.jsonl`), [JSON.stringify({ type: "session_meta", payload: { id: FIX_SESSION, cwd: fix } }), ...lines].join("\n") + "\n");
}

type Item = { id: string; kind: string; [k: string]: unknown };
const CHAT_AGENT = "parser";
const CHECKPOINTS = !!process.env.FIXTURE_CHECKPOINTS;
const perf = (items: number): Item[] =>
  Array.from({ length: items / 8 }, (_, t) => {
    const long = t % 5 === 0 ? Array.from({ length: 12 }, (_, s) => `## Step ${s + 1}\n\nThe fold groups consecutive tool calls so the transcript reads as a conversation.\n\n- one row per block\n- code in \`mono\``).join("\n\n") : "Done: the rows fold as expected.";
    const diff = { lines: [{ number: t + 1, kind: "del", text: `let a${t} = 0;` }, { number: t + 1, kind: "add", text: `let a${t} = 1;` }], additions: 1, deletions: 1 };
    const tool = (n: number, name: string, detail: object) => ({ id: `${t}-t${n}`, kind: "tool", call: { toolUseId: `tu-${t}-${n}`, name, detail, status: "ok", output: "ok", durationMs: 40 * n } });
    return [
      { id: `${t}-u`, kind: "user", text: `Turn ${t + 1}: refactor module ${t}.` },
      { id: `${t}-th`, kind: "thinking", text: `Module ${t} has one caller; the change is local.` },
      { id: `${t}-a1`, kind: "assistant", text: `Reading module ${t} first.` },
      tool(1, "Bash", { kind: "shell", command: `cargo test -p m${t}` }),
      tool(2, "Read", { kind: "read", path: `src/m${t}.rs` }),
      tool(3, "Edit", { kind: "edit", path: `src/m${t}.rs`, diff }),
      { id: `${t}-a2`, kind: "assistant", text: long },
      { id: `${t}-r`, kind: "result", ok: true, durationMs: 30_000, usage: { inputTokens: 9000, outputTokens: 1200 } },
    ];
  }).flat();
// Two short turns, then one whose sub-agent writes `rows` items, so the newest page holds almost none of the chat's own.
const subagent = (rows: number): Item[] => [
  { id: "u1", kind: "user", text: "The first prompt of this chat." },
  { id: "a1", kind: "assistant", text: "The first reply." },
  { id: "r1", kind: "result", ok: true, durationMs: 4_000 },
  { id: "u2", kind: "user", text: "Review every module with a sub-agent." },
  { id: "t2", kind: "tool", call: { toolUseId: "tu-big", name: "Agent", detail: { kind: "task", description: "Review every module" }, status: "running" } },
  ...Array.from({ length: rows }, (_, n) => ({ id: `s${n}`, kind: "tool", parentToolUseId: "tu-big", call: { toolUseId: `tu-s${n}`, name: "Read", detail: { kind: "read", path: `src/m${n}.rs` }, status: "ok", durationMs: 10 } })),
];
const chatItems = (name: string): Item[] =>
  /^perf-\d+$/.test(name) ? perf(Number(name.slice(5))) : /^subagent-\d+$/.test(name) ? subagent(Number(name.slice(9))) : JSON.parse(readFileSync(join(import.meta.dir, "chat", `${name}.json`), "utf8").replaceAll("{repo}", join(import.meta.dir, "..", "..")));
const conversation = process.env.FIXTURE_CONVERSATION;
const firstChat = chatItems(process.env.FIXTURE_CHAT ?? "every-tool-kind");
const seqs = new Map<string, number>();
// Numbered from the agent's last item, so a played scenario lands after what's shown.
const stamp = (agentId: string, items: Item[], prefix = "") =>
  items.map((it) => {
    const seq = (seqs.get(agentId) ?? 0) + 1;
    seqs.set(agentId, seq);
    // Tool ids too, or a played scenario's calls would update the shown ones that share them.
    const call = it.call as { toolUseId: string } | undefined;
    const tools = prefix && { ...(call && { call: { ...call, toolUseId: prefix + call.toolUseId } }), ...(it.parentToolUseId ? { parentToolUseId: prefix + it.parentToolUseId } : {}) };
    // pocketd names an item i<seq>, which a checkpoint's prompt is found by.
    const id = CHECKPOINTS && agentId === CHAT_AGENT && !prefix ? `i${seq}` : prefix + it.id;
    return { ...it, ...tools, id, seq, ts: Date.now() - 60_000 + seq * 100 };
  });
// A chat left on a user item streams its reply; one left mid-turn stays working. A compaction after a result leaves it idle.
const lastWork = firstChat.findLast((i) => i.kind !== "compact");
const chatWorking = !!lastWork && lastWork.kind !== "result";
if (chatWorking && scenario.agents[0]?.id === CHAT_AGENT) scenario.agents[0].status = "running";
// FIXTURE_IDLE: nothing running anywhere, so no sidebar spinner redraws the window; for measuring idle cost.
if (process.env.FIXTURE_IDLE) for (const a of scenario.agents) a.status = "idle";

// FIXTURE_GH_STUB=1 puts a `gh` on this Mac's login-shell PATH: one account, `pr view` always refused (so the PRs a capture step set stay), and
// comment, create, merge, ready and graphql mutations succeed. Each call is appended to <home>/gh.log, argv then the working directory.
if (process.env.FIXTURE_GH_STUB) {
  const script = `#!/bin/sh
echo "$* (in $PWD)" >> "$HOME/gh.log"
case "$1 $2" in
  "--version "*) echo "gh version 2.81.0 (2026-01-01)";;
  "auth status") printf 'github.com\\n  ✓ Logged in to github.com account me (keyring)\\n  - Active account: true\\n';;
  "auth token") echo stubtoken;;
  "pr create") cat > /dev/null; echo "https://github.com/acme/app/pull/130";;
  "pr comment") cat > /dev/null; echo "https://github.com/acme/app/pull/128#issuecomment-9";;
  "pr merge"|"pr ready"|"api graphql") exit 0;;
  *) echo "stub: gh $*" >&2; exit 1;;
esac
`;
  write(join(home, "bin", "gh"), script);
  Bun.spawnSync(["chmod", "+x", join(home, "bin", "gh")]);
  write(join(home, ".config", "fish", "config.fish"), "set -gx PATH $HOME/bin $PATH\n");
  for (const f of [".zprofile", ".profile", ".bash_profile"]) write(join(home, f), 'export PATH="$HOME/bin:$PATH"\n');
}
const now = Date.now();
if (process.env.FIXTURE_LOOSE) {
  for (const d of ["Downloads", "notes"]) mkdirSync(join(home, d), { recursive: true });
  scenario.agents.push({ id: "loose", title: "Sort the downloads folder", provider: "claude", repo: "", cwd: join(home, "Downloads"), status: "running", ago: 2 });
}
const threadPath = join(home, ".anywhere", "sessions", process.env.FIXTURE_THREAD_NAME || "dainty-skink");
if (process.env.FIXTURE_THREAD) {
  mkdirSync(threadPath, { recursive: true });
  git(threadPath, "init", "-q", "-b", "main");
  scenario.agents.push({ id: "thread", title: "Find and remove unused dependencies", provider: "claude", repo: "", cwd: threadPath, status: "running", ago: 1 });
}
const cwd = (a: Agent) => a.cwd ?? (a.branch ? treePath(a.repo, a.branch) : repoPath(a.repo));
const status = (a: Agent) => (a.waiting ? "needsYou" : a.failed ? "done" : a.status === "running" ? "working" : "idle");
const left: Record<Provider, number> = { claude: 62, codex: 41, cursor: 77, grok: 58, opencode: 49, pi: 83, omp: 91, fx: 66, hermes: 35, antigravity: 72, copilot: 54, kimi: 47, cline: 69, vibe: 58 };
const summaries = scenario.agents.map((a) => ({
  id: a.id, terminalId: a.id, attached: true, failed: !!a.failed, title: a.title, cwd: cwd(a), provider: (a.id === "fix" && (process.env.FIXTURE_HANDOFF_PROVIDER as Provider)) || a.provider, model: a.model, effort: a.effort, pinned: a.pinned, chatOnly: (!!conversation && a.id === CHAT_AGENT) || !!process.env.FIXTURE_HOST_ONLY || (!!process.env.FIXTURE_HANDOFF_CHAT && a.id === "fix"), status: process.env.FIXTURE_HANDOFF_WORKING && a.id === "fix" ? "working" : status(a), restore: a.restore, activity: a.activity ?? "",
  createdAt: now - (a.ago + 30) * 60_000, updatedAt: now - a.ago * 60_000,
  tokensUsed: conversation && a.id === CHAT_AGENT ? (conversation === "high" ? 184_000 : 146_000) : (100 - left[a.provider]) * 2000, contextWindow: 200_000, resets: 0,
  ...(process.env.FIXTURE_HANDOFF && a.id === "fix" && { providerSessionId: FIX_SESSION }),
}));
const remoteURL = "https://claude.ai/code/session_fixture";
const remoteURLs = new Map<string, string>();
if (process.env.FIXTURE_REMOTE_ON === "1") remoteURLs.set(CHAT_AGENT, remoteURL);
const withRemote = (summary: (typeof summaries)[number]) => ({ ...summary, remoteUrl: remoteURLs.get(summary.id) });
// A session waiting on a permission is mid-turn: its prompt, what it read and edited, and why it asks.
const asking = (a: Agent): Item[] => {
  const tool = (kind: string, path: string, i: number) => ({ id: `${a.id}-${kind}-${i}`, kind: "tool", call: { toolUseId: `${a.id}-${kind}-${i}`, name: kind, status: "ok", detail: { kind, path } } });
  const files = (a.diff ?? []).map(([path]) => path);
  return [
    { id: `${a.id}-user`, kind: "user", text: a.title },
    ...["package.json", ...files].map((path, i) => tool("read", path, i)),
    ...files.map((path, i) => tool("edit", path, i)),
    { id: `${a.id}-said`, kind: "assistant", text: `Wants to run the ${a.repo} tests.` },
  ] as Item[];
};
// Only Activity's screens show a turn's prompt and steps; the others keep the one result they were reviewed with.
const turns = name === "activity";
const failedError = process.env.FIXTURE_FAILED_ERROR ?? "exit 1";
// As pocketd pages: the newest `limit` items (200 unless asked), sub-agents' included.
const held = new Map<string, { seq: number }[]>();
const paged = (items: { seq: number }[], limit = 200) => {
  const page = items.slice(Math.max(0, items.length - limit));
  return { items: page, hasOlder: page.length < items.length };
};
const timeline = (a: Agent) => a.id === CHAT_AGENT || (process.env.FIXTURE_BOT_CHAT && a.id === "split") ? stamp(a.id, firstChat) : process.env.FIXTURE_HANDOFF && a.id === "fix" ? handoffTurns.map((t, i) => ({ id: `fix-${i}`, seq: i, ts: now - (40 - i) * 60_000, kind: t.kind, text: t.text.replace("<fix>", cwd(a)) })) : turns && a.waiting ? stamp(a.id, asking(a)) : [...(turns && a.failed ? [{ id: `${a.id}-user`, seq: 0, ts: now - (a.ago + 1) * 60_000, kind: "user", text: a.title }] : []), {
  id: `${a.id}-result`, seq: 1, ts: now - a.ago * 60_000, kind: "result", ok: !a.failed, error: a.failed ? failedError : "",
  usage: { inputTokens: (100 - left[a.provider]) * 2000, cacheReadTokens: 0 },
}];
// pocketd counts each summary's recap from its last turn; the timeline is loaded only when a chat opens.
for (const [i, a] of scenario.agents.entries()) {
  const own = timeline(a).filter((x: any) => !x.parentToolUseId);
  const from = Math.max(0, own.findLastIndex((x: any) => x.kind === "user" && x.origin !== "wake"));
  const turn = own.slice(from);
  const paths = (kinds: string[]) => new Set(turn.filter((x: any) => x.call && kinds.includes(x.call.detail?.kind)).map((x: any) => x.call.detail.path)).size;
  const recap = { asked: turn[0]?.kind === "user" ? turn[0].text : undefined, read: paths(["read"]) || undefined, edited: paths(["edit", "write"]) || undefined, said: turn.findLast((x: any) => x.kind === "assistant")?.text };
  Object.assign(summaries[i], { recap, ...(a.failed && { error: failedError }) });
}

const children = scenario.agents.flatMap((a) => (a.children ?? []).map((argv, i) => ({ id: `${a.id}-tab${i}`, parent: a.id, argv, cwd: cwd(a) })));
const sessions = [
  ...(ONE_SIDEBAR ? [{ id: "10-0-4-12/holder", cmd: "claude", args: [], cwd: "//10-0-4-12/home/dev/code/app-android-holder" }] : []),
  ...scenario.agents.map((a) => ({ id: a.id, cmd: a.term ?? a.provider, args: [], cwd: cwd(a) })),
  ...children.map((c) => ({ id: c.id, cmd: c.argv[0], args: c.argv.slice(1), cwd: c.cwd })),
  ...(process.env.FIXTURE_LOOSE ? [{ id: "loose-shell", cmd: "/bin/zsh", args: ["-l"], cwd: join(home, "notes") }] : []),
];

const CLOUD_NAME = "Lena's MacBook Pro";
const CLOUD_OUT = { signedIn: false, apiUrl: "", deviceId: "", deviceName: CLOUD_NAME };
// 09:12 on the app's clock, which capture.sh sets to 14 o'clock with the real minutes.
const nineTwelve = Date.now() - ((5 * 60 + new Date().getUTCMinutes() - 12) * 60 + new Date().getUTCSeconds()) * 1000;
let cloud: Record<string, unknown> = (process.env.FIXTURE_CLOUD ?? "in") === "in"
  ? { signedIn: true, apiUrl: "https://api.zoes.app", deviceId: "dev_7Hq2xK9m", deviceName: CLOUD_NAME, account: { login: "lena-okafor", provider: "github", since: Date.UTC(new Date().getUTCFullYear(), 10, 18) } }
  : process.env.FIXTURE_CLOUD === "kicked"
    ? { ...CLOUD_OUT, signedOut: { by: "Lena's iPhone", at: nineTwelve } }
    : { ...CLOUD_OUT, ...(process.env.FIXTURE_CLOUD === "failed" && { error: "the api answered 500" }) };
const CLOUD_SESSIONS = !!process.env.FIXTURE_CLOUD_SESSIONS;
const cloudPort = 50000 + Math.floor(Math.random() * 10000);
const cloudToken = "fixture-cloud-token";
const cloudKey = join(pocket, "cloud.key");
const cloudCert = join(pocket, "cloud.pem");
if (CLOUD_SESSIONS) {
  const made = Bun.spawnSync(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", cloudKey, "-out", cloudCert, "-days", "1", "-subj", "/CN=fixture", "-addext", "subjectAltName=IP:127.0.0.1"]);
  if (made.exitCode !== 0) throw new Error(made.stderr.toString());
}
const CLOUD_CODE = { userCode: "WDJ-MJH", verificationUri: "https://api.zoes.app/device", verificationUriComplete: "https://api.zoes.app/device?code=WDJ-MJH", expiresAt: Date.now() + 581_000 };
// The design's account; with FIXTURE_MACHINES, the Machines design's a1-free beside this Mac.
const cloudMachines: Record<string, unknown>[] = [
  { hostId: "fixture", name: CLOUD_NAME, publicKey: "MFkw", addresses: ["100.64.0.5:4518"], updatedAt: Date.now(), os: "macOS 15.1", lastSeenAt: Date.now(), route: "network" },
  ...(process.env.FIXTURE_MACHINES
    ? [{ hostId: "a1", name: "a1-free", publicKey: "MFka", addresses: ["100.64.0.30:4518"], updatedAt: Date.now(), os: "Ubuntu 24.04", lastSeenAt: Date.now(), route: "network" }]
    : [
        { hostId: "studio", name: "studio-mini", publicKey: "MFkx", addresses: ["100.64.0.9:4518"], updatedAt: Date.now() - 3_600_000, os: "macOS 15.1", lastSeenAt: Date.now() - 60_000, route: "network" },
        { hostId: "imac", name: "home-imac", publicKey: "MFkz", addresses: ["100.64.0.12:4518"], updatedAt: Date.now() - 3_600_000, os: "macOS 14.7", lastSeenAt: Date.now() - 120_000, route: "network" },
        { hostId: "office", name: "office-mini", publicKey: "MFky", addresses: ["100.64.0.14:4518"], updatedAt: Date.now() - 86_400_000, os: "macOS 14.7", lastSeenAt: Date.now() - 3 * 3_600_000, route: "network" },
      ]),
];
if (CLOUD_SESSIONS) cloudMachines.push({
  hostId: "cloud-runner", name: "cloud-runner", publicKey: Bun.spawnSync(["openssl", "pkey", "-in", cloudKey, "-pubout", "-outform", "DER"]).stdout.toString("base64"),
  addresses: [`127.0.0.1:${cloudPort}`], updatedAt: Date.now(), route: "network",
});
const machinesFrame = (id: string) => JSON.stringify({ type: "cloud.machines", id, machines: cloudMachines, relay: { used: 0, limit: 2 } });
let cloudDevices = [
  { id: "d1", kind: "desktop", name: CLOUD_NAME, lastSeenAt: Date.now(), current: true },
  { id: "d2", kind: "phone", name: "Lena's iPhone", lastSeenAt: Date.now() - 14 * 60_000, current: false },
  { id: "d3", kind: "desktop", name: "home-imac", lastSeenAt: Date.now() - 120_000, current: false },
  { id: "d4", kind: "desktop", name: "studio-mini", lastSeenAt: Date.now() - 60_000, current: false },
];
const SCOPES = process.env.FIXTURE_OBSERVE ? ["observe"] : ["observe", "drive", "approve", "spawn", "owner"];
const port = 45000 + Math.floor(Math.random() * 5000);
write(join(pocket, "config.json"), JSON.stringify({ token: "fixture", port }));
const tracked = [...trees.keys()].map((key) => treePath(...(key.split("\t") as [string, string])));
const legacyHosts = process.env.FIXTURE_NO_HOSTS ? [{ id: "devbox", name: "devbox", target: { kind: "alias", name: "devbox" } }] : [];
const hostProjects = ONE_SIDEBAR ? ["//devbox/home/dev/code/app-android", "//devbox/home/dev/code/app-ios", "//10-0-4-12/home/dev/code/app-android"] : process.env.FIXTURE_HANDOFF_UNLISTED ? [] : process.env.FIXTURE_HANDOFF ? handoffHosts.filter((h) => h.clone).map((h) => `//${h.id}${h.home}/code/app-android`) : process.env.FIXTURE_HOST_FILES ? ["//devbox/home/dev/code/app-ios", "//10-0-4-12/home/dev/api"] : [];
if (ONE_SIDEBAR) tracked.push(...(process.env.FIXTURE_BACK_HOST ? [] : ["//devbox/home/dev/code/app-android-search"]), "//10-0-4-12/home/dev/code/app-android-holder");
if (process.env.FIXTURE_HOST_GH) tracked.push("//devbox/home/dev/code/app-ios-login");
const BACK_THREAD = "/home/dev/.zoes/sessions/calm-river";
const lostThreads = process.env.FIXTURE_LOST_HOST ? ["savvy-crane", "calm-river"].map((t) => `//5f0c1d9e7a3b2846/home/dev/.zoes/sessions/${t}`) : [];
write(join(pocket, "desktop.json"), JSON.stringify({ agents: process.env.FIXTURE_PROVIDER ? { default: process.env.FIXTURE_PROVIDER } : undefined, projects: [...scenario.repos.map(repoPath), ...hostProjects, ...lostThreads], scratch: lostThreads, forgotten: process.env.FIXTURE_BACK_HOST ? { [`//devbox${BACK_THREAD}`]: "", "//devbox/home/dev/code/app-android-search": "//devbox/home/dev/code/app-android" } : {}, origins: ONE_SIDEBAR ? Object.fromEntries([...scenario.repos.map(repoPath), ...hostProjects].map(p => [p, `git@github.com:mingo023/${p.split("/").at(-1)}.git`])) : undefined, children: children.map((c) => [c.id, c.parent]), repos: process.env.FIXTURE_HOST_GH ? { "//devbox/home/dev/code/app-ios": { gh_account: "work" } } : process.env.FIXTURE_BOTS_V2 ? Object.fromEntries(scenario.repos.map((r) => [repoPath(r), { name: r }])) : {}, tracked, hosts: legacyHosts, first_launch: process.env.FIXTURE_FIRST_LAUNCH ? Number(process.env.FIXTURE_FIRST_LAUNCH) : undefined, appearance: process.env.FIXTURE_BACKGROUND ? { background: process.env.FIXTURE_BACKGROUND } : undefined }));

// As pocketd's registry: the projects it holds, by path, each with the id it minted.
const registered = new Map<string, { id: string; repo: Record<string, unknown> }>(
  [...scenario.repos.map(repoPath), join(home, "code", "app-extra"), ...(process.env.FIXTURE_THREAD ? [threadPath] : [])].map((path, i) => [path, { id: `p${i + 1}`, repo: {} }]),
);
for (const { id, path } of DESIGN_PROJECTS) registered.set(path, { id, repo: {} });
const registrySettings = { git: { remote: "", commit_all: null, force_with_lease: false }, access: "", worktree_root: "" };
const registryList = () => JSON.stringify({ type: "registry.list", projects: [...registered].map(([path, p]) => ({ id: p.id, path, repo: p.repo, ...(ONE_SIDEBAR ? { origin: `git@github.com:mingo023/${path.split("/").at(-1)}.git` } : {}) })), tracked, settings: registrySettings });
const registryVerb = (f: { type: string; path?: string; repo?: Record<string, unknown>; settings?: typeof registrySettings; tracked?: boolean }) => {
  if (f.type === "project.add" && f.path && !registered.has(f.path)) registered.set(f.path, { id: `p${registered.size + 1}`, repo: f.repo ?? {} });
  else if (f.type === "project.remove" && f.path) registered.delete(f.path);
  else if (f.type === "project.set" && f.path && registered.has(f.path)) registered.get(f.path)!.repo = f.repo ?? {};
  else if (f.type === "settings.shared" && f.settings) Object.assign(registrySettings, f.settings);
  else if (f.type === "worktree.track" && f.path && f.tracked && !tracked.includes(f.path)) tracked.push(f.path);
  else if (f.type === "worktree.track" && f.path && !f.tracked && tracked.includes(f.path)) tracked.splice(tracked.indexOf(f.path), 1);
  return ["project.add", "project.remove", "project.set", "worktree.track", "settings.shared"].includes(f.type);
};

// As pocketd's design store (design.v1), in memory: the catalog, each design's revisions, and the origins already imported.
type DesignRow = { id: string; projectId: string | null; folderId: string | null; title: string; contentRev: number; originHostId: string; createdAt: number; updatedAt: number };
const designHtml = (title: string, bg: string, fg: string) => `<!doctype html><meta charset="utf-8"><body style="margin:0;display:grid;place-items:center;height:100vh;background:${bg};color:${fg};font:64px Georgia"><h1>${title}</h1>`;
// Kyoto's page has what the editor has to tell apart: a unique id, repeated labels, an icon inside a button, and mixed text.
const kyotoHtml = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Kyoto travel guide</title>
<style>body{margin:0;background:#f4efe6;color:#2a2118;font:18px Georgia,serif}main{max-width:880px;margin:0 auto;padding:72px 40px}h1{font-size:64px;margin:0 0 12px}.lede{font-size:22px;color:#6b5b4a}ul{list-style:none;padding:0;display:grid;grid-template-columns:repeat(3,1fr);gap:20px}li{background:#fff;padding:20px;border-radius:12px}a{color:#8a3b1e}button{margin-top:24px;padding:12px 20px;border:0;border-radius:999px;background:#2a2118;color:#fff;font:16px sans-serif}</style></head>
<body><main><h1 id="headline">Kyoto travel guide</h1>
<p class="lede">Temples, tea houses and the quiet streets between them.</p>
<ul><li><h2>Fushimi Inari</h2><a href="#inari">Learn more</a></li><li><h2>Arashiyama</h2><a href="#bamboo">Learn more</a></li><li><h2>Gion</h2><a href="#gion">Learn more</a></li></ul>
<p class="note">Best in <b>November</b> when the maples turn.</p>
<button id="plan"><svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true"><circle cx="7" cy="7" r="6" fill="#fff"/></svg> Plan a trip</button></main></body></html>
`;
const designStore = (() => {
  const now = Date.now();
  const folders: { id: string; name: string; createdAt: number }[] = [];
  const designs: DesignRow[] = [];
  const revisions = new Map<string, string[]>();
  const add = (n: number, projectId: string | null, folderId: string | null, title: string, ageMin: number, bg: string, fg: string, html?: string) => {
    const id = `0194b3a0-0000-7000-8000-${String(n).padStart(12, "0")}`;
    designs.push({ id, projectId, folderId, title, contentRev: 1, originHostId: "fixture", createdAt: now - ageMin * 60_000 - 86_400_000, updatedAt: now - ageMin * 60_000 });
    revisions.set(id, [html ?? designHtml(title, bg, fg)]);
  };
  const folder = (n: number, name: string) => {
    const id = `0194b3a0-0000-7000-8000-${"0".repeat(11 - String(n).length)}f${n}`;
    folders.push({ id, name, createdAt: now - 7 * 86_400_000 });
    return id;
  };
  if (DESIGN && DESIGN !== "empty") {
    const editorial = folder(1, "Editorial"), launch = folder(2, "Launch assets"), product = folder(3, "Product UI");
    add(1, "p-zoes", editorial, "Kyoto travel guide", 8, "#f4efe6", "#2a2118", kyotoHtml);
    add(2, "p-zoes", product, "Orbit · Portfolio overview", 54, "#0f1b2d", "#e6f0ff");
    add(3, "p-research", launch, "Form festival", 180, "#d7f23f", "#111");
    add(4, "p-home", editorial, "Stillwater · Field notes", 1440, "#111e43", "#fff9e2");
    add(5, "p-research", null, "Color studies", 2880, "#f6f1e7", "#20201a");
    add(6, "p-home", launch, "Wave Radio", 4320, "#ff693d", "#1c1412");
    if (DESIGN_EXTRA) {
      folder(4, "Summer");
      add(7, null, product, "Archived brand sheet", 5760, "#ece8ff", "#241a4d");
      add(8, "p-zoes-2", null, "Release notes", 30, "#e8f6ee", "#12351f");
    }
    if (DESIGNS) {
      const kinds = ["Landing page", "Pricing table", "Onboarding", "Dashboard", "Email template", "Poster", "Settings screen", "Case study"];
      const owners = ["p-zoes", "p-home", "p-research", null];
      const palette = [["#f4efe6", "#2a2118"], ["#0f1b2d", "#e6f0ff"], ["#d7f23f", "#111"], ["#ece8ff", "#241a4d"], ["#e8f6ee", "#12351f"], ["#ff693d", "#1c1412"]];
      const big = Array.from({ length: 20 }, (_, i) => folder(10 + i, `Collection ${String(i + 1).padStart(2, "0")}`));
      for (let i = 0; i < DESIGNS; i++) {
        const [bg, fg] = palette[i % palette.length];
        add(1000 + i, owners[i % owners.length], i % 7 === 6 ? null : big[(i + Math.floor(i / 20)) % big.length], `${kinds[i % kinds.length]} · variant ${i + 1}`, 5 + i * 3, bg, fg);
      }
    }
  }
  return { version: 21, folders, designs, revisions, origins: new Map<string, string>(), nextId: 100 };
})();
const DESIGN_PAGE = 100;
const DESIGN_CONFLICT = !!process.env.FIXTURE_DESIGN_CONFLICT;
const conflicted = new Set<string>();
const DESIGN_NAME_MAX = 60;
const DESIGN_AGENT = DESIGN && DESIGN !== "empty" ? (process.env.FIXTURE_DESIGN_AGENT ?? "") : "";
const designVerb = (ws: { send(s: string): unknown }, f: any): boolean => {
  if (!DESIGN || !/^design\./.test(f.type)) return false;
  const s = designStore;
  const send = (m: object) => ws.send(JSON.stringify(m));
  const fail = (code: string, message: string) => send({ type: "error", id: f.id, message, code });
  const changed = (extra: object = {}) => send({ type: "design.changed", catalogVersion: s.version, ...extra });
  const done = (ack: object = {}, push: object = {}) => {
    s.version++;
    send({ type: "ack", id: f.id, ...ack, catalogVersion: s.version });
    changed(push);
  };
  const stale = () => f.expectedCatalogVersion !== s.version && (fail("design_conflict", "The library changed; reload it"), true);
  const design = (id: unknown) => s.designs.find((d) => d.id === id);
  const checkName = (name: unknown, except?: string) => {
    const n = typeof name === "string" ? name.trim() : "";
    const low = n.toLowerCase();
    if (!n) return fail("design_invalid", "Name the folder"), undefined;
    if ([...n].length > DESIGN_NAME_MAX) return fail("design_invalid", `Folder names run to ${DESIGN_NAME_MAX} characters`), undefined;
    if (low === "unfiled") return fail("design_invalid", "Unfiled is reserved"), undefined;
    if (s.folders.some((x) => x.id !== except && x.name.toLowerCase() === low)) return fail("design_invalid", "A folder with that name exists"), undefined;
    return n;
  };
  if (f.type === "design.bind") {
    const d = design(f.designId);
    if (!d) return fail("design_not_found", "No such design"), true;
    if (!summaries.some((a) => a.id === f.agentId)) return fail("design_no_project", "That chat isn't in a project"), true;
    send({ type: "ack", id: f.id, designId: d.id, contentRev: d.contentRev });
    if (DESIGN_AGENT === "pointer") send({ type: "design.activity", hostId: "fixture", designId: d.id, contentRev: d.contentRev, agentId: f.agentId, operationId: "op1", seq: 1, phase: "inspect", target: { selector: "#headline" } });
    if (DESIGN_AGENT === "review") {
      const viewports = [{ name: "desktop", width: 1280, height: 860 }, { name: "phone", width: 390, height: 844 }];
      send({ type: "design.review", id: "r1", agentId: f.agentId, designId: d.id, contentRev: d.contentRev, viewports, targets: ["#headline", ".nothing", "a"], deadline: Date.now() + 20_000 });
    }
  } else if (f.type === "design.reviewResult") {
    send({ type: "ack", id: f.id });
  } else if (f.type === "design.list") {
    let offset = 0;
    if (f.cursor) {
      const [version, at] = Buffer.from(String(f.cursor), "base64url").toString().split(":").map(Number);
      if (version !== s.version) return fail("design_conflict", "The library changed while loading"), true;
      offset = at;
    }
    const sorted = [...s.designs].sort((a, b) => b.updatedAt - a.updatedAt || a.id.localeCompare(b.id));
    const page = sorted.slice(offset, offset + DESIGN_PAGE);
    const more = offset + DESIGN_PAGE < sorted.length;
    send({ type: "design.list", id: f.id, catalogVersion: s.version, folders: s.folders, designs: page, ...(more ? { nextCursor: Buffer.from(`${s.version}:${offset + DESIGN_PAGE}`).toString("base64url") } : {}) });
  } else if (f.type === "design.get") {
    const d = design(f.designId);
    if (!d) return fail("design_not_found", "No such design"), true;
    send({ type: "design.get", id: f.id, design: d, document: Buffer.from(s.revisions.get(d.id)!.at(-1)!).toString("base64") });
  } else if (f.type === "design.import") {
    const origin = `${f.agentId}/${f.callId}`;
    if (!summaries.some((a) => a.id === f.agentId) || !/^(html|tu-t2$)/.test(String(f.callId ?? ""))) return fail("design_no_page", "That call rendered no page"), true;
    const known = design(s.origins.get(origin));
    if (known) return send({ type: "ack", id: f.id, designId: known.id, contentRev: known.contentRev, catalogVersion: s.version }), true;
    const id = `0194b3a0-0000-7000-8000-${String(s.nextId++).padStart(12, "0")}`;
    const at = Date.now();
    s.designs.push({ id, projectId: "p-zoes", folderId: null, title: "Imported page", contentRev: 1, originHostId: "fixture", createdAt: at, updatedAt: at });
    s.revisions.set(id, [designHtml("Imported page", "#fff", "#111")]);
    s.origins.set(origin, id);
    done({ designId: id, contentRev: 1 }, { designId: id, contentRev: 1 });
  } else if (f.type === "design.save") {
    const d = design(f.designId);
    if (!d) return fail("design_not_found", "No such design"), true;
    const bytes = Buffer.from(String(f.document ?? ""), "base64");
    if (bytes.length > 512 * 1024) return fail("design_too_large", "The page is over 512 KiB"), true;
    if (DESIGN_CONFLICT && !conflicted.has(d.id)) {
      // Another window saved first: the design moves on and this save, made on the old revision, is refused.
      conflicted.add(d.id);
      s.revisions.get(d.id)!.push(s.revisions.get(d.id)!.at(-1)!.replace("Temples, tea houses", "Shrines, tea houses"));
      d.contentRev++;
      d.updatedAt = Date.now();
      s.version++;
      changed({ designId: d.id, contentRev: d.contentRev });
    }
    if (f.expectedContentRev !== d.contentRev) return fail("design_conflict", "The design changed elsewhere"), true;
    s.revisions.get(d.id)!.push(bytes.toString());
    d.contentRev++;
    d.updatedAt = Date.now();
    done({ designId: d.id, contentRev: d.contentRev }, { designId: d.id, contentRev: d.contentRev });
  } else if (f.type === "design.folder.create") {
    const name = checkName(f.name);
    if (name === undefined) return true;
    if (!f.createId) return fail("design_invalid", "Missing createId"), true;
    const members = (f.designIds ?? []).map(design);
    if (members.includes(undefined)) return fail("design_not_found", "No such design"), true;
    if (stale()) return true;
    s.folders.push({ id: f.createId, name, createdAt: Date.now() });
    for (const d of members) d!.folderId = f.createId;
    done({ folderId: f.createId });
  } else if (f.type === "design.folder.rename") {
    const folder = s.folders.find((x) => x.id === f.folderId);
    if (!folder) return fail("design_not_found", "No such folder"), true;
    const name = checkName(f.name, folder.id);
    if (name === undefined || stale()) return true;
    folder.name = name;
    done({ folderId: folder.id });
  } else if (f.type === "design.folder.delete") {
    const folder = s.folders.find((x) => x.id === f.folderId);
    if (!folder) return fail("design_not_found", "No such folder"), true;
    if (stale()) return true;
    s.folders.splice(s.folders.indexOf(folder), 1);
    for (const d of s.designs) if (d.folderId === folder.id) d.folderId = null;
    done({ folderId: folder.id });
  } else if (f.type === "design.move") {
    const ids: string[] = f.designIds ?? [];
    if (!ids.length) return fail("design_invalid", "Pick at least one design"), true;
    if (ids.some((id) => !design(id))) return fail("design_not_found", "No such design"), true;
    const target = f.folderId ?? null;
    if (target !== null && !s.folders.some((x) => x.id === target)) return fail("design_invalid", "No such folder"), true;
    if (stale()) return true;
    for (const id of ids) design(id)!.folderId = target;
    done(target === null ? {} : { folderId: target });
  } else return false;
  return true;
};

// As pocketd's project.list, read from git when sent: each project's main worktree, then the tracked ones, oldest folder first.
// The worktrees made for subagents (delegate-*) carry Zoes's marker but stay out, as pocketd leaves out an agent's.
const gitOut = (cwd: string, ...args: string[]) => Bun.spawnSync(["git", "-C", cwd, ...args], { env: { ...process.env, HOME: home } }).stdout.toString();
// A folder that isn't a repository lists as its own main worktree.
const worktreesOf = (project: string) =>
  (gitOut(project, "worktree", "list", "--porcelain").trim() || `worktree ${project}`).split("\n\n").map((block, i) => ({
    path: block.match(/^worktree (.*)$/m)![1],
    branch: block.match(/^branch refs\/heads\/(.*)$/m)?.[1] ?? "",
    isMain: i === 0,
  }));
const born = (path: string) => { const ms = statSync(path, { throwIfNoEntry: false })?.birthtimeMs; return ms === undefined ? undefined : Math.floor(ms); };
const projectList = () => {
  const projects = process.env.FIXTURE_REGISTRY ? [...registered.keys()] : scenario.repos.map(repoPath);
  return JSON.stringify({
    type: "project.list",
    projects: [...projects.map((path) => ({
      path,
      worktrees: worktreesOf(path).filter((w) => (w.isMain || tracked.includes(w.path)) && ![...moveStates.values()].some(m=>m.state==="moved"&&m.sourceMachine===""&&m.sourcePath===w.path)).map((w) => ({ ...w, createdAt: born(w.path) })).sort((a, b) => +b.isMain - +a.isMain || (a.createdAt ?? 0) - (b.createdAt ?? 0)),
    })), ...(ONE_SIDEBAR ? [{ path: "//10-0-4-12/home/dev/code/app-android", worktrees: [{ path: "//10-0-4-12/home/dev/code/app-android", branch: "main", isMain: true }, { path: "//10-0-4-12/home/dev/code/app-android-holder", branch: "holder-crash", isMain: false }] }] : [])],
  });
};
// worktree.inspect and worktree.delete for this Mac's worktrees, by git; subagents' trees aren't followed.
const projectOf = (tree: string) => [...registered.keys(), ...scenario.repos.map(repoPath)].find((p) => worktreesOf(p).some((w) => w.path === tree));
const inspect = (tree: string) => {
  const branch = worktreesOf(projectOf(tree)!).find((w) => w.path === tree)!.branch;
  const dirty = gitOut(tree, "status", "--porcelain").split("\n").filter(Boolean).length;
  const lost = Number(gitOut(tree, "rev-list", "--count", "HEAD", "--not", ...(branch ? [`--exclude=${branch}`] : []), "--branches").trim());
  const terminals = sessions.filter((s) => s.cwd === tree || s.cwd.startsWith(`${tree}/`)).length;
  return { trees: [{ path: tree, branch, dirty, terminals }], lost, lostAnyway: 0 };
};
const deleteTree = (f: { path: string; deleteBranch?: boolean }) => {
  const project = projectOf(f.path)!;
  const branch = worktreesOf(project).find((w) => w.path === f.path)!.branch;
  git(project, "worktree", "remove", "--force", f.path);
  if (f.deleteBranch && branch) git(project, "branch", "-D", branch);
  if (tracked.includes(f.path)) tracked.splice(tracked.indexOf(f.path), 1);
};

type HostTarget = { kind: "alias"; name: string; port?: number; user?: string } | { kind: "address"; addr: string; port: number; user?: string; keyFile?: string };
type Host = { id: string; name: string; target: HostTarget; windows?: boolean; boat?: string; socket: string; link: { state: string; version?: string; uptime?: number; failure?: string } };
const hostEntry = (id: string, name: string, target: HostTarget, link: Host["link"]): Host => ({ id, name, target, socket: join(pocket, "hosts", `${id}.sock`), link });
const ONLINE = { state: "online", version: "1.4.2", uptime: 3 * 86_400 };
const hosts: Host[] = process.env.FIXTURE_MACHINES ? [
  hostEntry("m1", "M1", { kind: "address", addr: "m1.local", port: 22, user: "mingo" }, ONLINE),
  { ...hostEntry("pc", "PC", { kind: "address", addr: "100.122.31.113", port: 22, user: "mingogl" }, { state: "connecting" }), windows: true },
  hostEntry("linux", "Linux", { kind: "address", addr: "linux.local", port: 22, user: "mingo" }, ONLINE),
] : [
  hostEntry("devbox", ONE_SIDEBAR ? "vps" : "devbox", { kind: "alias", name: "devbox" }, ONLINE),
  hostEntry("10-0-4-12", ONE_SIDEBAR ? "build-box" : "10.0.4.12", { kind: "address", addr: "10.0.4.12", port: 2222, user: "dev" }, { state: "retrying", failure: "not_running" }),
  ...handoffHosts.slice(1).map((h) => hostEntry(h.id, h.id, { kind: "address", addr: h.id === "mac-mini" ? "100.67.254.9" : "gpu.local", port: 22, user: "mingo" }, ONLINE)),
  ...Array.from({ length: Number(process.env.FIXTURE_EXTRA_HOSTS ?? 0) }, (_, i) => hostEntry(`box-${i + 1}`, `box-${i + 1}`, { kind: "alias", name: `box-${i + 1}` }, { state: "retrying", failure: "not_running" })),
  ...(process.env.FIXTURE_BOAT ? [boatEntry("cloud-1", { state: "asleep" })] : []),
];
function boatEntry(id: string, link: Host["link"]): Host {
  return { ...hostEntry(id, id, { kind: "address", addr: "203.0.113.7", port: 22, user: "user" }, link), boat: `bx_${id}` };
}
const boatAccount = { connected: process.env.FIXTURE_BOAT === "on" };
const accountFrame = (id: string) =>
  JSON.stringify({ type: "boat.account", ...(id && { id }), connected: boatAccount.connected, ...(boatAccount.connected && { account: "mingo", plan: "trial", trial: true, balance: 14.8 }) });
const boatVerb = (ws: Ws, f: { type: string; id: string; hostId: string; name: string }) => {
  const ack = () => ws.send(JSON.stringify({ type: "ack", id: f.id }));
  const later = (hostId: string) => setTimeout(() => setLink(ws, hostId, ONLINE), 400);
  if (f.type === "boat.status") ws.send(accountFrame(f.id));
  if (f.type === "boat.signin") {
    ws.send(JSON.stringify({ type: "boat.signin", id: f.id, url: "https://boat.dev/api/boat/oauth2/authorize?fixture=1" }));
    setTimeout(() => {
      boatAccount.connected = true;
      ws.send(accountFrame(""));
    }, 1500);
  }
  if (f.type === "boat.signin.cancel") ack();
  if (f.type === "boat.disconnect") {
    boatAccount.connected = false;
    ws.send(accountFrame(f.id));
  }
  if (f.type === "boat.create") {
    const h = boatEntry(f.name, { state: "waking" });
    hosts.push(h);
    pushHost(ws, h, f.id);
    later(h.id);
  }
  if (f.type === "host.wake") {
    ack();
    setLink(ws, f.hostId, { state: "waking" });
    later(f.hostId);
  }
  if (f.type === "host.sleep") {
    ack();
    setLink(ws, f.hostId, { state: "asleep" });
  }
};
const pushHost = (ws: Ws, h: Host, id?: string) => ws.send(JSON.stringify({ type: "host.update", ...(id && { id }), host: h }));
const setLink = (ws: Ws, hostId: string, link: Host["link"]) => {
  const h = hosts.find((h) => h.id === hostId);
  if (h) pushHost(ws, Object.assign(h, { link }));
};
let hostsWs: Ws | undefined;
const hostVerb = (ws: Ws, f: { type: string; id: string; hostId: string; target: HostTarget; password: string; update: boolean }) => {
  const ack = () => ws.send(JSON.stringify({ type: "ack", id: f.id }));
  if (f.type === "host.list") ws.send(JSON.stringify({ type: "host.list", id: f.id, hosts }));
  if (f.type === "host.add") {
    const t = f.target;
    const taken = hosts.find((h) => JSON.stringify(h.target) === JSON.stringify(t));
    if (taken) return ws.send(JSON.stringify({ type: "error", id: f.id, code: "host_exists", message: `${taken.name} is already added` }));
    const name = t.kind === "alias" ? t.name : /^[\d.]+$/.test(t.addr) ? t.addr : t.addr.split(".")[0];
    const h = hostEntry(name.toLowerCase().replace(/[^a-z0-9]+/g, "-"), name, t, { state: "connecting" });
    hosts.push(h);
    pushHost(ws, h, f.id);
    const settle = process.env.FIXTURE_HOST_ADD;
    if (settle !== "connecting") setTimeout(() => setLink(ws, h.id, settle === "failed" ? { state: "failed", failure: "auth" } : ONLINE), 400);
  }
  if (f.type === "host.retry") {
    ack();
    if (f.hostId === "10-0-4-12") setLink(ws, f.hostId, { state: "failed", failure: process.env.FIXTURE_RECONNECT ?? "auth" });
  }
  if (f.type === "host.sign_in" && f.password === "hunter2") {
    ack();
    setLink(ws, f.hostId, ONLINE);
  } else if (f.type === "host.sign_in") ws.send(JSON.stringify({ type: "error", id: f.id, code: "host_ssh", detail: "auth", message: "Wrong password." }));
  if (f.type === "host.install") {
    ack();
    const fail = process.env.FIXTURE_HOST_INSTALL;
    const end =
      fail === "final"
        ? [{ kind: "error", text: "pocketd here runs from /Applications/Anywhere.app, which an update can't replace; update the Zoes app on this Mac instead", final: true }]
        : fail === "failed"
          ? [{ kind: "error", text: "pocketd didn't answer after starting" }]
          : [];
    for (const progress of [{ kind: "step", step: "detect" }, { kind: "step", step: "verify" }, ...end]) ws.send(JSON.stringify({ type: "host.progress", hostId: f.hostId, update: !!f.update, progress }));
  }
  if (f.type === "host.edit") {
    const h = hosts.find((h) => h.id === f.hostId);
    if (!h) return ws.send(JSON.stringify({ type: "error", id: f.id, code: "unknown_host", message: "That host isn't added" }));
    const taken = hosts.find((o) => o !== h && JSON.stringify(o.target) === JSON.stringify(f.target));
    if (taken) return ws.send(JSON.stringify({ type: "error", id: f.id, code: "host_exists", message: `${taken.name} is already added` }));
    Object.assign(h, { target: f.target, link: { state: "connecting" } });
    pushHost(ws, h, f.id);
    setTimeout(() => setLink(ws, h.id, ONLINE), 400);
  }
  if (f.type === "host.remove") {
    const at = hosts.findIndex((h) => h.id === f.hostId);
    if (at < 0) return ws.send(JSON.stringify({ type: "error", id: f.id, code: "unknown_host", message: "That host isn't added" }));
    if (process.env.FIXTURE_BOAT_DELETE === "fail" && hosts[at].boat) return ws.send(JSON.stringify({ type: "error", id: f.id, message: "boat: delete sandbox: 503" }));
    ack();
    hosts.splice(at, 1);
    ws.send(JSON.stringify({ type: "host.list", hosts }));
  }
};

// What pocketd says of each agent after Claude Code: its efforts, whether it plans, and what its chat driver does.
const THINKING = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
const EFFORTS: Partial<Record<Provider, string[]>> = { grok: ["low", "medium", "high", "xhigh"], pi: THINKING, omp: THINKING };
const provider = (id: Provider) => ({
  id, available: true, efforts: EFFORTS[id] ?? [], plan: ["opencode", "grok", "pi", "omp"].includes(id), neverAsks: ["pi", "omp"].includes(id) || undefined,
  chat: { interrupt: true, compact: ["codex", "pi", "omp"].includes(id), sendWhileWorking: id === "codex", subAgents: false, sendNow: false },
});

const ESC = "\x1b[";
const fg = (hex: string) => `${ESC}38;2;${parseInt(hex.slice(0, 2), 16)};${parseInt(hex.slice(2, 4), 16)};${parseInt(hex.slice(4, 6), 16)}m`;
const [GREEN, ORANGE, TEAL, DIM, RESET, BOLD, NORMAL] = [fg("18794e"), fg("ad5700"), fg("0e7c86"), fg("8b8b94"), `${ESC}0m`, `${ESC}1m`, `${ESC}22m`];
const HIGHLIGHT = `${ESC}48;2;251;237;212m`;
const box = (inner: string, pad: number) => `${ORANGE}  │ ${RESET}${inner}${ORANGE}${" ".repeat(pad)}│${RESET}`;
const CODEX = [
  `${GREEN}• ${RESET}${BOLD}Edited${NORMAL} hooks/use-restore-preview.ts ${DIM}(+28 −11)${RESET}`,
  `${GREEN}• ${RESET}${BOLD}Edited${NORMAL} components/terminal-view.tsx ${DIM}(+11 −5)${RESET}`,
  "",
  "The preview hook revealed the terminal as soon as the socket connected,",
  `before tmux had redrawn. It now waits for ${TEAL}useTerminalSettled()${RESET}, then snaps`,
  "the placeholder away.",
  "",
  `${ORANGE}• ${RESET}${BOLD}Run${NORMAL} pnpm test --filter app-android`,
  "",
  `${ORANGE}  ╭${"─".repeat(59)}╮${RESET}`,
  box(`${BOLD}Allow command?${NORMAL}`, 44),
  box(`${TEAL}$ pnpm test --filter app-android${RESET}`, 26),
  box("", 58),
  box(`${BOLD}${HIGHLIGHT}› 1. Yes${RESET}`, 50),
  box(`  2. Yes, always allow ${TEAL}pnpm test${RESET}`, 26),
  box("  3. No, tell Codex what to do differently", 16),
  `${ORANGE}  ╰${"─".repeat(59)}╯${RESET}`,
  `${DIM}  ⏎ confirm · esc cancel${RESET}`,
];
const ROWS = 37;
const screen = (id: string) => {
  if (id.startsWith("sh")) return "dev@fixture ~ % ";
  const body = scenario.agents.find((a) => a.id === id)?.term === "codex" ? CODEX : [];
  return `${ESC}?25l` + [...Array(ROWS - body.length).fill(""), ...body].join("\r\n");
};

const MIN = 60_000;
const AUTOMATIONS = [
  { id: "au1", name: "Morning PR review", prompt: "Review the pull requests opened since yesterday and leave comments on anything risky.", provider: "claude", folder: repoPath("app-android"), schedule: { kind: "days", days: [1, 2, 3, 4, 5], time: "09:00" }, enabled: true, nextRunAt: now + 19 * 60 * MIN },
  { id: "au2", name: "Dependency audit", prompt: "Check for outdated or vulnerable dependencies and open a summary.", provider: "codex", folder: repoPath("app-ios"), schedule: { kind: "days", days: [5], time: "17:00" }, enabled: true, nextRunAt: now + 3 * 24 * 60 * MIN },
  { id: "au3", name: "Flaky test triage", prompt: "Find tests that failed and passed on the same commit this week.", provider: "codex", folder: repoPath("app-hook"), schedule: { kind: "interval", everyMin: 120 }, enabled: true, nextRunAt: now + 97 * MIN },
  { id: "au4", name: "Weekly changelog", prompt: "Draft the changelog from merged pull requests.", provider: "claude", folder: repoPath("marketing"), schedule: { kind: "days", days: [1], time: "10:00" }, enabled: false, nextRunAt: 0 },
  // Made by a session's agent; the session "gone" is not in any scenario, so it reads as closed.
  { id: "au5", name: "Re-run tests on push", prompt: "Run the test suite and report what broke.", provider: "codex", folder: repoPath("app-android"), schedule: { kind: "webhook" }, enabled: true, createdBy: "fix", bound: "fix", webhook: true, webhookUrl: "http://127.0.0.1:47213/hooks/au5" },
  { id: "au6", name: "Nightly lint sweep", prompt: "Lint the repo and fix what is safe.", provider: "claude", folder: repoPath("app-ios"), schedule: { kind: "days", days: [1, 2, 3, 4, 5], time: "23:00" }, enabled: true, nextRunAt: now + 9 * 60 * MIN, createdBy: "gone", bound: "gone" },
];
const ticket = (id: string, title: string, state: string, status: string, ago: number, extra: Record<string, unknown> = {}) =>
  ({ id, number: +id.slice(1), title, prompt: `${title}.`, provider: "claude", folder: repoPath("app-android"), state, order: ago, status, createdAt: now - ago * 2 * MIN, changedAt: now - ago * MIN, ...extra });
const TICKETS = [
  ticket("t1", "Virtualize the Explorer tree", "todo", "", 40, { priority: 2, labels: ["Feature"] }),
  ticket("t2", "Retry the pocketd link with backoff", "todo", "", 41, { provider: "codex", priority: 3, labels: ["Infra"] }),
  ticket("t3", "Fix the scroll jump on resize in chat", "queued", "", 30, { priority: 1, labels: ["Bug"] }),
  ticket("t4", "Version the settings store", "queued", "", 31, { provider: "codex" }),
  ticket("t5", "Fold unchanged hunks in the diff", "live", "working", 3, { agentId: "split", terminalId: "split", worktree: "/tmp/wt/fold-hunks", priority: 2 }),
  ticket("t6", "Refresh the phone pairing QR", "live", "starting", 1, { provider: "codex", worktree: "/tmp/wt/pairing-qr" }),
  ticket("t7", "Trim scrollback under memory pressure", "live", "needsYou", 7, { agentId: "fix", terminalId: "fix", worktree: "/tmp/wt/trim-scrollback", priority: 1, labels: ["Bug"] }),
  ticket("t8", "Paste images from the clipboard", "live", "failed", 10, { provider: "codex", why: "cargo test failed in composer.rs", worktree: "/tmp/wt/paste-images", labels: ["Bug"] }),
  ticket("t9", "Rename groups inline in the sidebar", "live", "done", 4, { agentId: "crash", terminalId: "crash", worktree: "/tmp/wt/rename-groups" }),
  ticket("t10", "Keyboard navigation in Inbox", "live", "idle", 25, { agentId: "haptics", terminalId: "haptics", worktree: "/tmp/wt/inbox-keys" }),
  ticket("t11", "Reveal worktree in Finder", "closed", "idle", 15, { closedWhy: "merged", closedAt: now - 15 * MIN, worktree: "/tmp/wt/reveal" }),
  ticket("t12", "Try a denser session list", "closed", "idle", 150, { closedWhy: "closed", closedAt: now - 150 * MIN, worktree: "/tmp/wt/denser" }),
];
const boardMode = process.env.FIXTURE_BOARD;
const boardTickets = boardMode === "empty" ? [] : TICKETS;
let boardLimit = 4;
let nextTicket = 13;
const boardSnapshot = () => JSON.stringify({ type: "board", tickets: boardTickets, limit: boardLimit });
const ticketComments = new Map<string, { id: number; author: string; body: string; createdAt: number }[]>();
let nextComment = 1;
const commentRequests = new Set<string>();
if (process.env.FIXTURE_BOARD_COMMENTS) {
  ticketComments.set("t1", [
    { id: nextComment++, author: "Lena Okafor", body: "Please keep the current scroll position when the tree updates.", createdAt: now - 32 * MIN },
  ]);
}

function boardVerb(ws: Ws, frame: { type: string; id: string; ticket?: typeof TICKETS[number]; ticketId?: string; start?: boolean; limit?: number; column?: string; before?: string; expectedChangedAt?: number; body?: string }) {
  const reply = (ticketId?: string) => ws.send(JSON.stringify({ type: "ack", id: frame.id, ticketId }));
  const fail = (message: string) => ws.send(JSON.stringify({ type: "error", id: frame.id, message }));
  const id = frame.ticket?.id || frame.ticketId;
  const current = boardTickets.find((entry) => entry.id === id);
  const sendComments = (ticketId: string) => ws.send(JSON.stringify({ type: "board.comments", ticketId, comments: ticketComments.get(ticketId) ?? [] }));
  if (frame.type === "board.comments") {
    if (id) sendComments(id);
    return reply();
  }
  if (frame.type === "board.comment") {
    const body = frame.body?.trim();
    if (!current || !body) return fail("A ticket and a comment are required");
    if (!commentRequests.has(frame.id)) {
      commentRequests.add(frame.id);
      ticketComments.set(current.id, [...(ticketComments.get(current.id) ?? []), { id: nextComment++, author: "Lena Okafor", body, createdAt: Date.now() }]);
    }
    reply();
    return sendComments(current.id);
  }
  if (frame.expectedChangedAt != null && (!current || current.changedAt !== frame.expectedChangedAt || !["todo", "queued"].includes(current.state))) {
    return fail("This ticket has changed");
  }
  const queue = (entry: typeof TICKETS[number]) => {
    const busy = boardTickets.filter((item) => item.state === "live" && ["working", "starting", "needsYou"].includes(item.status)).length;
    entry.state = busy < boardLimit ? "live" : "queued";
    entry.status = entry.state === "live" ? "starting" : "";
  };
  if (frame.type === "board.save" && frame.ticket) {
    const draft = frame.ticket;
    if (!draft.title.trim() || !draft.prompt.trim()) return fail("A title and a prompt are required");
    if (id && !current) return fail("Ticket not found");
    const number = current?.number ?? nextTicket++;
    const written = current ?? ticket(`t${number}`, draft.title, "todo", "", 0);
    const saved = { ...draft, id: written.id, number: written.number, state: written.state, status: written.status, order: written.order, createdAt: written.createdAt, changedAt: Math.max(Date.now(), written.changedAt + 1) };
    Object.assign(written, saved);
    if (frame.start) queue(written);
    if (!current) boardTickets.push(written);
    reply(written.id);
  } else if (frame.type === "board.limit" && frame.limit) {
    boardLimit = frame.limit;
    reply();
  } else if (current) {
    switch (frame.type) {
      case "board.start": queue(current); break;
      case "board.move": {
        if (!["todo", "queued"].includes(current.state) || !frame.column || !["todo", "queued"].includes(frame.column)) {
          return fail("This ticket cannot move");
        }
        const column = boardTickets.filter((item) => item !== current && item.state === frame.column).sort((a, b) => a.order - b.order);
        const before = column.findIndex((item) => item.id === frame.before);
        if (frame.expectedChangedAt != null && frame.before && before < 0) return fail("The ticket order changed");
        column.splice(before < 0 ? column.length : before, 0, current);
        column.forEach((item, order) => { item.order = order; });
        current.state = frame.column;
        current.status = "";
        current.changedAt = Math.max(Date.now(), current.changedAt + 1);
        break;
      }
      case "board.close":
        Object.assign(current, { state: "closed", closedWhy: "closed", closedAt: Date.now(), previousState: current.state });
        break;
      case "board.reopen":
        Object.assign(current, { state: Reflect.get(current, "previousState") ?? "todo", closedWhy: "", closedAt: 0 });
        break;
      case "board.delete": boardTickets.splice(boardTickets.indexOf(current), 1); break;
      default: return fail("Unsupported Board action");
    }
    reply(current.id);
  } else {
    return fail("Ticket not found");
  }
  ws.send(boardSnapshot());
}
const run = (id: string, automationId: string, status: string, ago: number, why: string, summary: string, took = 0, agent = "") =>
  ({ id, automationId, status, trigger: why === "Run now" ? "manual" : "schedule", why, summary, startedAt: now - ago * MIN, finishedAt: took ? now - (ago - took) * MIN : 0, agentId: agent, terminalId: agent });
const RUNS = [
  run("r1", "au1", "waiting", 8, "Asked to run tests", "Wants to run pnpm test --filter app-android before commenting.", 0, "fix"),
  run("r2", "au3", "running", 3, "Every 2 hours", "Comparing 14 failures against the last 40 runs.", 0, "hook"),
  run("r3", "au3", "succeeded", 125, "Every 2 hours", "Found 2 flaky tests and filed notes.", 6),
  run("r4", "au2", "skipped", 150, "Mac asleep", ""),
  { ...run("r5", "au1", "succeeded", 26 * 60, "Weekdays 09:00", "Reviewed 3 pull requests; 1 needs a second look.", 12), access: "edits", worktree: repoPath("app-android") + "-wt/review-prs" },
  run("r6", "au3", "failed", 26 * 60 + 120, "Every 2 hours", "The test runner exited with status 1.", 2),
  run("r7", "au2", "succeeded", 50 * 60, "Run now", "No vulnerable dependencies.", 4),
  run("r8", "au4", "cancelled", 52 * 60, "Weekly, Monday 10:00", "Stopped before it finished.", 1),
];

// Two Claude Code logins, so a chat shows its account chip; the built-in one is unlabelled, as most are.
const usage = (session: number, week: number) => ({ session: { percent: session, resetsAt: now + 120 * MIN }, week: { percent: week, resetsAt: now + 4 * 1440 * MIN }, at: now });
const ACCOUNTS = [
  { id: "builtin", provider: "claude", email: "me@example.com", plan: "Max", signedIn: true, default: true, usage: usage(42, 72) },
  ...(process.env.FIXTURE_ONE_ACCOUNT ? [] : [{ id: "work", provider: "claude", label: "Work", email: "work@example.com", plan: "Team", signedIn: true, usage: usage(100, 64) }]),
  ...(process.env.FIXTURE_EXPIRED
    ? [
        { id: "old", provider: "claude", label: "Personal", email: "old@example.com", plan: "Pro", signedIn: true, expired: true },
        { id: "lapsed", provider: "claude", label: "Side", email: "lapsed@example.com", plan: "Pro", signedIn: true, expired: true, usage: { ...usage(30, 55), at: now - 90 * MIN, stale: true } },
      ]
    : []),
  ...antigravity(process.env.FIXTURE_ANTIGRAVITY),
];

function antigravity(state?: string) {
  const row = { id: "builtin", provider: "antigravity", default: true };
  switch (state) {
    case "usage": return [{ ...row, signedIn: true, usage: usage(100, 25) }];
    case "live": return [{ ...row, signedIn: true, usage: { week: { percent: 16.229522228240967, resetsAt: now + 7 * 1440 * MIN }, at: now } }];
    case "out": return [{ ...row, signedIn: false, usage: { at: now } }];
    case "old": return [{ ...row, signedIn: true, usage: { at: now }, error: "Update agy to 1.1.11 or later to see its usage" }];
    default: return [];
  }
}

// Each host's `stats`: readings one second apart per ask, from smooth waves, so captures are the same every run.
type Load = { cores: number; cpu: number; swing: number; memTotal: number; mem: number; system: string; machine: string; iface: string; volumes: { name: string; mount: string; used: number; total: number }[]; down: number; up: number; read: number; write: number;
  // The Machines design's own figures: memory by type in GiB, the GPU, the battery, how long it's been up, and the totals so far.
  parts?: [string, number, boolean?][]; pressure?: string; gpu?: { name: string; util: number; mem: number }; battery?: { pct: number; minutes: number; powerMw: number; health: number }; upSecs?: number; rx0?: number; tx0?: number; written0?: number };
const GB = 1e9;
const GIB = 2 ** 30;
const LOADS: Record<string, Load> = {
  here: { cores: 12, cpu: 31, swing: 6, memTotal: 36 * GIB, mem: 0.51, system: "macOS 15.6", machine: "Apple M3 Max", iface: "en0", volumes: [{ name: "root", mount: "/", used: 213 * GB, total: 494 * GB }], down: 1.2e6, up: 0.3e6, read: 8e6, write: 4e6 },
  devbox: { cores: 32, cpu: 89, swing: 5, memTotal: 128 * GIB, mem: 0.86, system: "Ubuntu 22.04.4 LTS", machine: "AMD EPYC 7543 32-Core Processor", iface: "enp5s0", volumes: [{ name: "root", mount: "/", used: 213 * GB, total: 467 * GB }, { name: "data", mount: "/data", used: 3060 * GB, total: 3651 * GB }], down: 45e6, up: 11e6, read: 150e6, write: 110e6 },
};
// The Machines design's This Mac, M1 and Linux.
if (process.env.FIXTURE_MACHINES) {
  LOADS.here = {
    cores: 12, cpu: 34, swing: 1.5, memTotal: 36 * GIB, mem: 30.8 / 36, system: "", machine: "Apple M3 Pro", iface: "en0", volumes: [{ name: "root", mount: "/", used: 612 * GB, total: 994 * GB }], down: 1.8e6, up: 0.24e6, read: 2.4e6, write: 1.1e6,
    parts: [["App", 18.6], ["Wired", 5.2], ["Compressed", 7], ["Cached", 3.9, true]], pressure: "normal", gpu: { name: "Apple M3 Pro", util: 14, mem: 2.1 * GIB },
    battery: { pct: 78, minutes: 252, powerMw: 14200, health: 92 }, rx0: 38.2 * GB, tx0: 6.1 * GB, written0: 4.8e12,
  };
  LOADS.m1 = {
    cores: 8, cpu: 27, swing: 1.5, memTotal: 16 * GIB, mem: 13.4 / 16, system: "macOS 27.0.1", machine: "", iface: "en0", volumes: [{ name: "root", mount: "/", used: 245 * GB, total: 494 * GB }], down: 0.42e6, up: 3.2e6, read: 0.9e6, write: 1.6e6,
    parts: [["App", 7.9], ["Wired", 2.6], ["Compressed", 2.9], ["Cached", 1.8, true]], pressure: "normal", gpu: { name: "Apple M1", util: 6, mem: 0.8 * GIB },
    upSecs: 7 * 86400 + 6 * 3600 + 12 * 60, rx0: 120 * GB, tx0: 41 * GB, written0: 2.2e12,
  };
  LOADS.linux = {
    cores: 8, cpu: 1, swing: 0.3, memTotal: Math.round(15.4 * GIB), mem: 3.1 / 15.4, system: "Omarchy", machine: "", iface: "wlan0", volumes: [{ name: "root", mount: "/", used: 410 * GB, total: 476 * GB }], down: 0.03e6, up: 0.012e6, read: 0.04e6, write: 0.12e6,
    parts: [["Used", 3.1], ["Cache", 6.2, true]], pressure: "unknown", upSecs: 14 * 3600 + 18 * 60, rx0: 18 * GB, tx0: 2.4 * GB, written0: 0.94e12,
  };
}
const readings: Record<string, { k: number; busy: number; user: number; total: number; rx: number; tx: number; rd: number; wr: number; cpu: Record<number, number>; nj: Record<number, number> }> = {};
const wave = (k: number, seed: number) => Math.sin(k / 4 + seed) * 0.6 + Math.sin(k / 1.7 + seed * 3) * 0.4;
const PROCS: [number, number, string, string, string, number][] = [
  [1, 0, "root", "systemd", "/sbin/init", 0.1], [212, 1, "root", "sshd", "sshd: /usr/sbin/sshd -D", 0], [480, 1, "dev", "pocketd", "/home/dev/.zoes/bin/pocketd serve", 1.2],
  [902, 480, "dev", "claude", "claude --resume data-pipeline", 14], [911, 902, "dev", "bash", "/bin/bash -c cargo build --release", 0], [913, 911, "dev", "cargo", "cargo build --release", 3],
  [920, 913, "dev", "rustc", "rustc --crate-name dedupe_shards --edition=2021 src/lib.rs", 380], [921, 913, "dev", "rustc", "rustc --crate-name shard_io --edition=2021 src/lib.rs", 290],
  [1004, 480, "dev", "codex", "codex exec --model gpt-6 refactor-loader", 9], [1011, 1004, "dev", "node", "node /home/dev/api/node_modules/.bin/vitest run", 120],
  [1200, 1, "dev", "python3", "python3 train.py --epochs 40 --batch 512", 1150], [1310, 1, "root", "dockerd", "/usr/bin/dockerd -H fd://", 2], [1402, 1, "messagebus", "dbus-daemon", "/usr/bin/dbus-daemon --system --address=systemd:", 0.1],
  [2554, 2, "root", "kworker/15:0", "", 0.1], [3051, 2, "root", "migration/19", "", 0.1],
];
// This Mac's: apps from their bundles, so Memory by App and Power by App group the helpers under them. The last column is mW.
const MAC_PROCS: [number, number, string, string, string, number, number][] = [
  [1, 0, "root", "launchd", "/sbin/launchd", 0.2, 0],
  [610, 1, "dev", "Google Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", 40, 210],
  [611, 610, "dev", "Google Chrome He", "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper (Renderer).app/Contents/MacOS/Google Chrome Helper (Renderer) --type=renderer", 90, 157],
  [720, 1, "dev", "Code", "/Applications/Visual Studio Code.app/Contents/MacOS/Electron", 55, 64],
  [721, 720, "dev", "Code Helper", "/Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper (Plugin)", 32, 41],
  [801, 1, "dev", "Terminal", "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal", 22, 86],
  [802, 801, "dev", "zsh", "-zsh", 0.1, 2],
  [880, 1, "dev", "Safari", "/Applications/Safari.app/Contents/MacOS/Safari", 18, 31],
  [905, 1, "dev", "zoom.us", "/Applications/zoom.us.app/Contents/MacOS/zoom.us", 12, 145],
  [960, 1, "dev", "pocketd", "/Users/dev/.zoes/bin/pocketd serve", 1.2, 9],
  [961, 960, "dev", "claude", "claude --resume data-pipeline", 14, 22],
  [1300, 1, "root", "WindowServer", "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer -daemon", 0, 0],
];
// The Machines design's This Mac: pid, parent, user, name, command, CPU%, RSS in GiB, mW; root's and the window server's are restricted.
const DESIGN_PROCS: [number, number, string, string, string, number, number, number][] = [
  [1, 0, "root", "launchd", "/sbin/launchd", 0, 0.02, 0], [412, 1, "mingo", "Zoes", "/Applications/Zoes.app/Contents/MacOS/Zoes", 9.4, 1.6, 2100],
  [418, 1, "mingo", "pocketd", "~/Library/Application Support/Zoes/pocketd", 1.2, 0.08, 40], [903, 418, "mingo", "claude", "claude --resume", 6.1, 0.42, 300],
  [911, 903, "mingo", "node", "node ./bin/mcp-server.js", 2.3, 0.21, 100], [1204, 1, "mingo", "Safari", "/Applications/Safari.app/Contents/MacOS/Safari", 4.8, 1.1, 1400],
  [1388, 1, "mingo", "Xcode", "/Applications/Xcode.app/Contents/MacOS/Xcode", 3.2, 2.4, 900], [1520, 1, "mingo", "Terminal", "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal", 0.8, 0.31, 300],
  [1531, 1520, "mingo", "zsh", "-zsh", 0, 0.01, 0], [96, 1, "_windowserver", "WindowServer", "/System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer", 0, 0.6, 0],
  [140, 1, "root", "mds_stores", "/System/Library/Frameworks/CoreServices.framework/mds_stores", 0, 0.3, 0],
];
function statsReading(host: string, procs: boolean) {
  const l = LOADS[host];
  const r = (readings[host] ??= { k: 0, busy: 0, user: 0, total: 0, rx: 0, tx: 0, rd: 0, wr: 0, cpu: {}, nj: {} });
  r.k++;
  const seed = Object.keys(LOADS).indexOf(host) + 1;
  const cpu = Math.min(99, Math.max(1, l.cpu + l.swing * wave(r.k, seed)));
  r.total += 100 * l.cores;
  r.busy += cpu * l.cores;
  r.user += cpu * l.cores * 0.7;
  r.rx += l.down * (1 + 0.5 * wave(r.k, seed + 1));
  r.tx += l.up * (1 + 0.4 * wave(r.k, seed + 2));
  r.rd += l.read * (1 + 0.6 * wave(r.k, seed + 3));
  r.wr += l.write * (1 + 0.6 * wave(r.k, seed + 4));
  const used = Math.round(l.memTotal * (l.mem + 0.005 * wave(r.k, seed)));
  const t = now + r.k * 1000;
  const parts = l.parts?.map(([name, gib, cache]) => ({ name, bytes: Math.round(gib * GIB * (cache ? 1 : 1 + 0.002 * wave(r.k, seed))), ...(cache && { cache }) }));
  const here = host === "here";
  const table: [number, number, string, string, string, number, number][] = here ? MAC_PROCS : PROCS.map((p) => [...p, 0]);
  const list = procs && here && process.env.FIXTURE_MACHINES
    ? DESIGN_PROCS.map(([pid, ppid, user, name, cmd, load, gib, mw]) => {
        r.cpu[pid] = (r.cpu[pid] ?? 0) + load * 10 * (1 + 0.1 * wave(r.k, pid));
        r.nj[pid] = (r.nj[pid] ?? 0) + mw * 1e6;
        const restricted = user === "root" || user === "_windowserver";
        const rss = restricted ? 0 : Math.round(gib * GIB);
        const app = cmd.startsWith("/") ? /([^/]+)\.app\/Contents\//.exec(cmd)?.[1] : undefined;
        return { pid, ppid, user, name, cmd, cpuMs: restricted ? 0 : Math.round(r.cpu[pid]), rss, start: now - pid * 1000, ...(mw && { energyNj: Math.round(r.nj[pid]) }), ...(rss && { footprint: rss }), ...(app && { app }), ...(restricted && { restricted }) };
      })
    : procs
    ? table.map(([pid, ppid, user, name, cmd, load, mw]) => {
        r.cpu[pid] = (r.cpu[pid] ?? 0) + load * 10 * (1 + 0.2 * wave(r.k, pid));
        r.nj[pid] = (r.nj[pid] ?? 0) + mw * 1e6 * (1 + 0.1 * wave(r.k, pid));
        const restricted = here && user === "root";
        const rss = restricted ? 0 : Math.round(load * (here ? 6e7 : 4e7) + pid * 1e5);
        const app = here && cmd.startsWith("/") ? /([^/]+)\.app\/Contents\//.exec(cmd)?.[1] : undefined;
        return { pid, ppid, user, name, cmd: cmd || `[${name}]`, cpuMs: restricted ? 0 : Math.round(r.cpu[pid]), rss, start: now - pid * 1000, ...(mw && { energyNj: Math.round(r.nj[pid]) }), ...(here && rss && { footprint: Math.round(rss * 0.8) }), ...(app && { app }), ...(restricted && { restricted }) };
      })
    : undefined;
  return {
    t, boot: l.parts ? (l.upSecs ? Math.floor(now / 1000) - l.upSecs : 0) : Math.floor(now / 1000) - 41 * 86400 - 9 * 3600, machine: l.machine, system: l.system, cores: l.cores,
    cpu: { busy: Math.round(r.busy), total: r.total, user: Math.round(r.user), system: Math.round(r.busy) - Math.round(r.user) }, load: [cpu / 10, cpu / 11, cpu / 12],
    mem: { total: l.memTotal, parts: parts ?? [{ name: "App", bytes: Math.round(used * 0.66) }, { name: host === "here" ? "Wired" : "Kernel", bytes: Math.round(used * 0.17) }, { name: "Compressed", bytes: Math.round(used * 0.17) }, { name: "Cached", bytes: Math.round(l.memTotal * 0.07), cache: true }], swapUsed: host === "here" ? 0 : Math.round(3.1 * GIB), swapTotal: host === "here" ? 0 : 16 * GIB, pressure: l.pressure ?? (host === "here" ? "normal" : "high") },
    disk: { read: Math.round(r.rd), written: Math.round(r.wr + (l.written0 ?? 0)), volumes: l.volumes },
    net: { iface: l.iface, rx: Math.round(r.rx + (l.rx0 ?? 416 * GB)), tx: Math.round(r.tx + (l.tx0 ?? 96.8 * GB)), ...(host === "devbox" && { tailnet: "100.71.30.9" }) },
    ...(l.gpu ? { gpu: { name: l.gpu.name, util: Math.round(l.gpu.util + 2 * wave(r.k, 5)), mem: Math.round(l.gpu.mem) } } : here && { gpu: { name: "Apple M3 Max", util: Math.round(50 + 30 * wave(r.k, 5)), mem: Math.round(1.69 * GIB) } }),
    ...(l.battery ? { battery: { ...l.battery, external: false, charging: false, powerMw: Math.round(l.battery.powerMw + 300 * wave(r.k, 6)) } } : here && !l.parts && { battery: { pct: 61, external: false, charging: false, minutes: 131, powerMw: Math.round(19500 + 1500 * wave(r.k, 6)), health: 76 } }),
    ...(list && { procs: list }),
  };
}

// The sockets of the desktop's line-JSON channel, to tell of terminals that appear while it runs.
const conns = new Set<Socket>();
let spawned = 0;
const ops = (c: Socket, first: Buffer) => {
  conns.add(c);
  c.on("close", () => conns.delete(c));
  let buf = "";
  const read = (raw: Buffer) => {
    const lines = (buf + raw.toString()).split("\n");
    buf = lines.pop()!;
    for (const line of lines.filter(Boolean)) {
      const op = JSON.parse(line);
      const reply = (msg: object) => c.write(JSON.stringify(msg) + "\n");
      if (op.op === "list") reply({ ev: "terminals", items: sessions });
      if (op.op === "status") reply({ ev: "status", status: { hostId: CLOUD_SESSIONS ? "fixture" : undefined, os: "darwin", caps: ["stats.v1"] } });
      if (op.op === "stats") reply({ ev: "stats", id: op.id, stats: statsReading("here", !!op.procs) });
      if (op.op === "accounts" || op.op === "accounts.usage") reply({ ev: "accounts", accounts: ACCOUNTS, autoSwitch: true });
      if (op.op === "attach") reply({ ev: "snapshot", id: op.id, cols: 140, rows: ROWS, data: Buffer.from(screen(op.id)).toString("base64") });
      if (op.op === "accounts.signin") {
        const id = `signin-${op.key}`;
        sessions.push({ id, cmd: "/bin/zsh", args: ["-l", "-c", `${op.key} auth login`], cwd: home, signin: true });
        reply({ ev: "spawned", id, text: op.id || "added" });
        announce();
      }
      if (typeof op.op === "string" && op.op.startsWith("voice.")) {
        if (process.env.FIXTURE_LOG) appendFileSync(process.env.FIXTURE_LOG.replace(/\.jsonl$/, "-voice.jsonl"), JSON.stringify(op) + "\n");
        const voice = process.env.FIXTURE_VOICE;
        if (op.op === "voice.check")
          reply(voice === "off" ? { ev: "error", error: "Sign in to Claude Code with a Claude.ai account to use voice" } : { ev: "ok" });
        else if (op.op === "voice.start")
          setTimeout(() => reply(voice === "fail" ? { ev: "error", error: "No audio detected from microphone." } : { ev: "ok" }), Number(process.env.FIXTURE_VOICE_START_MS ?? 300));
        else if (op.op === "voice.stop") reply({ ev: "ok", text: process.env.FIXTURE_VOICE_TEXT ?? "Refactor the login handler to use OAuth" });
        else reply({ ev: "ok" });
      }
      if (process.env.FIXTURE_LOG && ["input", "resize", "spawn", "close"].includes(op.op))
        appendFileSync(process.env.FIXTURE_LOG.replace(/\.jsonl$/, "-terminals.jsonl"), JSON.stringify({ ...op, ...(op.data && { data: Buffer.from(op.data, "base64").toString("latin1") }) }) + "\n");
      // A new terminal (a split, a new tab) is a shell with a prompt; input is echoed back as output.
      if (op.op === "spawn") {
        const id = `sh${++spawned}`;
        sessions.push({ id, cmd: "/bin/zsh", args: ["-l"], cwd: op.cwd ?? "/" });
        reply({ ev: "spawned", id });
        announce();
      }
      if (op.op === "input") reply({ ev: "output", id: op.id, data: op.data });
      // As pocketd: closing an agent's terminal ends the agent.
      if (op.op === "close") {
        const agent = summaries.find((s) => s.terminalId === op.id);
        if (agent && hostsWs) exit(hostsWs, agent.id);
        const i = sessions.findIndex((s) => s.id === op.id);
        if (i >= 0) {
          sessions.splice(i, 1);
          announce();
        }
      }
    }
  };
  read(first);
  c.on("data", read);
};
// pocketd serves the desktop's websocket and line JSON on one socket, told apart by the first byte.
createServer((c) =>
  c.once("data", (first: Buffer) => {
    if (Date.now() < downUntil) return c.destroy();
    if (first[0] !== 0x47) return ops(c, first);
    const ws = createConnection(port, "127.0.0.1");
    ws.write(first);
    c.pipe(ws).pipe(c);
  }),
).listen(join(pocket, "pocketd.sock"));

// devbox's folders, by path: a folder holds its names (a trailing / marks one), a file its text.
// devbox's /home/dev/shots holds the app's pixel icons, the images FIXTURE_CHAT=host-images shows.
const hostImage = (path = "") => {
  const name = path.match(/^\/home\/dev\/shots\/(\w+\.png)$/)?.[1];
  const file = name && join(import.meta.dir, "../../packages/desktop/crates/theme/assets/pixel", name);
  return file && statSync(file, { throwIfNoEntry: false }) ? readFileSync(file) : undefined;
};
const HOST_FILES: Record<string, string[] | string> = {
  "/": ["etc/", "home/", "opt/"],
  "/etc": ["hostname"],
  "/etc/hostname": "devbox\n",
  "/opt": [],
  "/home": ["dev/"],
  "/home/dev": [".bashrc", ".ssh/", "code/", "Downloads/", "Library/", "notes.md"],
  "/home/dev/Library": Array.from({ length: 2000 }, (_, i) => `item-${String(i).padStart(4, "0")}${i % 3 ? "/" : ""}`),
  "/home/dev/.bashrc": 'export PATH="$HOME/.cargo/bin:$PATH"\nalias gs="git status"\n',
  "/home/dev/.ssh": ["config"],
  "/home/dev/.ssh/config": "Host github.com\n  IdentityFile ~/.ssh/id_ed25519\n",
  "/home/dev/Downloads": [],
  "/home/dev/notes.md": "# Notes\n\n- set up the build box\n- clone app-android here\n",
  "/home/dev/code": ["api/", "app/", "app-ios/", "scratch/", "todo.txt"],
  "/home/dev/code/app-ios": [".git/", "Sources/", "Package.swift"],
  "/home/dev/code/app-ios/.git": ["HEAD", "config"],
  "/home/dev/code/app-ios/.git/HEAD": "ref: refs/heads/main\n",
  "/home/dev/code/app-ios/.git/config": '[remote "origin"]\n\turl = git@github.com:acme/app-ios.git\n',
  "/home/dev/code/app-ios/Sources": [],
  "/home/dev/code/app-ios/Package.swift": "// swift-tools-version:5.9\n",
  "/home/dev/code/todo.txt": "try the relay idea\n",
  "/home/dev/code/scratch": ["try.sh"],
  ...(process.env.FIXTURE_BACK_HOST ? { [BACK_THREAD]: [".git/"] } : {}),
  "/home/dev/code/scratch/try.sh": "#!/bin/sh\necho hi\n",
  "/home/dev/code/api": [".git/", "cmd/", "go.mod"],
  "/home/dev/code/api/.git": ["HEAD", "config"],
  "/home/dev/code/api/.git/HEAD": "ref: refs/heads/develop\n",
  "/home/dev/code/api/.git/config": '[remote "origin"]\n\turl = git@github.com:acme/api.git\n',
  "/home/dev/code/api/cmd": [],
  "/home/dev/code/api/go.mod": "module github.com/acme/api\n\ngo 1.23\n",
  "/home/dev/code/app": [".git/", "node_modules/", "src/", "package.json", "README.md"],
  "/home/dev/code/app/.git": ["HEAD", "config"],
  "/home/dev/code/app/.git/HEAD": "ref: refs/heads/main\n",
  "/home/dev/code/app/.git/config": '[core]\n\tbare = false\n[remote "origin"]\n\turl = https://github.com/acme/app.git\n',
  "/home/dev/code/app/node_modules": [],
  "/home/dev/code/app/src": ["main.ts"],
  "/home/dev/code/app/src/main.ts": 'import { start } from "./server";\n\nstart({ port: 8080 });\n',
  "/home/dev/code/app/package.json": '{\n  "name": "app",\n  "private": true,\n  "scripts": { "dev": "vite" }\n}\n',
  "/home/dev/code/app/README.md": "# app\n\nThe web app.\n\n## Develop\n\n\tpnpm install\n\tpnpm dev\n",
};
const HOST_LOGIN = "/home/dev/code/app-ios-login";
if (process.env.FIXTURE_HOST_GH) Object.assign(HOST_FILES, { [HOST_LOGIN]: [".git", "Sources/"], [`${HOST_LOGIN}/.git`]: [], [`${HOST_LOGIN}/Sources`]: [] });
if (ONE_SIDEBAR) {
  HOST_FILES["/home/dev/code/app-android"] = [".git/", "README.md"];
  HOST_FILES["/home/dev/code/app-android/.git"] = [];
  HOST_FILES["/home/dev/code/app-android-search"] = [".git/", "README.md"];
  HOST_FILES["/home/dev/code/app-android-search/.git"] = [];
}
const hostEntryOf = (dir: string, name: string) => {
  const folder = name.endsWith("/");
  const path = `${dir === "/" ? "" : dir}/${name.replace(/\/$/, "")}`;
  const body = HOST_FILES[path];
  return { name: name.replace(/\/$/, ""), dir: folder, size: typeof body === "string" ? body.length : 0, mtime: now - 3 * 3_600_000, ignored: name === "node_modules/" };
};
// What git prints in a devbox repository, for the commands the new-session page and the sidebar run.
const hostGit = ([, , dir, ...args]: string[]) => {
  if (!Array.isArray(HOST_FILES[`${dir}/.git`])) return null;
  const run = args.join(" ");
  const at = Math.floor(now / 1000);
  const login = process.env.FIXTURE_HOST_GH && dir.startsWith("/home/dev/code/app-ios") ? `worktree ${HOST_LOGIN}\nHEAD ${"1".repeat(40)}\nbranch refs/heads/fix/login\n\n` : "";
  if (ONE_SIDEBAR && run.startsWith("worktree list") && dir.startsWith("/home/dev/code/app-android")) return `worktree /home/dev/code/app-android\nHEAD ${"0".repeat(40)}\nbranch refs/heads/main\n\nworktree /home/dev/code/app-android-search\nHEAD ${"1".repeat(40)}\nbranch refs/heads/${process.env.FIXTURE_MOVE === "moved" ? "refactor/fold" : "search-all"}\n\n${stageTree()}`;
  if (run.startsWith("worktree list")) return `worktree ${dir === HOST_LOGIN ? "/home/dev/code/app-ios" : dir}\nHEAD ${"0".repeat(40)}\nbranch refs/heads/main\n\n${login}`;
  if (run === "rev-parse --abbrev-ref HEAD") return dir === HOST_LOGIN ? "fix/login\n" : "main\n";
  if (run.startsWith("for-each-ref") && run.endsWith(" refs/heads")) return run.includes("committerdate:unix") ? `${at} main\n${at - 86_400} develop\n` : "main\ndevelop\n";
  return "";
};
let prViews = 0;
// The worktree a running move stages on devbox, listed while it opens; and devbox's agent websockets, to tell them.
let moveStage: string | null = null;
const devboxSockets = new Set<Ws>();
// Starts devbox's "moved" in the worktree a move placed it in, as pocketd opens the moved session, and tells devbox's connections.
let movedTo: (path: string) => void = () => {};
// pocketd leaves its marker in the git folder of each worktree it makes.
const markMade = (tree: string) => {
  const dir = `/home/dev/code/app-android/.git/worktrees/${tree.split("/").pop()}`;
  HOST_FILES[`${tree}/.git`] = `gitdir: ${dir}\n`;
  HOST_FILES[`${dir}/anywhere`] = "";
};
const stageTree = () => (moveStage ? `worktree ${moveStage}\nHEAD ${"2".repeat(40)}\nbranch refs/heads/refactor/fold\n\n` : "");
const stageEntry = () => (moveStage ? [{ path: moveStage, branch: "refactor/fold", isMain: false }] : []);
const hostGhAs = (login: string, cwd: string, args: string[]) => {
  const hidden = { code: 1, stderr: "GraphQL: Could not resolve to a Repository with the name 'acme/app-ios'. (repository)\n" };
  const run = args.join(" ");
  if (run === "--version") return { stdout: "gh version 2.81.0 (2026-01-01)\n" };
  if (run.startsWith("repo view")) return login === "work" ? { stdout: '{"viewerPermission":"WRITE"}' } : hidden;
  if (run.startsWith("pr view") && cwd === HOST_LOGIN && login === "work" && process.env.FIXTURE_HOST_GH_LIMIT && prViews++ >= Number(process.env.FIXTURE_HOST_GH_LIMIT)) {
    return { code: 1, stderr: "GraphQL: API rate limit already exceeded for user ID 1.\n" };
  }
  if (run.startsWith("pr view") && cwd === HOST_LOGIN) {
    const pr = { number: 42, title: "Fix login on devbox", url: "https://github.com/acme/app-ios/pull/42", state: "OPEN", isDraft: false, statusCheckRollup: [], headRefOid: "1".repeat(40), baseRefName: "main" };
    return login === "work" ? { stdout: JSON.stringify(pr) } : hidden;
  }
  if (run.startsWith("api graphql")) return login === "work" ? { stdout: '{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[]}}}}}' } : hidden;
  return { code: 1, stderr: `no pull requests found for branch "main"\n` };
};
const AUTH_STATUS = "github.com\n  ✓ Logged in to github.com account me (keyring)\n  - Active account: true\n  ✓ Logged in to github.com account work (keyring)\n  - Active account: false\n";
const hostGh = (cwd: string, argv: string[]) => {
  if (argv[0] === "gh") return hostGhAs("me", cwd, argv.slice(1));
  if (argv[0] === "sh" && argv[2]?.startsWith("gh auth status")) return { stdout: AUTH_STATUS };
  if (argv[0] === "sh" && argv[2]?.includes("gh auth token") && argv[4] === "gh") return hostGhAs(["me", "work"].includes(argv[3]) ? argv[3] : "me", cwd, argv.slice(5));
  return null;
};
// What a handoff left on devbox, for evidence: the worktree's branch, commits and changes, Zoes's marker, and the conversation moved there.
const handoffState = (tree: string) => {
  const sh = (argv: string[], cwd = tree) => new TextDecoder().decode(Bun.spawnSync(argv, { cwd, env: { ...process.env, HOME: devHome } }).stdout).trim();
  const gitdir = sh(["git", "rev-parse", "--absolute-git-dir"]);
  const conv = sh(["sh", "-c", "find .codex -name '*.jsonl' | head -1"], devHome);
  return [`## ${tree.replace(devHome, "~devbox")}`, `branch: ${sh(["git", "symbolic-ref", "--short", "HEAD"])}`, sh(["git", "log", "--oneline", "-3"]), "status:", sh(["git", "status", "--short"]), `marker: ${statSync(join(gitdir, "anywhere"), { throwIfNoEntry: false }) ? "yes" : "no"}`, `conversation: ${conv}`, (conv ? readFileSync(join(devHome, conv), "utf8").replaceAll(dir, "<scratch>") : ""), `worktrees:\n${sh(["git", "worktree", "list"]).replaceAll(dir, "<scratch>")}`].join("\n") + "\n";
};
// devbox as a real folder: what pocketd's exec and fs ops do there, with its agents' sign-in faked. False for an op it leaves to the rest.
let dropped = false;
type HandoffOp = { op: string; path: string; cwd: string; argv: string[]; env?: string[]; data: string; stdin?: string; parents: boolean; recursive: boolean; offset?: number; max?: number; names?: string[]; roots?: string[]; name?: string };
// fs.find's walk: the first file under dir named like glob, following links.
const findUnder = (dir: string, glob: RegExp, seen = new Set<string>()): string | undefined => {
  let real: string;
  try { real = realpathSync(dir); } catch { return undefined; }
  if (seen.has(real)) return undefined;
  seen.add(real);
  const dirs: string[] = [];
  for (const name of readdirSync(dir)) {
    const path = `${dir}/${name}`;
    const st = statSync(path, { throwIfNoEntry: false });
    if (st?.isDirectory()) dirs.push(path);
    else if (st && glob.test(name)) return path;
  }
  for (const d of dirs) {
    const found = findUnder(d, glob, seen);
    if (found) return found;
  }
};
const handoffOp = (op: HandoffOp, reply: (msg: object) => void, h = handoffHosts[0]) => {
  const b64 = (s: string | Uint8Array) => Buffer.from(s).toString("base64");
  const fail = (e: unknown) => reply({ ev: "error", error: String((e as Error).message ?? e) });
  const caps = ["exec.v1", "fs.v1", "fork.history.v1", ...(process.env.FIXTURE_HANDOFF_OUTDATED ? [] : ["fs.append.v1", "host.portable.v1"])];
  if (op.op === "status") reply({ ev: "status", status: { hostId: h.id, os: h.os, arch: "arm64", userHome: h.home, shell: "/bin/bash", name: h.id, caps } });
  else if (op.op === "exec" && ["codex", "claude"].includes(op.argv[0])) {
    const out = op.argv[0] === "claude" ? JSON.stringify({ loggedIn: true, projectsDirectory: join(h.home, ".claude", "projects") }) : "Logged in using ChatGPT";
    reply(h.signedOut ? { ev: "exec", code: 1, stderr: b64("Not logged in\n") } : { ev: "exec", stdout: b64(out) });
  } else if (op.op === "exec") {
    const env = Object.fromEntries((op.env ?? []).map((kv) => [kv.slice(0, kv.indexOf("=")), kv.slice(kv.indexOf("=") + 1)]));
    const r = Bun.spawnSync(op.argv, { cwd: op.cwd, stdin: op.stdin ? Buffer.from(op.stdin, "base64") : undefined, env: { ...process.env, HOME: h.home, GIT_CONFIG_NOSYSTEM: "1", ...env } });
    reply({ ev: "exec", code: r.exitCode, stdout: b64(r.stdout), stderr: b64(r.stderr) });
  } else if (op.op === "fs.stat") {
    try {
      const st = statSync(op.path);
      reply({ exists: true, dir: st.isDirectory(), size: st.size, mtime: Math.floor(st.mtimeMs) });
    } catch {
      reply({ exists: false });
    }
  } else if (op.op === "fs.mkdir") {
    try { mkdirSync(op.path, { recursive: op.parents }); reply({}); } catch (e) { fail(e); }
  } else if (op.op === "fs.write" && process.env.FIXTURE_HANDOFF_SEND_FAILS && /\/\.(zoes|anywhere)\/handoff\//.test(op.path)) reply({ ev: "error", error: "no space left on device" });
  else if (op.op === "fs.write" && process.env.FIXTURE_HANDOFF_OFFLINE && !dropped && /\/\.(zoes|anywhere)\/handoff\//.test(op.path)) {
    dropped = true;
    if (hostsWs) setLink(hostsWs, h.id, { state: "retrying", failure: "dropped" });
    setTimeout(() => reply({ ev: "error", error: "connection closed" }), 300);
    setTimeout(() => hostsWs && setLink(hostsWs, h.id, ONLINE), Number(process.env.FIXTURE_HANDOFF_OFFLINE));
  }
  else if (op.op === "fs.write") {
    try { writeFileSync(op.path, Buffer.from(op.data, "base64")); reply({}); } catch (e) { fail(e); }
  } else if (op.op === "fs.remove") {
    try { rmSync(op.path, { recursive: op.recursive }); reply({}); } catch (e) { fail(e); }
  } else if (op.op === "fs.read") {
    try {
      const all = readFileSync(op.path);
      const from = op.offset ?? 0;
      const part = all.subarray(from, op.max ? from + op.max : undefined);
      reply({ data: b64(part), size: all.length, truncated: all.length > from + part.length });
    } catch (e) { fail(e); }
  } else if (op.op === "fs.append") {
    try { appendFileSync(op.path, Bun.zstdDecompressSync(Buffer.from(op.data, "base64"))); reply({}); } catch (e) { fail(e); }
  } else if (op.op === "fs.list") {
    try {
      reply({ entries: readdirSync(op.path).map((name) => {
        const st = statSync(join(op.path, name));
        return { name, dir: st.isDirectory(), size: st.size, mtime: Math.floor(st.mtimeMs) };
      }) });
    } catch (e) { fail(e); }
  } else if (op.op === "env.get") reply({ values: {} });
  else if (op.op === "fs.realpath") {
    try { reply({ path: realpathSync(op.path) }); } catch (e) { fail(e); }
  } else if (op.op === "fs.find") {
    const glob = new RegExp(`^${(op.name ?? "").replace(/[.+^${}()|[\]\\]/g, "\\$&").replaceAll("*", ".*")}$`);
    reply({ path: (op.roots ?? []).map((r) => findUnder(r, glob)).find(Boolean) ?? "" });
  } else return false;
  return true;
};
// The Machines design's M1 and Linux answer status and stats on their sockets.
if (process.env.FIXTURE_MACHINES) {
  mkdirSync(join(pocket, "hosts"), { recursive: true });
  for (const [id, os] of [["m1", "darwin"], ["linux", "linux"]]) {
    createServer((c) => {
      let buf = "";
      c.on("data", (raw: Buffer) => {
        if (!buf && raw[0] === 0x47) return c.destroy();
        const lines = (buf + raw.toString()).split("\n");
        buf = lines.pop()!;
        for (const line of lines.filter(Boolean)) {
          const op = JSON.parse(line);
          const reply = (msg: object) => c.write(JSON.stringify({ id: op.id, ...msg }) + "\n");
          if (op.op === "status") reply({ ev: "status", status: { hostId: id, os, arch: "arm64", userHome: "/home/mingo", shell: "/bin/zsh", name: id, caps: ["exec.v1", "fs.v1", "stats.v1"] } });
          else if (op.op === "stats") reply({ ev: "stats", stats: statsReading(id, !!op.procs) });
          else if (op.op === "list") reply({ ev: "terminals", items: [] });
          else reply({ ev: "error", error: `${op.op} isn't in the fixture` });
        }
      });
    }).listen(join(pocket, "hosts", `${id}.sock`));
  }
}
if (process.env.FIXTURE_HOST_FILES) {
  let statusFails = Number(process.env.FIXTURE_HOST_STATUS_FAILS ?? 0);
  mkdirSync(join(pocket, "hosts"), { recursive: true });
  createServer((c) => {
    let buf = "";
    c.on("data", (raw: Buffer) => {
      // The desktop's websocket to the host's pocketd is served only with FIXTURE_HOST_AGENTS; without it the desktop retries on its own.
      if (!buf && raw[0] === 0x47) {
        if (!process.env.FIXTURE_HOST_AGENTS) return c.destroy();
        const ws = createConnection(port + 1, "127.0.0.1");
        ws.write(raw);
        return c.removeAllListeners("data").pipe(ws).pipe(c);
      }
      const lines = (buf + raw.toString()).split("\n");
      buf = lines.pop()!;
      for (const line of lines.filter(Boolean)) {
        const op = JSON.parse(line);
        if (process.env.FIXTURE_LOG) appendFileSync(process.env.FIXTURE_LOG.replace(/\.jsonl$/, "-devbox.jsonl"), JSON.stringify({ t: Date.now(), ...op, ...(op.data && { data: `${Buffer.from(op.data, "base64").length} bytes` }) }) + "\n");
        const send = (msg: object) => c.write(JSON.stringify({ id: op.id, ...msg }) + "\n");
        const reply = (msg: object) => (process.env.FIXTURE_HOST_DELAY_MS ? setTimeout(() => send(msg), Number(process.env.FIXTURE_HOST_DELAY_MS)) : send(msg));
        if (process.env.FIXTURE_HANDOFF && handoffOp(op, reply)) continue;
        const body = HOST_FILES[op.path];
        const image = hostImage(op.path);
        let gh: ReturnType<typeof hostGh> = null;
        if (op.op === "status" && statusFails > 0) statusFails--, reply({ ev: "error", error: "pocketd is starting" });
        else if (op.op === "status") reply({ ev: "status", status: { hostId: "devbox", os: "linux", arch: "arm64", userHome: "/home/dev", shell: "/bin/bash", name: "devbox", caps: ["exec.v1", "fs.v1", ...(process.env.FIXTURE_STATS_OLD ? [] : ["stats.v1"])] } });
        else if (op.op === "stats") reply({ ev: "stats", stats: statsReading("devbox", !!op.procs) });
        else if (op.op === "fs.list" && Array.isArray(body)) reply({ entries: body.map((n) => hostEntryOf(op.path, n)) });
        else if (op.op === "fs.read" && image) reply({ data: image.toString("base64"), size: image.length });
        else if (op.op === "fs.stat" && image) reply({ exists: true, dir: false, size: image.length });
        else if (op.op === "fs.read" && typeof body === "string") reply({ data: Buffer.from(body).toString("base64") });
        else if (op.op === "fs.stat") reply({ exists: body !== undefined, dir: Array.isArray(body), size: typeof body === "string" ? body.length : 0 });
        else if (op.op === "fs.mkdir") (HOST_FILES[op.path] ??= []), reply({});
        else if (op.op === "fs.write" && process.env.FIXTURE_HOST_WRITE_FAILS && op.path.includes("/attachments/")) reply({ ev: "error", error: "no space left on device" });
        else if (op.op === "fs.write") (HOST_FILES[op.path] = Buffer.from(op.data, "base64").toString("latin1")), reply({});
        else if (op.op === "exec" && op.argv[3] === "clone") {
          if (process.env.FIXTURE_CLONE_DONE) reply({ ev: "exec", stdout: "" });
        } else if (op.op === "exec" && (gh = process.env.FIXTURE_HOST_GH ? hostGh(op.cwd, op.argv) : null)) {
          const { code = 0, stdout = "", stderr = "" } = gh;
          reply({ ev: "exec", code, stdout: Buffer.from(stdout).toString("base64"), stderr: Buffer.from(stderr).toString("base64") });
        } else if (op.op === "exec") {
          const out = hostGit(op.argv);
          reply(out === null ? { ev: "exec", code: 128, stderr: Buffer.from("fatal: not a git repository\n").toString("base64") } : { ev: "exec", stdout: Buffer.from(out).toString("base64") });
        } else if (ONE_SIDEBAR && op.op === "attach") reply({ ev: "snapshot", cols: 140, rows: ROWS, data: "" });
        else if (ONE_SIDEBAR && ["detach", "resize"].includes(op.op)) reply({});
        else if (op.op === "list") hostConns.add(c), reply({ ev: "terminals", items: hostTerms });
        else if (op.op === "accounts" || op.op === "accounts.usage") reply({ ev: "accounts", accounts: ONE_SIDEBAR ? ACCOUNTS : [] });
        else reply({ ev: "error", error: `${op.op} isn't in the fixture` });
      }
    });
  }).listen(join(pocket, "hosts", "devbox.sock"));
  // The other handoff hosts serve only their files, exec and an empty terminal list; their agents' websocket isn't faked.
  for (const h of handoffHosts.slice(1))
    createServer((c) => {
      let buf = "";
      c.on("data", (raw: Buffer) => {
        if (!buf && raw[0] === 0x47) return c.destroy();
        const lines = (buf + raw.toString()).split("\n");
        buf = lines.pop()!;
        for (const line of lines.filter(Boolean)) {
          const op = JSON.parse(line);
          const send = (msg: object) => c.write(JSON.stringify({ id: op.id, ...msg }) + "\n");
          const reply = (msg: object) => (process.env.FIXTURE_HOST_DELAY_MS ? setTimeout(() => send(msg), Number(process.env.FIXTURE_HOST_DELAY_MS)) : send(msg));
          if (handoffOp(op, reply, h)) continue;
          if (op.op === "list") reply({ ev: "terminals", items: [] });
          else if (op.op === "accounts" || op.op === "accounts.usage") reply({ ev: "accounts", accounts: [] });
          else reply({ ev: "error", error: `${op.op} isn't in the fixture` });
        }
      });
    }).listen(join(pocket, "hosts", `${h.id}.sock`));
}

// devbox's terminals: one per agent it starts, announced to each connection that listed them.
const hostTerms: { id: string; cmd: string; args: string[]; cwd: string; local: string }[] = ONE_SIDEBAR ? [{ id: "search", cmd: "claude", args: [], cwd: "/home/dev/code/app-android-search", local: "" }] : [];
const hostConns = new Set<{ write(s: string): unknown }>();
if (process.env.FIXTURE_HOST_AGENTS) {
  const log = process.env.FIXTURE_LOG?.replace(/\.jsonl$/, "-devbox-ws.jsonl");
  const agents: typeof summaries = ONE_SIDEBAR ? [{ ...summaries[0], id: "search", terminalId: "search", cwd: "/home/dev/code/app-android-search", title: process.env.FIXTURE_MOVE === "moved" ? summaries[0].title : "Search sessions on every machine", status: "idle", chatOnly: true }] : [];
  let locals: { id: string; project: string; name: string }[] = [];
  let backThreads = process.env.FIXTURE_BACK_HOST ? [BACK_THREAD] : [];
  movedTo = (path) => {
    agents.push({ ...summaries[0], id: "moved", terminalId: "moved", cwd: path, status: "idle", chatOnly: true });
    hostTerms.push({ id: "moved", cmd: "claude", args: [], cwd: path, local: "" });
    hostConns.forEach((c) => c.write(JSON.stringify({ ev: "terminals", items: hostTerms }) + "\n"));
    devboxSockets.forEach((d) => d.send(JSON.stringify({ type: "agent.list", agents })));
  };
  Bun.serve({
    port: port + 1,
    fetch: (req, server) => (server.upgrade(req) ? undefined : new Response("devbox")),
    websocket: {
      message(ws, raw) {
        const f = JSON.parse(raw.toString());
        if (log) appendFileSync(log, raw + "\n");
        if (f.type === "hello") {
          devboxSockets.add(ws as unknown as Ws);
          ws.send(JSON.stringify({ type: "hello.ok", id: f.id, serverId: "devbox", hostname: "devbox", protocolVersion: 3, caps: ["scopes.v1", "summary.v2", "access.v1", "workspace.v1", ...(ONE_SIDEBAR ? ["project-setup.v1"] : []), ...(process.env.FIXTURE_REGISTRY ? ["registry.v2"] : []), ...(process.env.FIXTURE_HOST_LOCALS ? ["locals.v1"] : [])], protocol: { min: 3, max: 3 }, scopes: SCOPES, host: { tailnet: false, keepingAwake: true } }));
          ws.send(JSON.stringify({ type: "agent.list", agents }));
          if (ONE_SIDEBAR) ws.send(JSON.stringify({ type: "agent.providers", providers: ["claude", "codex", "pi"].map(id => ({ id, available: true })) }));
          if (process.env.FIXTURE_HOST_LOCALS) ws.send(JSON.stringify({ type: "local.list", locals }));
          if (process.env.FIXTURE_REGISTRY) ws.send(JSON.stringify({ type: "registry.list", projects: backThreads.map((path) => ({ id: path, path, repo: {} })), tracked: [], settings: registrySettings }));
          // Without worktrees.v1: devbox lists its worktrees but can't delete them.
          const listed = [...hostProjects.filter((p) => p.startsWith("//devbox/")).map((p) => p.slice("//devbox".length)), ...backThreads];
          const login = (path: string) => ONE_SIDEBAR && path === "/home/dev/code/app-android" ? [{ path: "/home/dev/code/app-android-search", branch: process.env.FIXTURE_MOVE === "moved" ? "refactor/fold" : "search-all", isMain: false }, ...stageEntry()] : (process.env.FIXTURE_HOST_GH && path === "/home/dev/code/app-ios" ? [{ path: HOST_LOGIN, branch: "fix/login", isMain: false }] : []);
          ws.send(JSON.stringify({ type: "project.list", projects: listed.map((path) => ({ path, worktrees: [{ path, branch: "main", isMain: true }, ...login(path)] })) }));
        }
        if (ONE_SIDEBAR && (f.type === "project.setup" || f.type === "project.unbundle")) {
          if (typeof f.id !== "string") return ws.send(JSON.stringify({ type: "error", id: "", message: "Malformed message" }));
          const send = (type: string, fields: object) => ws.send(JSON.stringify({ type, requestId: f.requestId, ...fields }));
          ["connect", "clone", "checkout"].forEach(step => send("project.setup.progress", { step, state: "waiting" }));
          send("project.setup.progress", { step: "connect", state: "now" });
          setTimeout(() => {
            if (process.env.FIXTURE_SETUP === "deny") return send("project.setup.failed", { step: "connect", kind: "no-access", reason: "Repository not found." });
            send("project.setup.progress", { step: "connect", state: "done" });
            send("project.setup.progress", { step: "clone", state: "now" });
            if (process.env.FIXTURE_SETUP === "steps") return;
            setTimeout(() => {
              send("project.setup.progress", { step: "clone", state: "done", bytes: 14680064 });
              send("project.setup.progress", { step: "checkout", state: "done" });
              const path = (f.path || "~/code/marketing").replace(/^~\//, "/home/dev/");
              HOST_FILES[path] = [".git/"];
              HOST_FILES[`${path}/.git`] = [];
              if (!hostProjects.includes(`//devbox${path}`)) hostProjects.push(`//devbox${path}`);
              send("project.setup.done", { projectId: "setup-project", path });
              ws.send(JSON.stringify({ type: "project.list", projects: hostProjects.filter(p => p.startsWith("//devbox/")).map(p => ({ path: p.slice("//devbox".length), worktrees: [{ path: p.slice("//devbox".length), branch: "main", isMain: true }] })) }));
            }, 700);
          }, 150);
        }
        if (f.type === "project.remove") backThreads = backThreads.filter((p) => p !== f.path);
        if (f.type.startsWith("project.")) ws.send(JSON.stringify({ type: "ack", id: f.id }));
        const timed = process.env.FIXTURE_MOVE_RUN ? "moved" : "search";
        if ((process.env.FIXTURE_MOVE === "moved" || process.env.FIXTURE_MOVE_RUN) && f.type === "agent.timeline" && f.agentId === timed) {
          const items = stamp(timed, firstChat).filter(i => f.beforeSeq == null || i.seq < f.beforeSeq);
          ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: timed, ...paged(items, f.limit) }));
        }
        if (process.env.FIXTURE_HOST_LOCALS && f.type.startsWith("local.")) {
          if (f.type === "local.create") locals.push({ id: f.localId, project: f.project, name: f.name });
          if (f.type === "local.rename") locals = locals.map((l) => (l.id === f.localId ? { ...l, name: f.title } : l));
          if (f.type === "local.delete") locals = locals.filter((l) => l.id !== f.localId);
          ws.send(JSON.stringify({ type: "ack", id: f.id }));
          ws.send(JSON.stringify({ type: "local.list", locals }));
        }
        if (f.type === "agent.create") {
          const { project, provider, prompt, checkout, fork } = f.spec;
          const id = `devbox-${f.requestId}`;
          const cwd = process.env.FIXTURE_HANDOFF ? (checkout?.worktree ?? project) : project;
          const conversation = process.env.FIXTURE_HANDOFF ? { providerSessionId: process.env.FIXTURE_HANDOFF_NO_HISTORY ? undefined : fork ? `${fork}-fork` : `new-${f.requestId}` } : {};
          agents.push({ ...summaries[0], id, terminalId: id, title: prompt ?? "New session", cwd, provider, status: "idle", pinned: false, chatOnly: true, createdAt: Date.now(), updatedAt: Date.now(), ...conversation });
          if (process.env.FIXTURE_HANDOFF) {
            hostTerms.push({ id, cmd: provider, args: [], cwd, local: "" });
            hostConns.forEach((c) => c.write(JSON.stringify({ ev: "terminals", items: hostTerms }) + "\n"));
          }
          if (process.env.FIXTURE_HANDOFF && process.env.FIXTURE_LOG) writeFileSync(join(dirname(process.env.FIXTURE_LOG), "devbox-state.txt"), handoffState(cwd));
          ws.send(JSON.stringify({ type: "agent.creating", id: f.id, requestId: f.requestId, terminalId: id, cwd, setup: false }));
          ws.send(JSON.stringify({ type: "agent.list", agents }));
          ws.send(JSON.stringify({ type: "agent.created", id: f.id, requestId: f.requestId, agentId: id }));
          if (prompt) item(ws, id, { id: `u-${Date.now()}`, kind: "user", text: prompt });
          if (process.env.FIXTURE_HANDOFF && fork && conversation.providerSessionId) handoffTurns.forEach((t, i) => item(ws, id, { id: `h-${i}`, kind: t.kind, text: t.text }));
        }
      },
    },
  });
}

if (CLOUD_SESSIONS) {
  const projects = new Map([["/home/dev/code/app-android", "git@github.com:mingo023/app-android.git"]]);
  const agents: typeof summaries = [];
  const cloudCaps = ["scopes.v1", "summary.v2", "terminal.v1", ...(process.env.FIXTURE_CLOUD_OLD ? [] : ["workspace.v1"]), "registry.v2", "project-setup.v1", "access.v1"];
  Bun.serve({
    hostname: "127.0.0.1", port: cloudPort,
    tls: { key: Bun.file(cloudKey), cert: Bun.file(cloudCert) },
    fetch(req, server) {
      if (req.headers.get("Authorization") !== `Bearer ${cloudToken}`) return new Response("Unauthorized", { status: 401 });
      return server.upgrade(req) ? undefined : new Response("WebSocket required", { status: 400 });
    },
    websocket: {
      message(ws, raw) {
        const f = JSON.parse(raw.toString());
        appendFileSync(join(pocket, "cloud-frames.jsonl"), raw + "\n");
        const send = (type: string, fields: object) => {
          const reply = JSON.stringify({ type, ...fields });
          appendFileSync(join(pocket, "cloud-replies.jsonl"), reply + "\n");
          ws.send(reply);
        };
        const terminals = () => send("terminal.list", { terminals: agents.map(a => ({ id: a.terminalId, cwd: a.cwd, title: a.provider, agentId: a.id, cols: 120, rows: 36 })) });
        const listed = () => send("project.list", { projects: [...projects.keys()].map(path => ({ path, worktrees: [{ path, branch: "main", isMain: true }, ...agents.filter(a => a.cwd.startsWith(path + "-")).map(a => ({ path: a.cwd, branch: a.cwd.slice(path.length + 1), isMain: false }))] })) });
        const malformed = () => send("error", { id: typeof f.id === "string" ? f.id : "", message: "Malformed message" });
        if (typeof f.id !== "string" || !f.id) return malformed();
        const registry = () => send("registry.list", { projects: [...projects].map(([path, origin]) => ({ id: path, path, origin, repo: {} })), tracked: [], settings: registrySettings });
        if (f.type === "hello") {
          send("hello.ok", { id: f.id, protocolVersion: 3, caps: cloudCaps.filter(c => f.caps?.includes(c)), scopes: SCOPES, version: "fixture" });
          registry();
          send("project.list", { projects: [...projects.keys()].map(path => ({ path, worktrees: [{ path, branch: "main", isMain: true }] })) });
          send("agent.providers", { providers: ["claude", "codex", "pi"].map(id => ({ id, available: true })) });
          return send("agent.list", { agents });
        }
        if (!SCOPES.includes("owner")) return send("error", { id: f.id, code: "access_not_allowed", message: "Owner required" });
        if (["branch.list", "account.list"].includes(f.type) && !cloudCaps.includes("workspace.v1")) return malformed();
        if (f.type === "terminal.list") return terminals();
        if (f.type === "branch.list") {
          if (!projects.has(f.tree)) return send("error", { id: f.id, code: "not_a_tree", message: "Unknown project" });
          return send("branch.list", { id: f.id, current: "main", local: [{ name: "main", at: 1790000000 }], remote: [{ name: "origin/main", at: 1790000000 }] });
        }
        if (f.type === "account.list") return send("account.list", { id: f.id, accounts: ["claude", "codex"].map(provider => ({ id: "builtin", provider, name: provider, signedIn: !process.env.FIXTURE_CLOUD_SIGNED_OUT, isDefault: true })) });
        if (f.type === "project.setup") {
          if (typeof f.requestId !== "string" || !f.requestId || typeof f.origin !== "string" || typeof f.path !== "string") return malformed();
          if (process.env.FIXTURE_SETUP === "deny") return send("project.setup.failed", { requestId: f.requestId, step: "connect", kind: "no-access", reason: "Repository not found." });
          for (const step of ["connect", "clone", "checkout"]) send("project.setup.progress", { requestId: f.requestId, step, state: "done" });
          const path = f.path.replace(/^~\//, "/home/dev/");
          projects.set(path, f.origin);
          registry();
          return send("project.setup.done", { requestId: f.requestId, projectId: path, path });
        }
        if (f.type === "agent.create") {
          if (typeof f.requestId !== "string" || !projects.has(f.spec?.project) || !f.spec?.provider || !f.spec?.checkout) return malformed();
          const id = `cloud-${f.requestId}`;
          const cwd = f.spec.checkout.new ? `${f.spec.project}-${f.spec.checkout.new.name}` : f.spec.project;
          agents.push({ ...summaries[0], id, terminalId: id, title: f.spec.prompt || "New session", provider: f.spec.provider, cwd, status: "idle", chatOnly: true, createdAt: Date.now(), updatedAt: Date.now() });
          send("agent.creating", { id: f.id, requestId: f.requestId, terminalId: id, cwd, setup: false });
          send("agent.list", { agents });
          listed();
          terminals();
          return send("agent.created", { id: f.id, requestId: f.requestId, agentId: id, terminalId: id });
        }
        if (f.type === "agent.timeline") return send("agent.timeline", { id: f.id, agentId: f.agentId, items: [{ id: "cloud-user", agentId: f.agentId, seq: 1, ts: Date.now(), kind: "user", text: "Search sessions on every machine" }], maxSeq: 1, hasOlder: false });
        if (f.type === "skills.list") return send("skills.list", { id: f.id, provider: f.provider, account: f.account, project: f.project, commands: [] });
        if (f.type === "agent.commands") return send("agent.commands", { id: f.id, agentId: f.agentId, commands: [] });
        if (f.type === "agent.mcp") return send("agent.mcp", { id: f.id, agentId: f.agentId, servers: [] });
        if (f.type === "agent.delegations") return send("agent.delegations", { id: f.id, agentId: f.agentId, items: [] });
        if (f.type === "registry.list") return registry();
        if (["agent.providers", "agent.view", "agent.seen", "project.set", "worktree.track"].includes(f.type)) return send("ack", { id: f.id });
        return send("error", { id: f.id, message: "Unknown fixture verb" });
      },
    },
  });
}

type Ws = { send(msg: string): unknown };
const mcpServers = new Map<string, { name: string; status: string; scope: string; error?: string }[]>();
const streams = new Map<string, ReturnType<typeof setInterval>>();
// Stamped now, as pocketd stamps a live item, so the desktop matches a sent prompt to its echo.
const item = (ws: Ws, agentId: string, it: Item) => ws.send(JSON.stringify({ type: "agent.stream", agentId, epoch: 1, item: { ...stamp(agentId, [it])[0], ts: Date.now() } }));
// The seq a rewind took the chat agent's timeline back to before.
const cutFrom = new Map<string, number>();
const turnCommits = new Map<number, { start: string; end: string; files: number; added: number; removed: number }>();
// Each prompt's turn as pocketd keeps it: two commits under no ref, the first on the last one's end, each changing the fold and adding a file.
const checkpointTurns = (agentId: string) => {
  const a = scenario.agents.find((a) => a.id === agentId);
  if (!CHECKPOINTS || !a) return [];
  const top = cwd(a);
  const prompts = (held.get(agentId) ?? []).filter((i: any) => i.kind === "user" && !i.parentToolUseId);
  let base = gitOut(top, "rev-parse", "HEAD").trim();
  return prompts.map((p: any, n: number) => {
    let c = turnCommits.get(p.seq);
    if (!c) {
      const script = `set -e
export GIT_INDEX_FILE="$(mktemp)"
git read-tree "$1"
start=$(git commit-tree "$(git write-tree)" -p "$1" -m start)
fold=$( (git show "$1:src/fold.rs" 2>/dev/null || true; for i in $(seq 1 $(( $2 * 3 + 2 ))); do echo "    // turn $2, step $i"; done) | git hash-object -w --stdin)
made=$(printf 'pub fn turn_%s() {}\n' "$2" | git hash-object -w --stdin)
git update-index --add --cacheinfo "100644,$fold,src/fold.rs" --cacheinfo "100644,$made,src/turn_$2.rs"
end=$(git commit-tree "$(git write-tree)" -p "$start" -m end)
echo "$start $end"
git diff --numstat "$start" "$end"`;
      const out = Bun.spawnSync(["sh", "-c", script, "sh", base, String(n + 1)], { cwd: top, env: { ...process.env, HOME: home } }).stdout.toString().trim().split("\n");
      const [start, end] = out[0].split(" ");
      const stats = out.slice(1).map((l) => l.split("\t").map(Number));
      c = { start, end, files: stats.length, added: stats.reduce((t, x) => t + x[0], 0), removed: stats.reduce((t, x) => t + x[1], 0) };
      turnCommits.set(p.seq, c);
    }
    base = c.end;
    return { itemSeq: p.seq, top, start: c.start, end: c.end, files: c.files, added: c.added, removed: c.removed, status: "captured", at: p.ts };
  });
};
const update = (ws: Ws, agentId: string, status: string) => {
  const s = summaries.find((s) => s.id === agentId);
  if (s) ws.send(JSON.stringify({ type: "agent.update", agent: { ...withRemote(s), status, updatedAt: Date.now() } }));
};
// As pocketd's Registry.Remove: one update to closed, then the agent is gone from every list.
const exit = (ws: Ws, agentId: string) => {
  clearInterval(streams.get(agentId));
  streams.delete(agentId);
  remoteURLs.delete(agentId);
  update(ws, agentId, "closed");
  const i = summaries.findIndex((s) => s.id === agentId);
  if (i >= 0) summaries.splice(i, 1);
};
// As pocketd's SetConversation on /clear: the timeline starts over, the summary's resets moves, then the new conversation streams.
const clear = (ws: Ws, agentId: string) => {
  clearInterval(streams.get(agentId));
  streams.delete(agentId);
  commands.delete(agentId);
  const s = summaries.find((s) => s.id === agentId);
  if (s) s.resets += 1;
  update(ws, agentId, "idle");
  item(ws, agentId, { id: `clear-u-${Date.now()}`, kind: "user", text: "Start over: why does the build fail on a clean checkout?" });
  item(ws, agentId, { id: `clear-a-${Date.now()}`, kind: "assistant", text: "The build script reads `gen/schema.rs`, which only exists after `cargo xtask codegen` has run once. A clean checkout skips that step, so the include fails." });
  item(ws, agentId, { id: `clear-r-${Date.now()}`, kind: "result", ok: true, durationMs: 2400, usage: { inputTokens: 3000, outputTokens: 90 } });
};
// As Claude's /compact: it works a while with nothing in the timeline, then the compaction lands.
const compact = (ws: Ws, agentId: string) => {
  update(ws, agentId, "working");
  setTimeout(() => {
    item(ws, agentId, { id: `c-${Date.now()}`, kind: "compact", trigger: "manual" });
    update(ws, agentId, "idle");
  }, 4000);
};
// As pocketd restarting mid-turn: the agent works on, but resets starts over at 0 and the timeline holds nothing until it writes again.
const restart = (ws: Ws, agentId: string) => {
  clearInterval(streams.get(agentId));
  streams.delete(agentId);
  remoteURLs.delete(agentId);
  const s = summaries.find((s) => s.id === agentId);
  if (s) s.resets = 0;
  update(ws, agentId, "working");
  setTimeout(() => reply(ws, agentId), 3000);
};
// The prompts sent mid-reply, which Claude takes once the reply's step ends, by agent.
const steers = new Map<string, string[]>();
let userSeq = 0;
const steerLater = (agentId: string, text: string) => steers.set(agentId, [...(steers.get(agentId) ?? []), text]);
// As Claude: a command sent mid-turn waits for the turn to end.
const commands = new Map<string, string[]>();
const runCommands = (ws: Ws, agentId: string) => {
  for (const text of commands.get(agentId) ?? []) {
    item(ws, agentId, { id: `u-${Date.now()}-${++userSeq}`, kind: "user", text });
    item(ws, agentId, { id: `r-${Date.now()}-${userSeq}`, kind: "result", ok: true, durationMs: 0 });
  }
  commands.delete(agentId);
};
// Claude takes the prompts steered together as one, joined by newlines.
const takeSteers = (ws: Ws, agentId: string) => {
  const texts = steers.get(agentId);
  steers.delete(agentId);
  if (texts) takeTurn(ws, agentId, texts.join("\n") + (process.env.FIXTURE_STEER_WAKE ? "\nDelegated task t1 reached a terminal state.\n\nTask result: docs checked." : ""));
  return !!texts;
};
const REPLY = "The transcript jumped because a finished tool's row grew by its output before the list measured it. Rows now keep their height until the next frame measures them, so the list stays pinned to the bottom while text streams in.";
const CODE_REPLY = "The fold in Rust:\n\n```rust\npub fn fold(items: &[Item]) -> Vec<Row> {\n    let mut rows = Vec::with_capacity(items.len());\n    for item in items {\n        match item.kind.as_str() {\n            \"tool\" => push_tool(&mut rows, item),\n            \"text\" => rows.push(Row::Text { id: item.id.clone() }),\n            _ => rows.push(Row::from(item)),\n        }\n    }\n    rows.dedup_by(|a, b| a.id() == b.id());\n    rows\n}\n```\n\nRows keep their ids, so the list keeps its place.";
// As pocketd's queue: a prompt sent with the queue mode while the agent works waits here, and the next turn takes it once the agent is idle.
// A user's Stop holds the user's entries until their next prompt and drops the notices pocketd sent on its own.
type Entry = { id: string; text: string; origin: string; state: string; order: number };
const queues = new Map<string, Entry[]>();
let entrySeq = 0;
const publish = (ws: Ws, agentId: string, reply?: { type: string; id: string }) => ws.send(JSON.stringify({ type: reply?.type ?? "queue.update", ...(reply && { id: reply.id }), agentId, entries: queues.get(agentId) ?? [] }));
const enqueue = (ws: Ws, agentId: string, text: string) => {
  const list = queues.get(agentId) ?? [];
  list.push({ id: `e${++entrySeq}`, text, origin: "user", state: "pending", order: Math.max(0, ...list.map((e) => e.order)) + 1 });
  queues.set(agentId, list);
  publish(ws, agentId);
};
const take = (ws: Ws, agentId: string, id?: string) => {
  const list = queues.get(agentId) ?? [];
  const next = id ? list.find((e) => e.id === id) : list.filter((e) => e.state === "pending").sort((a, b) => a.order - b.order)[0];
  if (!next) return undefined;
  queues.set(agentId, list.filter((e) => e !== next));
  publish(ws, agentId);
  return next;
};
const release = (ws: Ws, agentId: string) => {
  const list = queues.get(agentId) ?? [];
  if (!list.some((e) => e.state === "held")) return;
  list.forEach((e) => e.state === "held" && (e.state = "pending"));
  publish(ws, agentId);
};
const hold = (ws: Ws, agentId: string) => {
  const list = (queues.get(agentId) ?? []).filter((e) => e.origin === "user");
  list.forEach((e) => (e.state = "held"));
  queues.set(agentId, list);
  publish(ws, agentId);
};
// What a turn does with a prompt once pocketd lets it run.
const takeTurn = (ws: Ws, agentId: string, text: string) => {
  item(ws, agentId, { id: `u-${Date.now()}-${++userSeq}`, kind: "user", text });
  reply(ws, agentId);
};
// `chunks` chunks 30ms apart into one item, as pocketd streams a reply.
const reply = (ws: Ws, agentId: string, text = REPLY, chunks = Number(process.env.FIXTURE_CHUNKS) || 40) => {
  const words = text.split(" ");
  const [id, seq] = [`a-${Date.now()}`, (seqs.get(agentId) ?? 0) + 1];
  seqs.set(agentId, seq);
  update(ws, agentId, "working");
  const task = taskOf(agentId);
  if (task?.settledAt) {
    Object.assign(task, { status: "working", summary: undefined, settledAt: undefined });
    ws.send(JSON.stringify({ type: "delegation.update", agentId: task.parentId, delegation: task }));
  }
  clearInterval(streams.get(agentId));
  let n = 0;
  const timer = setInterval(() => {
    n += 1;
    const part = words.slice(0, Math.ceil((words.length * n) / chunks)).join(" ");
    ws.send(JSON.stringify({ type: "agent.stream", agentId, epoch: 1, item: { id, seq, ts: Date.now(), kind: "assistant", text: part } }));
    if (n < chunks) return;
    clearInterval(timer);
    streams.delete(agentId);
    if (takeSteers(ws, agentId)) return;
    item(ws, agentId, { id: `r-${Date.now()}`, kind: "result", ok: true, durationMs: 1200, usage: { inputTokens: 12000, outputTokens: 180 } });
    update(ws, agentId, "idle");
    runCommands(ws, agentId);
    if (task?.status === "working") {
      Object.assign(task, { status: "completed", summary: text, settledAt: Date.now() });
      ws.send(JSON.stringify({ type: "delegation.update", agentId: task.parentId, delegation: task }));
    }
    const queued = take(ws, agentId);
    if (queued) takeTurn(ws, agentId, queued.text);
  }, 30);
  streams.set(agentId, timer);
};
// As pocketd's orchestrator: the agent delegates three tasks, each a session of its own, and what they report comes back as deliveries in its timeline.
type Task = { environmentId?: string; machineName?: string; placedAuto?: boolean; resultBranch?: string; taskId: string; parentId: string; childId: string; title: string; agent: string; model?: string; status: string; summary?: string; error?: string; question?: string; createdAt: number; settledAt?: number };
const tasks = new Map<string, Task[]>();
const taskOf = (childId: string) => [...tasks.values()].flat().find((t) => t.childId === childId);
const childTimelines = new Map<string, Item[]>();
const childItems = new Map<string, Item[]>();
const ALL_TASKS: [string, Provider, string, string][] = [
  ["Write the tests", "codex", "gpt-5.5", "Write unit tests for the login redirect in src/auth/redirect.ts."],
  ["Review the diff", "claude", "claude-sonnet-5-5", "Review the diff on this branch and list what could break."],
  ["Update the docs", "opencode", "opencode/big-pickle", "Update docs/auth.md for the new redirect behaviour."],
];
// FIXTURE_DELEGATE_ONE=1: one task with a long title, which finishes; every task of the chat is settled and its panel offers Clear.
// FIXTURE_DELEGATE_MANY=<n>: n tasks (3 at least), more than the chat has room for. Past the first three, every third finishes, every fifth asks, and the rest keep working.
const MANY = Number(process.env.FIXTURE_DELEGATE_MANY ?? 0);
const MORE = ["Profile the diff highlighter", "Virtualize the Explorer tree", "Port the board verbs", "Fix the sidebar hover flicker", "Bump the tree-sitter grammars", "Audit reduce-transparency fallbacks", "Trace the git refresh on Linux"];
const many = (i: number): (typeof ALL_TASKS)[number] => (i < 3 ? ALL_TASKS[i] : [`${MORE[i % MORE.length]} ${i}`, ALL_TASKS[i % 3][1], ALL_TASKS[i % 3][2], "Take this one in your own worktree."]);
const SHARE = !!process.env.FIXTURE_SHARE_WORK;
const TASKS = SHARE ? [
 ["Run the Linux tests", "claude", "claude-sonnet-5-5", "Run the Linux tests"],
 ["Check the UI", "claude", "claude-sonnet-5-5", "Check the UI"],
 ["Desktop tests", "claude", "claude-sonnet-5-5", "Desktop tests"],
 ["Review the diff", "codex", "gpt-5.5", "Review the diff"],
] as typeof ALL_TASKS : process.env.FIXTURE_DELEGATE_ONE ? [["Review the diff on this branch and list what could break", ALL_TASKS[1][1], ALL_TASKS[1][2], ALL_TASKS[1][3]] as (typeof ALL_TASKS)[number]] : MANY ? Array.from({ length: Math.max(MANY, 3) }, (_, i) => many(i)) : ALL_TASKS;
if (conversation) {
  const parent = summaries.find((s) => s.id === CHAT_AGENT)!;
  const total = conversation === "many" || conversation === "popover" ? 48 : 3;
  const questions: (string | undefined)[] = [
    "The repo has both Jest and Vitest configs. Which one should the new tests use?",
    "Should the review cover the light theme as well or focus on contrast in dark mode?",
    "Should the documentation include the override for worktrees with a custom theme?",
  ];
  const list = Array.from({ length: total }, (_, i) => {
    const [title, provider, model, brief] = many(i);
    const childId = `${parent.id}-conversation-${i}`;
    const taskId = `${childId}-task`;
    const question = i === 0 || conversation === "popover" ? questions[i] : undefined;
    const working = !!question || (total > 3 && i >= 3 && i <= 5);
    const status = working ? "working" : i % 4 === 2 ? "failed" : "completed";
    const workState = question ? "needsYou" : working ? "working" : "done";
    const createdAt = now - (90 + i * 11) * 1000;
    const settledAt = working ? 0 : now - (20 + i) * 1000;
    const task: Task = { taskId, parentId: parent.id, childId, title, agent: provider, model, status, question, createdAt, settledAt };
    sessions.push({ id: childId, cmd: provider, args: [], cwd: parent.cwd });
    summaries.push({
      ...parent, id: childId, terminalId: childId, title, provider, model, chatOnly: true, parent: parent.id,
      relationship: "subagent", status: workState, failed: status === "failed",
      delegation: { taskId, status, workState }, createdAt, updatedAt: settledAt || now,
    } as (typeof summaries)[number]);
    const items: Item[] = [{ id: `${childId}-brief`, kind: "user", text: brief }];
    if (question) items.push({ id: `${childId}-question`, kind: "assistant", text: question });
    childItems.set(childId, items);
    childTimelines.set(childId, stamp(childId, items));
    return task;
  });
  tasks.set(parent.id, list);
}
const announce = () => conns.forEach((c) => c.write(JSON.stringify({ ev: "terminals", items: sessions }) + "\n"));
const setTask = (ws: Ws, t: Task, patch: Partial<Task>) => {
  Object.assign(t, patch);
  const child = summaries.find((s) => s.id === t.childId);
  if (child) {
    const phase = t.status === "completed" ? "done" : t.status === "failed" ? "done" : t.question ? "needsYou" : "working";
    Object.assign(child, { status: phase, failed: t.status === "failed", delegation: { taskId: t.taskId, status: t.status, workState: phase }, updatedAt: Date.now() });
    ws.send(JSON.stringify({ type: "agent.update", agent: withRemote(child) }));
    const ended: Item[] =
      t.status === "completed"
        ? [{ id: `${t.childId}-s`, kind: "assistant", text: t.summary ?? "" }, { id: `${t.childId}-r`, kind: "result", ok: true, durationMs: 1000, usage: { inputTokens: 9000, outputTokens: 400 } }]
        : t.status === "failed"
          ? [{ id: `${t.childId}-r`, kind: "result", ok: false, durationMs: 1000, error: t.error }]
          : [];
    for (const it of ended) item(ws, t.childId, it);
    // A child opened later reads its timeline, which holds how it ended.
    if (ended.length) childTimelines.set(t.childId, stamp(t.childId, [...childItems.get(t.childId)!, ...ended]));
  }
  ws.send(JSON.stringify({ type: "delegation.update", agentId: t.parentId, delegation: t }));
};
const WAKES: Record<string, string> = {
  "Which test runner?": "**Write the tests** asks which test runner to use. That one is yours; I left it waiting.",
  "Two findings": "**Review the diff** found two things: an unused import in `src/auth/redirect.ts`, and a missing check on `next`. Both are fixed on its branch.",
  "opencode exited 2: provider returned 401.": "**Update the docs** failed: OpenCode's provider returned 401. I'll redo the docs myself once the tests are in.",
  "24 tests pass": "All three are back. **24 tests pass** on Vitest, the review fixed an unused import and a missing check on `next`, and the docs task failed on an expired OpenCode key, so I'll update `docs/auth.md` myself next.",
};
const deliver = (ws: Ws, t: Task, outcome: "done" | "failed" | "asks") => {
  item(ws, t.parentId, { id: `delivery-${t.taskId}-${outcome}`, kind: "delivery", taskIds: [t.taskId], childIds: [t.childId], titles: [t.title], agents: [t.agent], outcome, ...(outcome === "asks" && { question: t.question }) });
  const said = WAKES[(outcome === "asks" ? t.question : outcome === "failed" ? t.error : t.summary) ?? ""];
  if (process.env.FIXTURE_DELEGATE_WAKE && said) setTimeout(() => reply(ws, t.parentId, said, t.summary === "24 tests pass" ? 60 : 8), 20);
};
// pocketd's default isolation: a child gets a worktree of its own from the parent's checkout; FIXTURE_DELEGATE_SHARED=1 keeps it in the parent's, as isolation "shared" does.
const childCheckout = (parentId: string, parentCwd: string, title: string) => {
  const local = (sessions.find((s) => s.id === parentId) as { local?: string } | undefined)?.local ?? "";
  if (process.env.FIXTURE_DELEGATE_SHARED) return { cwd: parentCwd, local };
  const common = Bun.spawnSync(["git", "-C", parentCwd, "rev-parse", "--path-format=absolute", "--git-common-dir"]).stdout.toString().trim();
  const repo = dirname(common);
  const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, "-");
  const tree = join(`${repo}.worktrees`, `delegate-${slug}`);
  git(repo, "worktree", "add", "-q", "-b", `delegate/${slug}`, tree, "HEAD");
  writeFileSync(join(common, "worktrees", `delegate-${slug}`, "anywhere"), "");
  return { cwd: tree, local: "" };
};
// FIXTURE_SUBAGENT=<agent id>: that session already delegated "Write the migration tests"; its child sits in a worktree made for it, with one untracked file.
// Each child starts once its worktree is made, as pocketd's do.
if (process.env.FIXTURE_SUBAGENT) {
  const parent = summaries.find((s) => s.id === process.env.FIXTURE_SUBAGENT)!;
  const id = `${parent.id}-sub`;
  const { cwd } = childCheckout(parent.id, parent.cwd, "Write the migration tests");
  write(join(cwd, "notes.md"), "draft\n");
  // FIXTURE_SUBAGENT_UNSEEN=1: that child also closed before the desktop ever listed it, so only pocketd's lineage knows it.
  if (!process.env.FIXTURE_SUBAGENT_UNSEEN) sessions.push({ id, cmd: "codex", args: [], cwd });
  if (!process.env.FIXTURE_SUBAGENT_UNSEEN) summaries.push({ ...parent, id, terminalId: id, cwd, title: "Write the migration tests", provider: "codex", status: "idle", chatOnly: true, parent: parent.id, relationship: "subagent", createdAt: Date.now() } as (typeof summaries)[number]);
}
// FIXTURE_SUBAGENT_HOST=1 (with FIXTURE_SUBAGENT and FIXTURE_HANDOFF): that session also delegated to devbox, whose child sits in a worktree made
// for it in devbox's clone, listed as this Mac's pocketd lists a host's child: by devbox's own path. devbox-worktrees.txt, next to FIXTURE_LOG,
// holds that clone's worktrees as they stand. FIXTURE_HANDOFF_UNLISTED=1 leaves devbox's projects out of the desktop's.
if (process.env.FIXTURE_SUBAGENT && process.env.FIXTURE_SUBAGENT_HOST) {
  const parent = summaries.find((s) => s.id === process.env.FIXTURE_SUBAGENT)!;
  const clone = join(devHome, "code", "app-android");
  const tree = `${clone}.worktrees/delegate-host-notes`;
  git(clone, "worktree", "add", "-q", "-b", "delegate/host-notes", tree, "HEAD");
  writeFileSync(join(clone, ".git", "worktrees", "delegate-host-notes", "anywhere"), "");
  // FIXTURE_DEVBOX_DIRTY=1: devbox's child left a file behind, so deleting its worktree asks first.
  if (process.env.FIXTURE_DEVBOX_DIRTY) writeFileSync(join(tree, "notes.md"), "draft\n");
  // FIXTURE_DEVBOX_TEARDOWN_FAILS=1: its project's teardown script fails there, ignored by git so the worktree stays clean.
  if (process.env.FIXTURE_DEVBOX_TEARDOWN_FAILS) {
    mkdirSync(join(tree, ".anywhere"), { recursive: true });
    writeFileSync(join(tree, ".anywhere", "teardown.sh"), "echo teardown broke; exit 3\n", { mode: 0o755 });
    appendFileSync(join(clone, ".git", "info", "exclude"), ".anywhere/\n");
  }
  summaries.push({ ...parent, id: `devbox/${parent.id}-hsub`, terminalId: "", cwd: tree, title: "Read the notes on devbox", provider: "codex", status: "idle", chatOnly: true, parent: parent.id, relationship: "subagent", createdAt: Date.now() } as (typeof summaries)[number]);
  if (process.env.FIXTURE_LOG) {
    const out = join(dirname(process.env.FIXTURE_LOG), "devbox-worktrees.txt");
    // devbox-worktrees-log.txt adds each change, with when devbox's link was up, to show what went while it was offline.
    let last = "";
    setInterval(() => {
      const branches = Bun.spawnSync(["git", "-C", clone, "branch", "--list", "delegate/*"]).stdout.toString();
      const now = (Bun.spawnSync(["git", "-C", clone, "worktree", "list"]).stdout.toString() + `branches: ${branches.trim() || "none"}\n`).replaceAll(dir, "<scratch>");
      writeFileSync(out, now);
      if (now !== last) appendFileSync(join(dirname(process.env.FIXTURE_LOG!), "devbox-worktrees-log.txt"), `${new Date().toISOString()} link=${hosts[0].link.state}\n${now}\n`);
      last = now;
    }, 300);
  }
}
// A child with two turns of several paragraphs each, for screens of a delegated chat scrolled under its breadcrumb.
const longChild = (id: string): Item[] => {
  const say = (turn: string, n: number): Item[] => Array.from({ length: n }, (_, i) => ({ id: `${id}-${turn}${i}`, kind: "assistant", text: `Paragraph ${i + 1}: read the redirect helper, traced where next is parsed, and checked each caller for an unvalidated target.` }) as Item);
  return [...say("p", 6), { id: `${id}-r1`, kind: "result", ok: true, durationMs: 1000 }, { id: `${id}-u2`, kind: "user", text: "Now check the cookie options too" }, ...say("q", 6)];
};
const delegate = (ws: Ws, parentId: string) => {
  const parent = summaries.find((s) => s.id === parentId);
  if (!parent) return;
  const list: Task[] = [];
  tasks.set(parentId, list);
  TASKS.forEach(([title, agent, model, brief], i) => {
    const taskId = `${parentId}-task${i + 1}`;
    const childId = `${parentId}-c${i + 1}`;
    setTimeout(() => {
      const t: Task = { taskId, parentId, childId, title, agent, model, status: "starting", createdAt: Date.now() - (SHARE ? 108000 : 0),
 ...(SHARE ? {environmentId: i===1 ? undefined : "devbox",machineName:i===1 ? undefined : "vps",placedAuto:true,resultBranch:i===2 ? "zoes/task-desktop-tests" : undefined} : {}) };
      list.push(t);
      const { cwd, local } = childCheckout(parentId, parent.cwd, title);
      sessions.push({ id: childId, cmd: agent, args: [], cwd, local });
      childItems.set(childId, [{ id: `${childId}-brief`, kind: "user", text: brief }, { id: `${childId}-a`, kind: "assistant", text: "On it." }, ...(process.env.FIXTURE_CHILD_LONG ? longChild(childId) : [])]);
      childTimelines.set(childId, stamp(childId, childItems.get(childId)!));
      summaries.push({ ...parent, id: childId, terminalId: childId, cwd, title, provider: agent, model, effort: undefined, status: "working", failed: false, pinned: false, chatOnly: true, parent: parentId, relationship: "subagent", createdBy: `agent:${parentId}`, delegation: { taskId, status: "starting", workState: "working" }, createdAt: Date.now(), updatedAt: Date.now() } as (typeof summaries)[number]);
      announce();
      ws.send(JSON.stringify({ type: "agent.update", agent: summaries.at(-1) }));
      ws.send(JSON.stringify({ type: "delegation.update", agentId: parentId, delegation: t }));
    }, 250 + i * 150);
  });
  const at = (ms: number, f: () => void) => setTimeout(f, ms);
  if (SHARE) {
    at(900, () => list.forEach((t,i)=>{
      setTask(ws,t,i<2 ? {status:"working"} : {status:"completed",summary:"Done",settledAt:Date.now()});
      if(i>=2) deliver(ws,t,"done");
    }));
    return;
  }
  at(900, () => list.forEach((t) => setTask(ws, t, { status: "working" })));
  if (process.env.FIXTURE_DELEGATE_ONE) {
    at(1700, () => {
      setTask(ws, list[0], { status: "completed", summary: "Two findings", settledAt: Date.now() });
      deliver(ws, list[0], "done");
    });
    return;
  }
  at(1300, () => {
    setTask(ws, list[0], { question: "Which test runner?" });
    if (process.env.FIXTURE_CHILD_ASK) {
      const command = "cd /tmp/wt/delegate-write-the-tests && pnpm vitest run src/auth/redirect.test.ts --reporter=verbose --coverage --coverage.include='src/auth/**' --testNamePattern='redirects to next only when it stays on this origin'";
      ws.send(JSON.stringify({ type: "permission.request", request: { requestId: `permission-${list[0].childId}`, agentId: list[0].childId, toolName: "Bash", detail: { kind: "shell", command, description: "Run the redirect tests" }, feedback: true } }));
    }
    deliver(ws, list[0], "asks");
  });
  at(1700, () => {
    setTask(ws, list[1], { status: "completed", summary: "Two findings", settledAt: Date.now() });
    deliver(ws, list[1], "done");
  });
  at(2100, () => {
    setTask(ws, list[2], { status: "failed", error: "opencode exited 2: provider returned 401.", settledAt: Date.now() });
    deliver(ws, list[2], "failed");
  });
  if (MANY)
    at(400 + TASKS.length * 150, () =>
      list.slice(3).forEach((t, i) => {
        if (i % 3 === 0) setTask(ws, t, { status: "completed", summary: "Done", settledAt: Date.now() });
        else if (i % 5 === 1) setTask(ws, t, { status: "working", question: "Keep the change small, or refactor the module while it's open?" });
        else setTask(ws, t, { status: "working" });
      }),
    );
  if (process.env.FIXTURE_DELEGATE_WAKE)
    at(2800, () => {
      setTask(ws, list[0], { status: "completed", question: undefined, summary: "24 tests pass", settledAt: Date.now() });
      deliver(ws, list[0], "done");
    });
};

const machinePolicies = new Map(["", ...hosts.map(h => h.id)].map(machineId => [machineId, {
  machineId,
  agentsFromOthers: machineId ? (process.env.FIXTURE_MACHINE_POLICY ?? "ask") : "nothing",
  highestAccess: machineId ? "edits" : "ask",
}]));
const machinePolicyList = () => JSON.stringify({ type: "machine.policy.list", policies: [...machinePolicies.values()] });
const machineAsks = new Map<string, any>();
const taskClients = new WeakSet<Ws>();
const taskSettings = new Map(["",...hosts.map(h=>h.id)].map(machineId=>[machineId,{machineId,limit:machineId ? 8 : 4,throughMac:false}]));
const taskSettingsList = () => JSON.stringify({type:"machine.tasks.list",items:[...taskSettings.values()]});
const hostLinkClients = new WeakSet<Ws>();
const hostLinks = new Map<string, {id:string;sourceId:string;targetId:string;enabled:boolean;lastUsed:number}>();
if (process.env.FIXTURE_HOST_LINKS) {
  const source = hosts.find(h => h.id === "devbox");
  const target = hosts.find(h => h.id === "10-0-4-12");
  if (source) source.name = "vps";
  if (target) target.name = "build-box";
  hostLinks.set("devbox/10-0-4-12", {id:"link-one",sourceId:"devbox",targetId:"10-0-4-12",enabled:process.env.FIXTURE_HOST_LINKS === "on",lastUsed:Date.now()});
}
const hostLinksList = () => JSON.stringify({type:"host.links.list",links:[...hostLinks.values()]});
const machineClients = new WeakSet<Ws>();
const moveClients = new WeakSet<Ws>();
const MOVE = process.env.FIXTURE_MOVE;
const MOVE_DETAIL = process.env.FIXTURE_MOVE_DETAIL;
if (MOVE) {const host=hosts.find(h=>h.id==="devbox");if(host)host.name="vps";}
const sourceMove = () => summaries.find(a => a.id === "parser") ?? summaries[0];
const moveStates = new Map<string, any>();
if (MOVE && MOVE !== "picker" && MOVE !== "choice") {
  const a=sourceMove();
  const state=MOVE === "from-host" ? "moved" : MOVE;
  moveStates.set("move-fixture", {requestId:"move-fixture",agentId:MOVE === "from-host" ? "devbox/old-parser" : a.id,machineId:MOVE === "from-host" ? "" : "devbox",machineName:MOVE === "from-host" ? "this Mac" : "vps",sourceMachine:MOVE === "from-host" ? "devbox" : "",sourceName:MOVE === "from-host" ? "vps" : "this Mac",sourcePath:MOVE === "from-host" ? "/home/dev/code/app-android-old" : a.cwd,provider:"claude",state,step:state === "failed" ? "sending" : state === "moved" ? "opening" : state === "waiting" ? "packing" : "sending",commits:3,files:4,bytes:217088,newAgentId:state === "moved" ? (MOVE === "from-host" ? a.id : "devbox/search") : undefined,newPath:state === "moved" ? (MOVE === "from-host" ? a.cwd : "/home/dev/code/app-android-search") : undefined,reason:state === "failed" ? (MOVE_DETAIL === undefined ? "The connection to vps closed." : "The agent exited 1") : undefined,detail:state === "failed" ? MOVE_DETAIL || undefined : undefined,movedAt:state === "moved" ? new Date().setHours(14,32,0,0) : undefined,summaryOnly:false,canDelete:MOVE !== "from-host",oldDeleted:false,needsConfirm:false,held:state === "waiting" ? [{id:"held-fixture",text:"Run the tests before you continue."}] : [],askedBy:"owner:fixture",allowedBy:"owner:fixture"});
  if (state === "waiting") a.status="working";
}
// Steps a move through to moved, a phase every FIXTURE_MOVE_RUN_MS (default 900ms), listing devbox's staging worktree while it opens.
function runMove(ws:Ws,m:any) {
  const step=Number(process.env.FIXTURE_MOVE_RUN_MS ?? 900);
  const lists=()=>devboxSockets.forEach(d=>d.send(JSON.stringify({type:"project.list",projects:[{path:"/home/dev/code/app-android",worktrees:[{path:"/home/dev/code/app-android",branch:"main",isMain:true},{path:"/home/dev/code/app-android-search",branch:"search-all",isMain:false},...stageEntry()]}]})));
  const phases:[string,()=>void][]=[
    ["packing",()=>{m.state="packing";m.step="packing";}],
    ["sending",()=>{m.state="sending";m.step="sending";}],
    ["opening",()=>{m.state="opening";m.step="opening";moveStage=`/home/dev/.zoes/worktrees/app-android/move-${m.requestId}`;markMade(moveStage);lists();}],
    ["moved",()=>{m.state="moved";m.step="opening";m.newAgentId="devbox/moved";m.newPath=moveStage;m.movedAt=Date.now();movedTo(moveStage!);lists();}],
  ];
  phases.forEach(([,go],i)=>setTimeout(()=>{go();moveUpdate(ws,m);},step*(i+1)));
}
const moveList = () => JSON.stringify({type:"session.move.list",moves:[...moveStates.values()].filter(m=>m.state!=="cancelled")});
const moveUpdate = (ws:Ws,m:any) => ws.send(JSON.stringify({type:"session.move.update",move:m}));
function moveVerb(ws:Ws,f:any) {
  if (!f.type.startsWith("session.move")) return false;
  const fail=(message:string)=>ws.send(JSON.stringify({type:"error",id:f.id,message}));
  if (!moveClients.has(ws)) {fail("Session moves need a capable owner client");return true;}
  if (f.type === "session.move.list") {ws.send(moveList());return true;}
  if (typeof f.requestId!=="string" || !/^[a-zA-Z0-9_-]{1,64}$/.test(f.requestId)) {fail("Invalid move id");return true;}
  let m=moveStates.get(f.requestId);
  if (f.type === "session.move") {
    if (process.env.FIXTURE_MOVE_REFUSE) {fail(process.env.FIXTURE_MOVE_REFUSE);return true;}
    const a=summaries.find(a=>a.id===f.agentId);
    const host=hosts.find(h=>h.id===f.machineId);
    if (!a || !host || host.link.state!=="online" || typeof f.now!=="boolean") {fail("Invalid move destination");return true;}
    if (!m) {m={requestId:f.requestId,agentId:a.id,machineId:host.id,machineName:host.name,sourceMachine:"",sourceName:"this Mac",sourcePath:a.cwd,provider:a.provider,state:"waiting",step:"packing",commits:3,files:4,bytes:217088,summaryOnly:false,canDelete:true,oldDeleted:false,needsConfirm:false,held:[],askedBy:"owner:fixture",allowedBy:"owner:fixture"};moveStates.set(f.requestId,m);}
  } else if (!m) {fail("Unknown move");return true;}
  else if (f.type === "session.move.cancel" && (m.state === "waiting" || m.state === "failed")) m.state="cancelled";
  else if (f.type === "session.move.now" && m.state === "waiting" || f.type === "session.move.retry" && m.state === "failed") {m.state="packing";m.step="packing";m.reason=undefined;}
  else if (f.type === "session.move.delete" && m.state === "moved" && m.canDelete && typeof f.force === "boolean") {m.oldDeleted=true;}
  else {fail("Invalid move transition");return true;}
  ws.send(JSON.stringify({type:"ack",id:f.id}));moveUpdate(ws,m);
  if (process.env.FIXTURE_MOVE_RUN && f.type === "session.move" && f.now) runMove(ws,m);
  return true;
}


const QUESTIONS = JSON.parse(readFileSync(join(import.meta.dir, "chat", "every-tool-kind.json"), "utf8")).find((i: Item) => i.id === "t9").call.detail;
const ask = (ws: Ws, agentId: string, kind: "permission" | "question") => {
  const detail = kind === "permission" ? { kind: "shell", command: "pnpm test --filter parser", description: "Run the parser tests" } : QUESTIONS;
  const request = { requestId: `${kind}-${agentId}`, agentId, toolName: kind === "permission" ? "Bash" : "AskUserQuestion", detail, ...(kind === "permission" ? { options: [{ id: "always", label: "Yes, and don't ask again for pnpm test" }], feedback: true } : {}) };
  ws.send(JSON.stringify({ type: "permission.request", request }));
};

const prompted = (ws: Ws, f: any) => {
  release(ws, f.agentId);
  const name = f.text.match(/^\/fixture (\S+)$/)?.[1];
  if (name === "machine-permission") {
    const host = hosts.find(h => h.id === "devbox");
    if (!host) throw new Error("machine permission fixture needs devbox");
    const request = { requestId: `machine-${f.agentId}`, agentId: f.agentId, toolName: "Machine", detail: {kind:"other",name:"Machine",input:null},
      machine: { machineId:host.id,machineName:host.name,action:process.env.FIXTURE_SHARE_LARGE ? "send" : "run",...(process.env.FIXTURE_SHARE_LARGE ? {bytes:60*1024*1024,files:4}:{}),title:"Run the Linux tests",projectId:"p-zoes",projectName:"zoes",access:"edits",worktree:true },
      options:process.env.FIXTURE_SHARE_LARGE ? [] : [{id:"always",label:"Always for zoes"}] };
    machineAsks.set(request.requestId,request);
    ws.send(JSON.stringify({type:"permission.request",request}));
  }
  else if (name === "permission" || name === "question") ask(ws, f.agentId, name);
  else if (name === "exit") exit(ws, f.agentId);
  else if (name === "clear") clear(ws, f.agentId);
  else if (name === "restart") restart(ws, f.agentId);
  else if (name === "stream-code") reply(ws, f.agentId, CODE_REPLY, 150);
  else if (name === "browser" || name === "browser-dark") browserDemo(ws, f.agentId, name === "browser-dark");
  else if (name === "delegate") {
    item(ws, f.agentId, { id: `u-${Date.now()}`, kind: "user", text: f.text });
    reply(ws, f.agentId, "I'll split this three ways: tests on Codex, a review of the diff on Claude, and the docs on OpenCode. Each runs as a session of its own, and what it reports comes back here.", 6);
    delegate(ws, f.agentId);
  }
  else if (name) ws.send(JSON.stringify({ type: "agent.timeline", agentId: f.agentId, items: stamp(f.agentId, chatItems(name), `${name}-`) }));
  // What pocketd sends when the agent left the foreground before the prompt reached it.
  else if (process.env.FIXTURE_REFUSE) ws.send(JSON.stringify({ type: "error", id: f.id, message: "Agent is no longer in the foreground" }));
  else if (f.text === "/compact") compact(ws, f.agentId);
  else if (!process.env.FIXTURE_DROP && /^\/[^\s/.]+(\s|$)/.test(f.text.trimStart()) && streams.has(f.agentId)) commands.set(f.agentId, [...(commands.get(f.agentId) ?? []), f.text]);
  // pocketd shows a slash command as typed, from Claude's <command-name> markup; the fixture runs none.
  else if (!process.env.FIXTURE_DROP && f.text.startsWith("/")) item(ws, f.agentId, { id: `u-${Date.now()}`, kind: "user", text: f.text });
  else if (!process.env.FIXTURE_DROP) {
    if (streams.has(f.agentId)) steerLater(f.agentId, f.text);
    else takeTurn(ws, f.agentId, f.text);
  }
};
const delivered = new Set<string>();
// FIXTURE_BOTS=1: two bot sessions. app-android's PM ("fix", waiting on the user) hired a Dev (with a long title, so its row
// shows the role kept whole) and a QA, both at work; every Bot runs on Claude; app-ios's PM is idle and hired no one.
if (process.env.FIXTURE_BOTS) {
  const bot = (role: string, name: string) => ({ role, name });
  const pm = summaries.find((s) => s.id === "fix")!;
  Object.assign(pm, { bot: bot("pm", "PM"), provider: "claude", model: "opus" });
  const ios = summaries.find((s) => s.id === "ios")!;
  const said = "The release plan is ready. Tell me when to start and I'll hire a Dev and a QA.";
  sessions.push({ id: "ios-pm", cmd: "claude", args: [], cwd: ios.cwd });
  summaries.push({ ...ios, id: "ios-pm", provider: "claude", model: "opus", terminalId: "ios-pm", title: "Plan the 2.4 release", status: "idle", failed: false, chatOnly: true, recap: { said }, bot: bot("pm", "PM"), createdAt: now - 180 * 60_000, updatedAt: now - 50 * 60_000 } as (typeof summaries)[number]);
  const hired: [string, string, string, Provider][] = [
    ["dev", "Dev", "Build the sign-in screen with email, Google and Apple, remembering the last account used on this device", "claude"],
    ["qa", "QA", "Test the sign-in flow on Android", "claude"],
  ];
  tasks.set(
    "fix",
    hired.map(([role, name, title, provider], i) => {
      const childId = `fix-${role}`;
      const t: Task = { taskId: `fix-hire${i + 1}`, parentId: "fix", childId, title, agent: provider, status: "running", createdAt: now - (20 - i * 5) * 60_000 };
      childItems.set(childId, [{ id: `${childId}-brief`, kind: "user", text: title }, { id: `${childId}-a`, kind: "assistant", text: "On it." }] as Item[]);
      childTimelines.set(childId, stamp(childId, childItems.get(childId)!));
      summaries.push({ ...pm, id: childId, terminalId: "", title, provider, model: undefined, effort: undefined, status: "working", failed: false, pinned: false, chatOnly: true, recap: {}, parent: "fix", relationship: "subagent", createdBy: "agent:fix", delegation: { taskId: t.taskId, status: "running", workState: "working" }, bot: bot(role, name, "team-android"), createdAt: t.createdAt, updatedAt: now } as (typeof summaries)[number]);
      return t;
    }),
  );
  // FIXTURE_BOT_MEMORY=1: the captain's worker "Fix the coupon rounding" settled; its log holds the brief, `pnpm test` failing twice,
  // an owner correction and a pass (see MEMORY_WORKER_LOG), and its Activity entry lists the note it was given.
  if (process.env.FIXTURE_BOT_MEMORY) {
    const t: Task = { taskId: "fix-rev", parentId: "fix", childId: "fix-rev", title: "Fix the coupon rounding", agent: "claude", status: "completed", summary: "Rounded coupons to cents; pnpm test passes.", createdAt: now - 180 * MIN, settledAt: now - 120 * MIN };
    tasks.get("fix")!.push(t);
    const at = (m: number) => now - (180 - m) * MIN;
    const call = (id: string, status: string, output: string) => ({ toolUseId: id, name: "Bash", status, output, detail: { kind: "shell", command: "pnpm test" } });
    childTimelines.set("fix-rev", [
      { id: "rev-brief", seq: 1, ts: at(0), kind: "user", text: "Fix the coupon rounding in the cart total." },
      { id: "rev-t1", seq: 2, ts: at(10), kind: "tool", call: call("tu-rev-1", "error", "FAIL cart.test.ts: expected 9.99, got 9.989999") },
      { id: "rev-t2", seq: 3, ts: at(20), kind: "tool", call: call("tu-rev-2", "error", "FAIL cart.test.ts: expected 9.99, got 9.989999") },
      { id: "rev-u1", seq: 4, ts: at(30), kind: "user", text: "Always round coupons to cents with toFixed(2), never with Math.floor" },
      { id: "rev-t3", seq: 5, ts: at(40), kind: "tool", call: call("tu-rev-3", "ok", "12 passed") },
      { id: "rev-r", seq: 6, ts: at(50), kind: "result", ok: true, durationMs: 3000 },
    ] as Item[]);
    summaries.push({ ...pm, id: "fix-rev", terminalId: "", title: t.title, provider: "claude", model: undefined, effort: undefined, status: "done", failed: false, pinned: false, chatOnly: true, recap: {}, parent: "fix", relationship: "subagent", createdBy: "agent:fix", delegation: { taskId: t.taskId, status: "completed", workState: "done" }, createdAt: t.createdAt, updatedAt: t.settledAt } as (typeof summaries)[number]);
  }
}
// FIXTURE_BOTS_V2=1: pocketd also offers bots.v2. With FIXTURE_BOTS, its sessions become runs of generic bots: app-android's PM is
// "Release captain" (its home chat "fix" waits on the user), its Dev and QA are bots of their own at work, app-ios's PM is "Planner"
// (idle), and "SEO watcher" (no project, paused, an emoji face) has never run; the Crew group holds the first three.
// Alone, FIXTURE_BOTS_V2 offers bots.v2 with no bot and no group.
const BOTS_V2 = !!process.env.FIXTURE_BOTS_V2;
const BOT_P4 = !!process.env.FIXTURE_BOT_P4;
let BOT_LIST: Record<string, unknown>[] = [];
let BOTS_MADE = 0;
let GROUP_LIST: Record<string, unknown>[] = [];
// FIXTURE_BOTS_V2 with FIXTURE_BOTS: the Planner proposed two bots; one waits on the owner, one was created.
let DRAFT_LIST: Record<string, unknown>[] = [];
const PROPOSALS = [
  { id: "ios-pm-p1", kind: "tool", call: { toolUseId: "tu-ios-pm-p1", name: "mcp__anywhere__propose_bot", detail: { kind: "other", input: {} }, status: "ok", output: '{"draftId":"drf_1"}', durationMs: 40 } },
  { id: "ios-pm-p2", kind: "tool", call: { toolUseId: "tu-ios-pm-p2", name: "mcp__anywhere__propose_bot", detail: { kind: "other", input: {} }, status: "ok", output: '{"draftId":"drf_2"}', durationMs: 40 } },
];
// FIXTURE_BOT_HANDOFF=1: after its proposals, Release captain hands the Planner work, which starts a turn of its Home chat.
const PLANNER_HOME = process.env.FIXTURE_BOT_HANDOFF
  ? [
      ...PROPOSALS,
      { id: "ios-pm-r1", kind: "result", ok: true, durationMs: 40 },
      { id: "ios-pm-h1", kind: "user", origin: "handoff", from: "Release captain", text: "Android 2.4 is out. Write the iOS release notes to match: the changes are in docs/release/2.4.md." },
      { id: "ios-pm-h2", kind: "assistant", text: "I'll write the iOS notes from docs/release/2.4.md and send them back when they're ready." },
      { id: "ios-pm-r2", kind: "result", ok: true, durationMs: 4_000 },
    ]
  : PROPOSALS;
if (BOTS_V2 && process.env.FIXTURE_BOTS) {
  const tag = (id: string, botId: string) => {
    const s = summaries.find((s) => s.id === id) as { bot?: Record<string, unknown> } | undefined;
    if (s?.bot) s.bot.botId = botId;
  };
  tag("fix", "bot_captain");
  tag("fix-dev", "bot_dev");
  tag("fix-qa", "bot_qa");
  tag("ios-pm", "bot_planner");
  // The Board: bots filed some tickets. The captain's home chat is "fix", so #7 moves to another session; a bot deleted
  // since keeps its name on #4; #13 (QA's) waits on the plain session "ios", the Inbox's "via QA" entry.
  const filedBy = (id: string, bot: string, name: string, extra: Record<string, unknown> = {}) =>
    Object.assign(TICKETS.find((t) => t.id === id)!, { filedBy: bot, filedByName: name, filedRunAt: now - 190 * MIN, ...extra });
  Object.assign(TICKETS.find((t) => t.id === "t7")!, { agentId: "parser", terminalId: "parser" });
  filedBy("t3", "bot_captain", "Release captain");
  filedBy("t4", "bot_gone", "CI Watch");
  filedBy("t5", "bot_captain", "Release captain");
  TICKETS.push(ticket("t13", "Bump react-native to 0.77", "live", "needsYou", 6, { folder: repoPath("app-ios"), agentId: "ios", terminalId: "ios", worktree: "/tmp/wt/bump-rn", labels: ["Infra"] }));
  filedBy("t13", "bot_qa", "QA");
  nextTicket = 14;
  // Bot Home's Activity lists the automations that run as the bot: the webhook bound to the captain's Home chat.
  Object.assign(AUTOMATIONS.find((a) => a.id === "au5")!, { botId: "bot_captain", resultsTo: "home", onlyWhenFound: true });
  // The Wakes view's schedule: woken this morning, next due tomorrow.
  AUTOMATIONS.push({ id: "au7", name: "Weekdays at 09:00", prompt: "Do your job: Weekdays at 09:00.", provider: "claude", folder: repoPath("app-android"), schedule: { kind: "days", days: [1, 2, 3, 4, 5], time: "09:00" }, timeZone: "Asia/Ho_Chi_Minh", resultsTo: "home", enabled: true, nextRunAt: now + 21 * 60 * MIN, botId: "bot_captain" });
  RUNS.unshift(run("r9", "au7", "succeeded", 3 * 60, "Weekdays 09:00", "Checked the release branch; nothing to do.", 4));
  const android = repoPath("app-android");
  BOT_LIST = [
    { id: "bot_captain", name: "Release captain", project: android, template: "tpl_abcdefghijklmnop", model: "opus", effort: "high", access: "full", githubIdentity: "app", terminalId: "fix", connectors: ["linear"], avatar: "face:mascot:sage", codeWork: "queued", openAtOnce: 4, ticketQuiet: ["closed"], ticketOnlyFound: true, botWakes: [{ from: "bot_dev", about: "a test that fails after a bump", answerWithinHours: 24, enabled: true }], createdAt: now - 2 * 86_400_000 },
    { id: "bot_dev", name: "Dev", project: android, template: "tpl_abcdefghijklmnop", access: "full", avatar: "face:dots:plum", createdAt: now - 2 * 86_400_000 + 1 },
    { id: "bot_qa", name: "QA", project: android, template: "tpl_abcdefghijklmnop", access: "full", avatar: "face:squint:slate", terminalId: process.env.FIXTURE_BOT_CHAT ? "split" : undefined, createdAt: now - 2 * 86_400_000 + 2 },
    { id: "bot_planner", name: "Planner", project: repoPath("app-ios"), access: "auto", terminalId: "ios-pm", avatar: "face:round:teal", codeWork: "never", createdAt: now - 86_400_000 },
    { id: "bot_seo", name: "SEO watcher", access: "ask", paused: true, avatar: "🔎", createdAt: now - 3_600_000 },
  ];
  GROUP_LIST = [
    { id: "team-android", name: "Crew", project: android, template: "tpl_abcdefghijklmnop", githubIdentity: "app", members: ["bot_captain", "bot_dev", "bot_qa"], createdAt: now - 2 * 86_400_000 },
  ];
  // FIXTURE_BOT_P4=1: Dev said something unread, and the captain's unread starts at its home chat's last turn.
  if (BOT_P4)
    BOT_LIST = BOT_LIST.map((b) => (b.id === "bot_dev" ? { ...b, unread: true } : b.id === "bot_captain" ? { ...b, unread: true, unreadAgentId: "fix", unreadItemId: "fix-result" } : b));
  // FIXTURE_BOT_HOST=1: the captain runs on devbox, which can't be reached; its Home chat there comes from bot.timeline.
  if (process.env.FIXTURE_BOT_HOST)
    BOT_LIST = BOT_LIST.map((b) => (b.id === "bot_captain" ? { ...b, terminalId: undefined, host: "devbox", homeAgentId: "devbox/a9", hostError: "Couldn't reach devbox" } : b));
  if (process.env.FIXTURE_BOT_MEMORY) BOT_LIST = BOT_LIST.map((b) => (b.id === "bot_captain" ? { ...b, projects: [android] } : b));
  // Task 64: SEO watcher has two connectors to show and remove.
  BOT_LIST = BOT_LIST.map((b) => (b.id === "bot_seo" ? { ...b, connectors: ["github", "search-console"] } : b));
  DRAFT_LIST = [
    { id: "drf_1", kind: "bot", proposerBotId: "bot_planner", status: "open", why: "Broken links keep coming back after each deploy.", bot: { name: "Link checker", soul: "# Link checker\n\nChecks every page for broken links each night and reports them.\n", skills: [{ name: "link-audit", body: "Crawl the site and list broken links." }], connectors: ["github"] }, result: {}, createdAt: now - 600_000, expiresAt: now + 14 * 86_400_000 },
    { id: "drf_2", kind: "bot", proposerBotId: "bot_planner", status: "accepted", why: "The sitemap drifts.", bot: { name: "Sitemap keeper", soul: "Keeps the sitemap current.", skills: [], connectors: [] }, result: { botIds: ["bot_links"] }, createdAt: now - 900_000, expiresAt: now + 14 * 86_400_000 },
  ];
  // FIXTURE_BOT_MEMORY=1: Release captain suggested a lesson from the owner's correction (its chat shows the card), replacing a kept fact.
  if (process.env.FIXTURE_BOT_MEMORY)
    DRAFT_LIST.push({ id: "drf_mem1", kind: "memory", proposerBotId: "bot_captain", status: "open", why: "no, never merge even when CI is green", memory: { text: "Never merge without asking, even when CI is green", project: registered.get(repoPath("app-android"))!.id, replaces: "mem_4", previous: "Never merge without asking", quote: "no, never merge even when CI is green" }, createdAt: now - 5 * MIN, expiresAt: now + 14 * 86_400_000 });
}
// FIXTURE_BOT_PROTO=1 (with FIXTURE_BOTS and FIXTURE_BOTS_V2): the bots and threads of the zoes-bot prototype, so its Bots
// screens can be captured against the prototype's: Zoe (main), Quality (Scout, Specs, Patch) and Releases (Sprout, Quill).
// FIXTURE_BOT_LIST=alone leaves Zoe for the welcome screen. Loading needs both list replies withheld.
const BOT_PROTO = BOTS_V2 && !!process.env.FIXTURE_BOTS && !!process.env.FIXTURE_BOT_PROTO;
const PROTO_TIMELINES = new Map<string, Item[]>();
if (BOT_PROTO) {
  // The prototype's clock reads 9:42 now.
  const at = (daysAgo: number, h: number, m: number) => Date.now() - ((9 * 60 + 42 - h * 60 - m) * 60_000 + daysAgo * 86_400_000);
  const base = summaries.find((s) => s.id === "ios-pm") as Record<string, unknown>;
  const zoesRepo = repoPath("app-android");
  const home = (id: string, botId: string, status = "idle", extra: Record<string, unknown> = {}) => {
    const s = { ...structuredClone(base), id, terminalId: id, title: botId, status, failed: false, recap: {}, ...extra } as Record<string, unknown> & { bot?: Record<string, unknown> };
    if (s.bot) s.bot.botId = botId;
    sessions.push({ id, cmd: "claude", args: [], cwd: base.cwd as string });
    summaries.push(s as (typeof summaries)[number]);
  };
  const child = (id: string, parent: string, title: string, provider: string, tree: string, activity: string) =>
    summaries.push({ ...structuredClone(base), id, terminalId: "", title, provider, status: "working", failed: false, chatOnly: true, parent, relationship: "subagent", tree, activity, recap: {} } as unknown as (typeof summaries)[number]);
  home("zoe-home", "bot_zoe");
  home("scout-home", "bot_scout");
  home("specs-home", "bot_specs");
  home("patch-home", "bot_patch");
  home("sprout-home", "bot_sprout", "working", { activity: "Checking the workspace for deprecations" });
  home("quill-home", "bot_quill");
  PROTO_TIMELINES.set("quill-home", []);
  const seq = (list: Record<string, unknown>[]) => list.map((it, i) => ({ seq: i + 1, ...it })) as unknown as Item[];
  const wake = (id: string, ts: number, name: string) => ({ id, ts, kind: "user", origin: "wake", text: `${name}\n\nDo your job.` });
  PROTO_TIMELINES.set("zoe-home", seq([
    wake("z1", at(1, 18, 0), "End-of-day summary"),
    { id: "z2", ts: at(1, 18, 0), kind: "assistant", text: "**9 sessions** finished today across 3 machines. 4 PRs opened, 2 merged.\n\n| Machine | Sessions | PRs |\n|---|---|---|\n| This Mac | 6 | 3 opened, 2 merged |\n| build-box | 2 | 1 opened |\n| mini | 1 | none |\n\n`build-box` is going to sleep at 22:00 with nothing running." },
    { id: "z3", ts: at(1, 18, 1), kind: "result", ok: true, durationMs: 48_000 },
    { id: "z4", ts: at(0, 9, 2), kind: "user", text: "Who is on the title regen crash?" },
    { id: "z5", ts: at(0, 9, 2), kind: "assistant", text: "@Scout picked it up from the morning digest. It is waiting on you: ship behind a flag, or to everyone." },
    { id: "z6", ts: at(0, 9, 2), kind: "result", ok: true, durationMs: 3_000 },
  ]));
  PROTO_TIMELINES.set("scout-home", seq([
    wake("s1", at(0, 9, 0), "Morning bug digest"),
    { id: "s2", ts: at(0, 9, 0), kind: "assistant", text: "3 new Sentry issues overnight. One is new since #708: `TypeError: title is undefined` in title regen, 14 events from 6 people. I started a worker on it." },
    { id: "s3", ts: at(0, 9, 31), kind: "tool", call: { toolUseId: "tu-s3", name: "AskUserQuestion", status: "running", detail: { kind: "other", name: "AskUserQuestion", input: { questions: [{ question: "The fix changes title regen for everyone. Ship it behind the `title_regen` flag first, or to everyone?", header: "Ship", options: [{ label: "Behind a flag", description: "" }, { label: "To everyone", description: "" }], multiSelect: false }] } } } },
    { id: "s4", ts: at(0, 9, 33), kind: "assistant", text: "The trace and a repro, in case you want to look before deciding." },
    { id: "s5", ts: at(0, 9, 34), kind: "assistant", text: "Next on my list once this ships: ZOE-201, dragging a project onto a collapsed space loses its order." },
  ]));
  PROTO_TIMELINES.set("specs-home", seq([
    wake("p1", at(0, 8, 8), "Review requested"),
    { id: "p2", ts: at(0, 8, 12), kind: "delivery", taskIds: ["rv709"], childIds: ["specs-rv709"], titles: ["Reviewed #709 · 1 issue"], agents: ["claude"], outcome: "done", question: "The new hover state redraws every row. Asked for it to go through `uniform_list`.", prs: [{ taskId: "rv709", repo: "zoes-dev/zoes", number: 709 }] },
    { id: "p3", ts: at(0, 8, 13), kind: "assistant", text: "What I flagged on #709:\n\n1. `ChangesRow` calls `cx.notify()` on hover, so every row redraws. Hover state belongs inside the `uniform_list`.\n2. Nit: a stray `#[allow(dead_code)]` in `git/status.rs`. The repo wants `#[expect]` with a reason.\n\nSomething like this keeps it to the visible rows:\n\n```rust\nuniform_list(\"changes\", rows.len(), move |range, _window, cx| {\n    range.map(|i| row(&rows[i], hovered == Some(i), cx)).collect()\n})\n```\n\nThe rule is in [docs/DESIGN.md](https://github.com/zoes-dev/zoes/blob/main/docs/DESIGN.md). @Patch can take the clippy part if you want." },
    { id: "p4", ts: at(0, 8, 14), kind: "result", ok: true, durationMs: 260_000 },
    wake("p5", at(0, 9, 20), "Review requested"),
    { id: "p6", ts: at(0, 9, 20), kind: "assistant", text: "Review requested on **#711 · Drag projects between spaces**. Reading it now." },
    { id: "p7", ts: at(0, 9, 20), kind: "result", ok: true, durationMs: 4_000 },
  ]));
  PROTO_TIMELINES.set("patch-home", seq([
    wake("c1", at(4, 9, 41), "A check fails on main"),
    { id: "c2", ts: at(4, 9, 44), kind: "assistant", text: "Main was red on `clippy`: an unused import that #697 left behind. Fixed and merged." },
    { id: "c3", ts: at(4, 9, 44), kind: "tool", call: { toolUseId: "tu-c3", name: "Bash", status: "ok", detail: { kind: "shell", command: "cargo clippy" } } },
    { id: "c4", ts: at(4, 9, 44), kind: "result", ok: true, durationMs: 171_000 },
    wake("c5", at(0, 9, 38), "A check fails on main"),
    { id: "c6", ts: at(0, 9, 38), kind: "result", ok: false, error: "Couldn’t reach build-box. SSH timed out after 20s. It usually sleeps after 22:00; I can run the fix on this Mac instead." },
  ]));
  PROTO_TIMELINES.set("sprout-home", seq([
    wake("g1", at(3, 9, 0), "Weekly dependency sweep"),
    { id: "g2", ts: at(3, 9, 12), kind: "assistant", text: "Weekly sweep is up. 6 crates bumped; `gpui` stays pinned until upstream tags a release." },
    { id: "g3", ts: at(3, 9, 12), kind: "delivery", taskIds: ["deps"], childIds: ["sprout-deps"], titles: ["Weekly dependency sweep"], agents: ["codex"], outcome: "done", prs: [{ taskId: "deps", repo: "zoes-dev/zoes", number: 702 }] },
    { id: "g4", ts: at(3, 9, 13), kind: "result", ok: true, durationMs: 690_000 },
    { id: "g5", ts: at(0, 9, 14), kind: "user", text: "Bump tokio to 1.48 across the workspace" },
    { id: "g6", ts: at(0, 9, 14), kind: "assistant", text: "On it. One worker, one PR." },
    { id: "g7", ts: at(0, 9, 14), kind: "result", ok: true, durationMs: 3_000 },
  ]));
  const task = (taskId: string, parentId: string, childId: string, title: string, agent: string, createdAt: number, question = "") =>
    ({ taskId, parentId, childId, title, agent, status: "running", question, createdAt }) as Task;
  tasks.set("scout-home", [task("title", "scout-home", "scout-title", "Fix title regen crash", "claude", at(0, 9, 1), "Ship behind a flag, or to everyone?")]);
  // FIXTURE_GOAL=1: Scout's crash fix is one goal across two workers, beside a worker of no goal.
  if (process.env.FIXTURE_GOAL) {
    const goal = { id: "goal_title", text: "Fix the title regen crash and prove it stays fixed", owner: "bot_scout", state: "open", needsYou: "Ship behind the title_regen flag, or to everyone?", blocker: "The test worker's run of the e2e suite", next: "Recheck regen after the test run", retries: 1, attempts: 1,
      criteria: [
        { text: "Regen with no assistant reply doesn't crash", verify: true, status: "passed", previous: "failed", how: "cargo test regen_without_reply", evidence: "1 passed", revision: "9f1c2e0a7b" },
        { text: "Titles still regen after a reply", verify: true, status: "failed", how: "e2e title_regen.spec", evidence: "title stayed \"New chat\"", revision: "9f1c2e0a7b" },
        { text: "No new Sentry events for a day", verify: true, status: "passed", claim: true },
      ] };
    tasks.set("scout-home", [
      { ...task("title", "scout-home", "scout-title", "Fix title regen crash", "claude", at(0, 9, 1)), status: "completed", summary: "Guarded regen on no assistant reply; PR #712", goal },
      { ...task("title-test", "scout-home", "scout-title-test", "Test title regen end to end", "claude", at(0, 9, 5)), goal },
      task("sentry", "scout-home", "scout-sentry", "Read this morning's Sentry", "claude", at(0, 8, 30)),
    ]);
    child("scout-title-test", "scout-home", "Test title regen end to end", "claude", "/tmp/wt/test-title-regen", "Running title_regen.spec");
    child("scout-sentry", "scout-home", "Read this morning's Sentry", "claude", "/tmp/wt/sentry", "Reading events");
  }
  tasks.set("specs-home", [task("rv711", "specs-home", "specs-rv711", "Review PR #711", "claude", at(0, 9, 20) + 30_000)]);
  tasks.set("sprout-home", [task("tokio", "sprout-home", "sprout-tokio", "Bump tokio to 1.48", "codex", at(0, 9, 14) + 30_000)]);
  child("scout-title", "scout-home", "Fix title regen crash", "claude", "/tmp/wt/fix-title-regen", "Guarding regen on no assistant reply");
  child("specs-rv711", "specs-home", "Review PR #711", "claude", "/tmp/wt/review-711", "Running the tests locally");
  child("sprout-tokio", "sprout-home", "Bump tokio to 1.48", "codex", "/tmp/wt/bump-tokio", "Fixing 3 deprecations");
  if (process.env.FIXTURE_BOT_P6) {
    child("zoe-w2", "zoe-home", "Fix flaky checkout test", "claude", "/tmp/wt/fix-flaky-checkout", "Running vitest");
    PROTO_TIMELINES.set("zoe-w2", seq([
      { id: "c1", ts: at(0, 9, 1), kind: "user", text: "Find out why the checkout test fails intermittently." },
      { id: "c2", ts: at(0, 9, 2), kind: "assistant", text: "The test waits on a real network call. I can use the cart mock instead." },
      { id: "c3", ts: at(0, 9, 2), kind: "result", ok: true, durationMs: 60000 },
      { id: "c4", ts: at(0, 9, 3), kind: "user", text: "Try it and run the suite again." },
    ]));
  }
  const bot = (id: string, name: string, avatar: string, extra: Record<string, unknown> = {}) => ({ id, name, project: zoesRepo, access: "full", avatar, ...extra });
  BOT_LIST = [
    bot("bot_zoe", "Zoe", "mascot:none:ink", { terminalId: "zoe-home", template: "blank", createdAt: at(60, 9, 0) }),
    bot("bot_scout", "Scout", "mascot:monocle:ink", { terminalId: "scout-home", pinned: true, pinnedAt: at(4, 9, 0), template: "triage", job: "Reads Sentry every morning and fixes what is new", createdAt: at(50, 9, 0) }),
    bot("bot_specs", "Specs", "mascot:glasses:violet", { terminalId: "specs-home", pinned: true, pinnedAt: at(3, 9, 0), template: "reviewer", job: "Reviews pull requests that ask for it", unread: true, unreadAgentId: "specs-home", unreadItemId: "p6", createdAt: at(45, 9, 0) }),
    bot("bot_patch", "Patch", "mascot:band:cream", { terminalId: "patch-home", template: "medic", job: "Fixes main the moment a check goes red", unread: true, createdAt: at(40, 9, 0) }),
    bot("bot_sprout", "Sprout", "mascot:sprout:moss", { terminalId: "sprout-home", running: 2, template: "gardener", job: "Bumps crates and packages every week", createdAt: at(30, 9, 0) }),
    bot("bot_quill", "Quill", "mascot:feather:blue", { terminalId: "quill-home", pinned: true, pinnedAt: at(2, 9, 0), paused: true, template: "scribe", job: "Drafts the changelog from merged PRs", createdAt: at(20, 9, 0) }),
  ];
  GROUP_LIST = [
    { id: "quality", name: "Quality", project: zoesRepo, members: ["bot_scout", "bot_specs", "bot_patch"], createdAt: at(50, 9, 0) },
    { id: "releases", name: "Releases", project: zoesRepo, members: ["bot_sprout", "bot_quill"], createdAt: at(30, 9, 0) },
  ];
  DRAFT_LIST = [];
  if (process.env.FIXTURE_BOT_LIST === "alone") {
    BOT_LIST = BOT_LIST.slice(0, 1);
    GROUP_LIST = [];
  }
  const auto = (id: string, name: string, botId: string, schedule: Record<string, unknown>) =>
    AUTOMATIONS.push({ id, name, prompt: `Do your job: ${name}.`, provider: "claude", folder: zoesRepo, schedule, timeZone: "UTC", resultsTo: "home", enabled: true, botId } as (typeof AUTOMATIONS)[number]);
  auto("pa1", "Morning bug digest", "bot_scout", { kind: "days", days: [1, 2, 3, 4, 5], time: "09:00" });
  auto("pa2", "End-of-day summary", "bot_zoe", { kind: "days", days: [1, 2, 3, 4, 5], time: "18:00" });
  auto("pa3", "Weekly dependency sweep", "bot_sprout", { kind: "days", days: [1], time: "09:00" });
}
// FIXTURE_BOT_P5=1 (with FIXTURE_BOT_PROTO): Zoe's chat holds phase 5's messages: older days to fold, a long gap, runs that
// hug, a long message, a reply with an image and a file, a hand-off out and its report, a brief in, stopped turns, a
// turn that died, an unread marker and a bot it made. Reactions and pins answer with bot.marks; replies and files echo as pocketd does.
const BOT_P5 = BOT_PROTO && !!process.env.FIXTURE_BOT_P5;
const P5_MARKS = new Map<string, { agentId: string; itemId: string; reactions: string[]; pinned: boolean }>();
const P5_FILES = new Map<string, { name: string; data: string }>();
// A 160×100 PNG in two blues, for an image the owner sent before the run.
const P5_PNG = "iVBORw0KGgoAAAANSUhEUgAAAKAAAABkCAIAAACO1KzYAAAA9UlEQVR42u3RAQ0AIAgAMBrZhRo2MKm0oQYb397gce5f5WWtEoIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwYIFCxYsWLBgwfM0lemUYYr0ZTsAAAAASUVORK5CYII=";
if (BOT_P5) {
  Object.assign(BOT_LIST[0], { unread: true, unreadAgentId: "zoe-home", unreadItemId: "r2" });
  const t = (daysAgo: number, h: number, m: number) => Date.now() - ((9 * 60 + 42 - h * 60 - m) * 60_000 + daysAgo * 86_400_000);
  const long = Array.from({ length: 20 }, (_, i) => `- ${i < 3 ? "FAIL" : "PASS"} step ${i + 1}`).join("\n");
  P5_FILES.set("f_chart", { name: "chart.png", data: P5_PNG });
  P5_FILES.set("f_csv", { name: "export.csv", data: Buffer.from("plan,discount\nyearly,0.2\nmonthly,0.1\n").toString("base64") });
  DRAFT_LIST = [{ id: "drf_quill", kind: "bot", proposerBotId: "bot_zoe", status: "accepted", why: "Changelogs keep slipping.", bot: { name: "Quill", soul: "Drafts the changelog.", skills: [], connectors: [] }, result: { botIds: ["bot_quill"] }, createdAt: t(0, 9, 0) }];
  PROTO_TIMELINES.set("zoe-home", (([
    { id: "d1", ts: t(3, 9, 0), kind: "assistant", text: "Monday: 2 new Sentry issues, both duplicates." },
    { id: "d2", ts: t(3, 9, 0), kind: "result", ok: true, durationMs: 2_000 },
    { id: "d3", ts: t(2, 9, 0), kind: "assistant", text: "Tuesday: nothing new." },
    { id: "d4", ts: t(2, 9, 0), kind: "result", ok: true, durationMs: 2_000 },
    { id: "y1", ts: t(1, 9, 0), kind: "assistant", text: "Morning sweep started." },
    { id: "y2", ts: t(1, 9, 0), kind: "result", ok: true, durationMs: 2_000 },
    { id: "y3", ts: t(1, 18, 40), kind: "assistant", text: "Sweep done, #812 is green." },
    { id: "y4", ts: t(1, 18, 40), kind: "result", ok: true, durationMs: 2_000 },
    { id: "r1", ts: t(0, 9, 0), kind: "user", text: "How did last night go?" },
    { id: "r2", ts: t(0, 9, 0), kind: "assistant", text: "I looked at last night's three failures." },
    { id: "r3", ts: t(0, 9, 1), kind: "assistant", text: "Two were the same timeout in `checkout.spec.ts`; the third is a real bug in the coupon code." },
    { id: "r4", ts: t(0, 9, 1), kind: "result", ok: true, durationMs: 2_000 },
    { id: "r5", ts: t(0, 9, 2), kind: "user", text: "Nice, ship it today?" },
    { id: "r6", ts: t(0, 9, 2), kind: "result", ok: true, durationMs: 1_000 },
    { id: "r7", ts: t(0, 9, 3), kind: "user", text: "and check it's up to date with main" },
    { id: "r8", ts: t(0, 9, 3), kind: "assistant", text: `Full log, in case it helps:\n\n${long}` },
    { id: "r9", ts: t(0, 9, 3), kind: "result", ok: true, durationMs: 2_000 },
    { id: "q1", ts: t(0, 9, 10), kind: "user", text: "Where is the coupon bug?" },
    { id: "q2", ts: t(0, 9, 10), kind: "assistant", text: "The coupon bug is in `applyDiscount()`: it rounds before subtracting." },
    { id: "q3", ts: t(0, 9, 10), kind: "result", ok: true, durationMs: 2_000 },
    { id: "q4", ts: t(0, 9, 12), kind: "user", text: "Does it hit the yearly plan too?", replyTo: { agentId: "zoe-home", itemId: "q2", snippet: "The coupon bug is in applyDiscount(): it rounds before subtracting." }, files: [{ fileId: "f_chart", name: "chart.png", kind: "image", width: 160, height: 100 }, { fileId: "f_csv", name: "export.csv", kind: "file" }] },
    { id: "q5", ts: t(0, 9, 12), kind: "assistant", text: "Yes. Specs is better at reviews, so I passed the fix on." },
    { id: "h1", ts: t(0, 9, 13), kind: "handoff", taskId: "hand1", to: "bot_specs", brief: "Review #809 before it merges. Focus on whether the cart mock hides real network bugs.", state: "working", startedAt: Date.now() - 4 * 60_000 },
    { id: "q6", ts: t(0, 9, 13), kind: "result", ok: true, durationMs: 2_000 },
    { id: "h2", ts: t(0, 9, 20), kind: "report", via: { kind: "report", from: "bot_specs", taskId: "hand1" }, text: "Reviewed #809: two nits, otherwise good to merge." },
    { id: "h3", ts: t(0, 9, 21), kind: "user", origin: "handoff", from: "Scout", via: { kind: "handoff", from: "bot_scout", taskId: "hand2", brief: "Write the incident note for last night's checkout timeouts." }, text: "Write the incident note for last night's checkout timeouts." },
    { id: "h4", ts: t(0, 9, 21), kind: "assistant", text: "Looking at the" },
    { id: "h5", ts: t(0, 9, 21), kind: "result", ok: false, durationMs: 1_000, stopped: { by: "owner" } },
    { id: "s1", ts: t(0, 9, 25), kind: "user", text: "Try the nightly digest again" },
    { id: "s2", ts: t(0, 9, 25), kind: "assistant", text: "Starting the digest" },
    { id: "s3", ts: t(0, 9, 25), kind: "result", ok: false, durationMs: 1_000, stopped: { by: "bot_scout" } },
    { id: "f1", ts: t(0, 9, 30), kind: "user", text: "Make me a bot for the changelog" },
    { id: "f2", ts: t(0, 9, 30), kind: "tool", call: { toolUseId: "tu-f2", name: "mcp__anywhere__propose_bot", detail: { kind: "other", input: {} }, status: "ok", output: '{"draftId":"drf_quill"}', durationMs: 40 } },
    { id: "f3", ts: t(0, 9, 30), kind: "assistant", text: "Done. Quill will draft the changelog from merged PRs." },
    { id: "f4", ts: t(0, 9, 31), kind: "result", ok: true, durationMs: 2_000 },
    { id: "f5", ts: t(0, 9, 38), kind: "user", text: "And the weekly summary?" },
    { id: "f6", ts: t(0, 9, 38), kind: "result", ok: false, durationMs: 1_000, error: "Claude hit its usage limit. It resets at 3:00 PM." },
  ] as Record<string, unknown>[]).map((it, i) => ({ seq: i + 1, ...it })) as unknown as Item[]));
  seqs.set("zoe-home", PROTO_TIMELINES.get("zoe-home")!.length);
  P5_MARKS.set("zoe-home/r3", { agentId: "zoe-home", itemId: "r3", reactions: ["🎉"], pinned: false });
}
// FIXTURE_BOT_P6=1 (with FIXTURE_BOT_PROTO): Zoe's chat holds phase 6's cards: two open asks and two answered, a question
// of two pages, six workers (queued, working, one waiting on a command, one on a question, two done) and a worker's PR
// with its merge check. bot.proof answers with a skipped test and edits outside Zoe's folders; Always answers bot.notice. bots.stop clears the running counts.
const BOT_P6 = BOT_PROTO && !!process.env.FIXTURE_BOT_P6;
const P6_ASKS = [
  { requestId: "zoe-ask-1", agentId: "zoe-home", toolName: "Bash", detail: { kind: "shell", command: "pnpm vitest run apps/web --reporter=dot" }, options: [{ id: "bot-always", label: "Always for Zoe" }] },
  { requestId: "zoe-ask-2", agentId: "zoe-home", toolName: "Bash", detail: { kind: "shell", command: "git push origin fix-coupon-rounding" }, options: [{ id: "bot-always", label: "Always for Zoe" }] },
  { requestId: "wk-ci", agentId: "zoe-w3", toolName: "Bash", detail: { kind: "shell", command: "gh run rerun 4417 --failed" }, options: [{ id: "bot-always", label: "Always for Zoe" }] },
  { requestId: "zoe-question", agentId: "zoe-home", toolName: "AskUserQuestion", detail: { kind: "other", name: "AskUserQuestion", input: { questions: [
    { question: "Which suites should run?", header: "Suites", options: ["Web", "iOS", "Go", "Desktop", "Protocol", "CLI", "Relay", "Android", "E2E"].map((label) => ({ label, description: "" })), multiSelect: true },
    { question: "Where should the fix go?", header: "Branch", options: [{ label: "main", description: "next release" }, { label: "release/0.1.89", description: "hotfix now" }, { label: "Both", description: "cherry-pick" }], multiSelect: false },
  ] } } },
];
if (BOT_P6) {
  const t = (h: number, m: number) => Date.now() - (9 * 60 + 42 - h * 60 - m) * 60_000;
  const ask = (id: string, ts: number, requestId: string, command: string, extra: Record<string, unknown> = {}) => ({ id, ts, kind: "ask", requestId, toolName: "Bash", detail: { kind: "shell", command }, ...extra });
  PROTO_TIMELINES.set("zoe-home", (([
    { id: "w1", ts: t(9, 0), kind: "user", text: "Look at last night's failures and fix what you can." },
    { id: "w2", ts: t(9, 0), kind: "assistant", text: "Started six workers on last night's failures." },
    { id: "w3", ts: t(9, 1), kind: "result", ok: true, durationMs: 2_000 },
    { id: "w4", ts: t(9, 20), kind: "delivery", taskIds: ["p6done"], childIds: ["zoe-w5"], titles: ["Use the cart mock in the checkout test"], agents: ["claude"], outcome: "done", prs: [{ taskId: "p6done", repo: "acme/zoes", number: 809 }] },
    { id: "a1", ts: t(9, 25), kind: "user", text: "Clean the cache and fetch main first." },
    ask("a2", t(9, 25), "zoe-done-1", "git fetch origin main", { answer: "once" }),
    ask("a3", t(9, 26), "zoe-done-2", "rm -rf node_modules/.cache", { answer: "denied" }),
    { id: "a4", ts: t(9, 26), kind: "result", ok: true, durationMs: 2_000 },
    { id: "a5", ts: t(9, 30), kind: "user", text: "Now run the web tests and push the coupon fix." },
    { id: "a6", ts: t(9, 30), kind: "tool", call: { toolUseId: "tu-q", name: "AskUserQuestion", status: "running", detail: P6_ASKS[3].detail } },
    ask("a7", t(9, 31), "zoe-ask-1", "pnpm vitest run apps/web --reporter=dot", { of: { n: 1, total: 2 } }),
    ask("a8", t(9, 31), "zoe-ask-2", "git push origin fix-coupon-rounding", { of: { n: 2, total: 2 } }),
  ] as Record<string, unknown>[]).map((it, i) => ({ seq: i + 1, ...it })) as unknown as Item[]));
  seqs.set("zoe-home", PROTO_TIMELINES.get("zoe-home")!.length);
  const w = (n: number, extra: Record<string, unknown>) => ({ taskId: `p6w${n}`, parentId: "zoe-home", childId: `zoe-w${n}`, agent: "claude", status: "working", createdAt: t(9, 0) + n * 1000, ...extra }) as unknown as Task;
  const step = (text: string, state: string) => ({ text, state });
  const worker = summaries.find((s) => s.id === "fix")!;
  Object.assign(worker, { tree: worker.cwd });
  tasks.set("zoe-home", [
    w(1, { title: "Weekly dependency sweep", agent: "codex", status: "queued", queuedFor: "slot", childId: "", branch: "deps-sweep" }),
    w(2, { title: "Fix flaky checkout test", branch: "fix-flaky-checkout", steps: [step("Read the checkout test", "done"), step("Running vitest · step 6", "cur"), step("Open a PR", "todo")], earlier: 5 }),
    w(3, { title: "Fix CI on main", branch: "fix-ci", steps: [step("Read the run log", "done"), step("Checkout test timed out", "fail"), step("Rerun failed jobs", "cur")], ask: { requestId: "wk-ci", agentId: "zoe-w3", command: "gh run rerun 4417 --failed" } }),
    w(4, { title: "Bump vitest to 3.2", agent: "codex", branch: "bump-vitest", question: "Pin to 3.2.0, or follow 3.2.x?" }),
    { ...w(5, { title: "Use the cart mock in the checkout test", status: "completed", settledAt: t(9, 20), branch: "fix-flaky-checkout", pr: { repo: "acme/zoes", number: 809 } }), taskId: "p6done",
      steps: [step("Found the network call", "done"), step("Used the cart mock", "done"), step("Opened #809", "done")], earlier: 2, total: 5,
      summary: "The test waited on a real network call. With the mock, 50 runs in a row passed.", diff: { additions: 6, deletions: 9, files: 2 } } as unknown as Task,
    w(6, { taskId: "p6branch", childId: "fix", title: "Fix stale terminal reveal", status: "completed", settledAt: t(9, 21), branch: "fix/restore-handoff", summary: "Restored the terminal after the hand-off." }),
  ]);
}
const P6_PROOF = { type: "bot.proof", botId: "bot_zoe", taskId: "p6done", tree: "/tmp/wt/fix-flaky-checkout", pr: { repo: "acme/zoes", number: 809, title: "Use the cart mock in the checkout test", url: "https://github.com/acme/zoes/pull/809", base: "main", head: "fix-flaky-checkout" }, checks: { passed: 11, failed: 0, pending: 0 }, mergeable: "MERGEABLE", behind: 0, diff: { additions: 6, deletions: 9, files: 2 }, flags: [{ kind: "skipped-test", text: "applies coupon on yearly plan" }, { kind: "outside-folders", paths: ["apps/api"] }] };
// FIXTURE_BOT_P7=1 (with FIXTURE_BOT_P6): phase 7's panel. Zoe works in three projects, starts new work right away, keeps
// to two folders and runs two commands without asking; her activity has done work this week and earlier; her Library
// answers bot.library with images, links, files and a pin, filtered, searched, sorted and paged two at a time.
const BOT_P7 = BOT_P6 && !!process.env.FIXTURE_BOT_P7;
if (BOT_P7) {
  const zoe = repoPath("app-android");
  BOT_LIST = BOT_LIST.map((b) => (b.id === "bot_zoe" ? { ...b, job: "Keeps main green and ships the fixes", projects: [zoe, repoPath("app-ios"), repoPath("marketing")], newWork: "now", folders: ["apps/web/**", "packages/ui/**"], allow: ["pnpm vitest run apps/web", "git status*"], agent: "claude", workers: ["codex"] } : b));
  AUTOMATIONS.push({ id: "pa4", name: "Review queue sweep", prompt: "Do your job: Review queue sweep.", provider: "claude", folder: zoe, schedule: { kind: "days", days: [1, 2, 3, 4, 5], time: "14:00" }, timeZone: "UTC", resultsTo: "home", enabled: false, botId: "bot_zoe" } as (typeof AUTOMATIONS)[number]);
}
const P7_DAY = 1440;
const P7_ACTIVITY = () => [
  activity("worker", "p7a", 2 * P7_DAY, "Fixed the coupon rounding", "completed", { agentId: "zoe-w5", bucket: "done", pr: { repo: "acme/zoes", number: 806 } }),
  activity("handoff", "p7b", 3 * P7_DAY, "Handed #809 to Specs", "answered", { bucket: "done" }),
  activity("worker", "p7c", 4 * P7_DAY, "Bump Go to 1.25", "failed", { bucket: "done" }),
  ...["Release notes 0.1.88", "Triage new issues", "Clean stale worktrees", "Draft the ADR", "Fix iOS launch crash", "Rename the plugin"].map((t, i) =>
    activity("run", `p7e${i}`, (i + 1) * 7 * P7_DAY + 60, t, "done", { bucket: "done" })),
];
const P7_LIBRARY = [
  { id: 1, kind: "file", title: "flaky-runs.csv", fileId: "f7a", at: now - 3 * P7_DAY * MIN, agentId: "zoe-home", itemId: "w2" },
  { id: 2, kind: "link", title: "github.com/acme/zoes/pull/809", url: "https://github.com/acme/zoes/pull/809", at: now - 2 * P7_DAY * MIN, agentId: "zoe-home", itemId: "w4" },
  { id: 3, kind: "pin", title: "Started six workers on last night's failures.", at: now - 60 * MIN, agentId: "zoe-home", itemId: "w2" },
  { id: 4, kind: "image", title: "checkout-error.png", fileId: "f7b", at: now - 30 * MIN, agentId: "zoe-home", itemId: "a5" },
  { id: 5, kind: "link", title: "sentry.io/acme/zoes/issues/4417", url: "https://sentry.io/acme/zoes/issues/4417", at: now - 10 * MIN, agentId: "zoe-home", itemId: "a5" },
];
const p7Verb = (ws: { send(s: string): unknown }, f: any): boolean => {
  if (!BOT_P7 || f.botId !== "bot_zoe") return false;
  if (f.type === "bot.attachment" && f.fileId === "f7b") {
    ws.send(JSON.stringify({ type: "bot.attachment", id: f.id, botId: f.botId, fileId: f.fileId, name: "checkout-error.png", data: P5_PNG }));
    return true;
  }
  if (f.type === "bot.activity") return ws.send(JSON.stringify({ type: "bot.activity", id: f.id, botId: f.botId, entries: P7_ACTIVITY() })), true;
  if (f.type !== "bot.library") return false;
  const of: Record<string, string> = { images: "image", links: "link", files: "file" };
  let list = P7_LIBRARY.filter((e) => (f.filter === "all" || e.kind === of[f.filter]) && (!f.query || e.title.toLowerCase().includes(String(f.query).toLowerCase())));
  list = list.sort((a, b) => (f.order === "oldest" ? a.at - b.at : b.at - a.at));
  const from = f.before ? list.findIndex((e) => e.id === f.before) + 1 : 0;
  const page = list.slice(from, from + 3);
  return ws.send(JSON.stringify({ type: "bot.library", id: f.id, botId: f.botId, entries: page, hasMore: from + 3 < list.length })), true;
};
const p6Verb = (ws: { send(s: string): unknown }, f: any): boolean => {
  if (!BOT_P6) return false;
  if (f.type === "bots.stop") {
    const workers = BOT_LIST.reduce((n, b) => n + Number(b.running ?? 0), 0);
    BOT_LIST = BOT_LIST.map((b) => ({ ...b, running: 0 }));
    ws.send(JSON.stringify({ type: "bots.stopped", id: f.id, turns: 0, workers, queued: 0 }));
    botLists(ws);
    return true;
  }
  // FIXTURE_P6_PROOF=slow holds the answer back so the skeleton shows; =fail answers with a problem.
  if (f.type === "bot.proof") {
    const answer = process.env.FIXTURE_P6_PROOF === "fail" ? { type: "bot.proof", id: f.id, botId: f.botId, taskId: f.taskId, problem: "failed", behind: 0, flags: [] } : { ...P6_PROOF, id: f.id };
    if (process.env.FIXTURE_P6_PROOF === "slow") setTimeout(() => ws.send(JSON.stringify(answer)), 60_000);
    else ws.send(JSON.stringify(answer));
    return true;
  }
  if (f.type === "gh.pr.merge") return ws.send(JSON.stringify({ type: "ack", id: f.id })), true;
  const asked = P6_ASKS.find((r) => r.requestId === f.requestId);
  if (f.type === "permission.resolve" && asked) {
    ws.send(JSON.stringify({ type: "permission.resolved", requestId: f.requestId, decision: f.decision }));
    if (f.option === "bot-always") ws.send(JSON.stringify({ type: "bot.notice", botId: "bot_zoe", text: "Saved to Zoe’s settings" }));
    const had = PROTO_TIMELINES.get("zoe-home")!.find((it: any) => it.requestId === f.requestId || (asked.toolName === "AskUserQuestion" && it.call?.name === "AskUserQuestion")) as any;
    if (had?.kind === "ask") item(ws as Ws, "zoe-home", { ...had, of: undefined, answer: f.option === "bot-always" ? "always" : f.decision === "deny" ? "denied" : "once" });
    if (had?.kind === "tool") {
      const said = Object.entries(f.answers ?? {}).map(([q, a]) => `"${q}"="${a}"`).join(", ");
      item(ws as Ws, "zoe-home", { ...had, call: { ...had.call, status: f.decision === "deny" ? "error" : "ok", output: `User has answered your questions: ${said}. You can now continue.` } });
    }
    return true;
  }
  return false;
};
const p5Marks = () => JSON.stringify({ type: "bot.marks", botId: "bot_zoe", marks: [...P5_MARKS.values()] });
const p5Verb = (ws: { send(s: string): unknown }, f: any): boolean => {
  if (!BOT_P5) return false;
  if ((f.type === "bot.open" || f.type === "bot.timeline") && f.botId === "bot_zoe") {
    ws.send(p5Marks());
    if (f.type === "bot.timeline") ws.send(JSON.stringify({ type: "bot.timeline", id: f.id, botId: f.botId, chats: [], hasOlder: false }));
    else ws.send(JSON.stringify({ type: "ack", id: f.id }));
    return true;
  }
  if (f.type === "bot.react" || f.type === "bot.pin") {
    const key = `${f.agentId}/${f.itemId}`;
    const m = P5_MARKS.get(key) ?? { agentId: f.agentId, itemId: f.itemId, reactions: [], pinned: false };
    if (f.type === "bot.pin") m.pinned = f.pinned;
    else m.reactions = m.reactions.includes(f.emoji) ? m.reactions.filter((e) => e !== f.emoji) : [...m.reactions, f.emoji];
    P5_MARKS.set(key, m);
    ws.send(JSON.stringify({ type: "ack", id: f.id }));
    ws.send(p5Marks());
    return true;
  }
  if (f.type === "bot.attachment.put") {
    const had = f.index === 0 ? "" : (P5_FILES.get(f.fileId)?.data ?? "");
    P5_FILES.set(f.fileId, { name: f.name, data: Buffer.concat([Buffer.from(had, "base64"), Buffer.from(f.data, "base64")]).toString("base64") });
    ws.send(JSON.stringify(f.last ? { type: "bot.attachment.done", id: f.id, botId: f.botId, fileId: f.fileId } : { type: "ack", id: f.id }));
    return true;
  }
  if (f.type === "bot.attachment" && P5_FILES.has(f.fileId)) {
    const file = P5_FILES.get(f.fileId)!;
    ws.send(JSON.stringify({ type: "bot.attachment", id: f.id, botId: f.botId, fileId: f.fileId, name: file.name, data: file.data }));
    return true;
  }
  if (f.type === "bot.worker.stop") return ws.send(JSON.stringify({ type: "ack", id: f.id })), true;
  return false;
};
// What pocketd echoes for the owner's message to a bot: its reply's snippet and its files, beside the text.
const p5Prompt = (ws: Ws, f: any): boolean => {
  if (!BOT_P5 || (!f.replyTo && !f.files?.length)) return false;
  const said = PROTO_TIMELINES.get(f.replyTo?.agentId ?? "")?.find((i) => (i as { id: string }).id === f.replyTo?.itemId) as { text?: string } | undefined;
  const replyTo = f.replyTo && { ...f.replyTo, snippet: (said?.text ?? "").replace(/`/g, "").slice(0, 80) };
  const files = (f.files ?? []).map((id: string) => {
    const name = P5_FILES.get(id)?.name ?? id;
    return { fileId: id, name, kind: /\.(png|jpe?g|gif|webp)$/i.test(name) ? "image" : "file" };
  });
  item(ws, f.agentId, { id: `u-${Date.now()}-${++userSeq}`, kind: "user", text: f.text, ...(replyTo ? { replyTo } : {}), ...(files.length ? { files } : {}) } as unknown as Item);
  setTimeout(() => reply(ws, f.agentId, "Got it.", 4), 1500);
  return true;
};
// U3: the gallery's templates ("Crew" and "SEO watcher", saved by the owner), and the first-run bots of FIXTURE_FIRST_RUN.
const BOT_TEMPLATES = [
  { id: "tpl_abcdefghijklmnop", name: "Crew", source: "user", connectors: [], automations: 0,
    members: [
      { key: "pm", name: "PM", model: "opus", access: "full", skills: ["plan-release", "write-spec"] },
      { key: "tech-lead", name: "Tech Lead", model: "opus", access: "full", skills: ["review-pr"] },
      { key: "designer", name: "Designer", model: "opus", access: "full" },
      { key: "qa", name: "QA", model: "sonnet", access: "full" },
      { key: "devops", name: "DevOps", model: "sonnet", access: "full" },
    ] },
  { id: "tpl_seo", name: "SEO watcher", source: "user", description: "Watches search rankings. Reports every morning.", connectors: ["search-console"], automations: 1,
    members: [{ key: "seo", name: "SEO watcher", access: "ask", skills: ["rank-report", "find-drops"] }] },
];
const FIRST_RUN_GREETED = process.env.FIXTURE_FIRST_RUN === "greeted";
const FIRST_RUN_ASKS = process.env.FIXTURE_FIRST_RUN === "asked";
const FIRST_RUN_SEEDED = FIRST_RUN_GREETED || FIRST_RUN_ASKS;
const FIRST_RUN_QUESTION = { questions: [{ question: "Com o que você quer que eu ajude mais?", header: "Ajuda", options: [{ label: "Revisar os PRs do app-android", description: "Você pediu reviews lá esta semana" }, { label: "Acompanhar os testes e2e instáveis", description: "Três sessões recentes foram sobre isso" }, { label: "Só quero testar primeiro", description: "" }], multiSelect: false }] };
const FIRST_RUN_TIMELINE = [
  { id: "fr-created", seq: 1, ts: now - 60_000, kind: "notice", created: true, text: "Scout was created" },
  { id: "fr-hello", seq: 2, ts: now - 55_000, kind: "assistant", text: "Oi, eu sou o Scout 👋\nVi que você anda mexendo no app-android." },
  ...(FIRST_RUN_ASKS ? [{ id: "fr-ask", seq: 3, ts: now - 54_000, kind: "tool", call: { toolUseId: "tu-fr-ask", name: "AskUserQuestion", status: "running", detail: { kind: "other", name: "AskUserQuestion", input: FIRST_RUN_QUESTION } } }] : []),
];
if (BOTS_V2 && process.env.FIXTURE_FIRST_RUN) {
  const home = (terminalId: string, botId: string, status: string, extra: Record<string, unknown>) => {
    const pm = summaries.find((s) => s.id === "ios-pm") as Record<string, unknown>;
    const s = { ...structuredClone(pm), id: terminalId, terminalId, status, ...extra } as Record<string, unknown> & { bot?: Record<string, unknown> };
    if (s.bot) s.bot.botId = botId;
    summaries.push(s as (typeof summaries)[number]);
  };
  home("scout-home", "bot_scout", FIRST_RUN_SEEDED ? "idle" : "working", {});
  home("nova-home", "bot_nova", "done", { failed: true, error: "claude exited with status 1" });
  BOT_LIST.push(
    { id: "bot_scout", name: "Scout", access: "ask", firstRun: true, kickoff: FIRST_RUN_GREETED ? "replied" : "running", terminalId: "scout-home", createdAt: now - 60_000 },
    { id: "bot_nova", name: "Nova", access: "ask", firstRun: true, kickoff: "no_reply", kickoffError: "Invalid API key · Please run /login", terminalId: "nova-home", createdAt: now - 120_000 },
  );
}
const botLists = (ws: { send(s: string): unknown }) => {
  if (process.env.FIXTURE_BOT_LIST === "loading") return;
  ws.send(JSON.stringify({ type: "bot.list", bots: BOT_LIST }));
  ws.send(JSON.stringify({ type: "group.list", groups: GROUP_LIST }));
};
// Refusals the bot screens' error states are captured against: a group, bot or draft id ending "_gone" is unknown.
const refused = (
  ws: { send(s: string): unknown },
  f: { type: string; id: string; botId?: string; groupId?: string; draftId?: string },
): boolean => {
  const gone = (id?: string) => !!id && id.endsWith("_gone");
  const code = gone(f.groupId) ? "unknown_group" : gone(f.botId) ? "unknown_bot" : gone(f.draftId) ? "draft_gone" : "";
  if (!code) return false;
  ws.send(JSON.stringify({ type: "error", id: f.id, code, message: `${code} (fixture)` }));
  return true;
};
// The bots.v2 verbs: every one is acked; a pause, a resume, a delete or a connector change changes the lists, which
// go out again. A connector named "…_gone" is refused, as pocketd refuses a config of no known type.
const botVerb = (ws: { send(s: string): unknown }, f: { type: string; id: string; botId?: string; groupId?: string; name?: string; patch?: Record<string, unknown> }) => {
  if (refused(ws, f)) return;
  if (f.type === "template.list") {
    ws.send(JSON.stringify({ type: "template.list", id: f.id, templates: BOT_TEMPLATES }));
    return;
  }
  if (f.type === "bot.connector.set" && f.name?.endsWith("_gone")) {
    ws.send(JSON.stringify({ type: "error", id: f.id, message: `${f.name}: a connector's type is stdio, http or sse` }));
    return;
  }
  const named = (b: Record<string, unknown>) => (b.connectors as string[] | undefined) ?? [];
  if (f.type === "bot.connector.set") {
    BOT_LIST = BOT_LIST.map((b) => (b.id === f.botId ? { ...b, connectors: [...named(b).filter((n) => n !== f.name), f.name!].sort() } : b));
  }
  if (f.type === "bot.connector.delete") {
    BOT_LIST = BOT_LIST.map((b) => (b.id === f.botId ? { ...b, connectors: named(b).filter((n) => n !== f.name) } : b));
  }
  if (f.type === "bot.update" && f.patch) {
    BOT_LIST = BOT_LIST.map((b) => (b.id === f.botId ? { ...b, ...f.patch } : b));
  }
  if (f.type === "group.update" && f.patch?.name !== undefined) {
    GROUP_LIST = GROUP_LIST.map((g) => (g.id === f.groupId ? { ...g, name: f.patch!.name } : g));
  }
  if (f.type === "bot.delete") {
    BOT_LIST = BOT_LIST.filter((b) => b.id !== f.botId);
    GROUP_LIST = GROUP_LIST.map((g) => ({ ...g, members: (g.members as string[]).filter((m) => m !== f.botId) }));
  }
  if (f.type === "group.delete") GROUP_LIST = GROUP_LIST.filter((g) => g.id !== f.groupId);
  if (f.type === "bot.create" && (f as { name?: string }).name === "Taken") {
    ws.send(JSON.stringify({ type: "error", id: f.id, code: "bot_exists", message: "a bot named Taken already exists" }));
    return;
  }
  if (f.type === "bot.create") {
    const { name, job, avatar } = f as { name?: string; job?: string; avatar?: string };
    BOT_LIST.push({ id: `bot_${++BOTS_MADE}`, name, job, avatar, access: "ask", firstRun: true, kickoff: "starting", codeWork: "todo", openAtOnce: 3, ticketQuiet: [], createdAt: Date.now() });
  }
  if (f.type === "bot.kickoff.retry") {
    BOT_LIST = BOT_LIST.map((b) => (b.id === f.botId ? { ...b, kickoff: "running", kickoffError: undefined } : b));
  }
  ws.send(JSON.stringify({ type: "ack", id: f.id }));
  botLists(ws);
};
// Bot files for U4's editor: bot.file.read answers from BOT_FILES; bot.file.write lands when its baseRevision is the file's
// revision, else it is refused stale_file with the revision now. FIXTURE_BOT_FILE_STALE=1 makes the first write find the
// soul rewritten by its bot, as first-run setup does.
const BOT_FILES: Record<string, { text: string; revision: string }> = {
  "bot_captain:SOUL.md": { text: "# Release captain\n\nI ship the Android app every second Tuesday.\n\n- Keep the changelog short.\n- Ask before a hotfix.", revision: "r1" },
  "bot_captain:MEMORY.md": { text: "", revision: "" },
  "bot_captain:skills/hotfix/SKILL.md": { text: "---\nname: hotfix\n---\n\nBranch from the release tag, fix, tag a patch.", revision: "d2" },
};
let staleOnce = !!process.env.FIXTURE_BOT_FILE_STALE;
let fileRev = 1;
const botFile = (ws: { send(s: string): unknown }, f: { type: string; id: string; botId?: string; path?: string; content?: string; baseRevision?: string }): boolean => {
  if (f.type !== "bot.file.read" && f.type !== "bot.file.write") return false;
  const key = `${f.botId}:${f.path}`;
  const file = BOT_FILES[key] ?? { text: "", revision: "" };
  const reply = (fl: { text: string; revision: string }) =>
    ws.send(JSON.stringify({ type: "bot.file", id: f.id, botId: f.botId, path: f.path, content: fl.text, revision: fl.revision }));
  if (f.type === "bot.file.read") {
    reply(file);
    return true;
  }
  if (staleOnce) {
    staleOnce = false;
    BOT_FILES[key] = { text: file.text + "\n- Greet new people by name.", revision: `r${++fileRev}` };
  }
  const now = BOT_FILES[key] ?? file;
  if (f.baseRevision !== now.revision) {
    ws.send(JSON.stringify({ type: "error", id: f.id, code: "stale_file", message: "The file changed since you opened it", detail: now.revision }));
    return true;
  }
  BOT_FILES[key] = { text: f.content ?? "", revision: `r${++fileRev}` };
  reply(BOT_FILES[key]);
  return true;
};
// U4's settings records: Release captain has an approved skill, one changed since approval (hotfix, task 56's file) and one
// it proposed. Approving, rejecting, accepting or dismissing changes them and sends them again.
let CAPTAIN_SKILLS: { name: string; sha: string; approved: boolean }[] = [
  { name: "release-notes", sha: "c1", approved: true },
  { name: "hotfix", sha: "d2", approved: false },
];
let U4_DRAFTS: Record<string, unknown>[] = [
  { id: "drf_skill", proposerBotId: "bot_captain", kind: "skill", status: "open", createdAt: now - 600_000, expiresAt: now + 14 * 86_400_000,
    why: "You asked me to keep the changelog short",
    skill: { name: "changelog", body: "Write the changelog from the merged pull request titles, newest first." } },
];
const u4Lists = (ws: { send(s: string): unknown }) => {
  ws.send(JSON.stringify({ type: "bot.skills", botId: "bot_captain", skills: CAPTAIN_SKILLS }));
  ws.send(JSON.stringify({ type: "draft.list", drafts: [...U4_DRAFTS, ...DRAFT_LIST] }));
};
const botSkillVerb = (ws: { send(s: string): unknown }, f: { type: string; id: string; name?: string; draftId?: string }): boolean => {
  if (f.type === "bot.skill.approve") CAPTAIN_SKILLS = CAPTAIN_SKILLS.map((s) => (s.name === f.name ? { ...s, approved: true } : s));
  else if (f.type === "bot.skill.reject") CAPTAIN_SKILLS = CAPTAIN_SKILLS.filter((s) => s.name !== f.name);
  else if ((f.type === "draft.accept" || f.type === "draft.dismiss") && f.draftId === "drf_skill") {
    if (f.type === "draft.accept") CAPTAIN_SKILLS = [...CAPTAIN_SKILLS, { name: "changelog", sha: "e3", approved: true }];
    U4_DRAFTS = [];
  } else if ((f.type === "draft.accept" || f.type === "draft.dismiss") && DRAFT_LIST.some((d) => d.id === f.draftId)) {
    // The Planner's proposals (task 48): accept or dismiss turns the card to Created or Dismissed.
    const status = f.type === "draft.accept" ? "accepted" : "dismissed";
    DRAFT_LIST = DRAFT_LIST.map((d) => (d.id === f.draftId ? { ...d, status } : d));
  } else return false;
  ws.send(JSON.stringify({ type: "ack", id: f.id }));
  u4Lists(ws);
  return true;
};
// P3's memory: Release captain has two New facts, three Kept and one Archived. Set and undo change them and send the
// memory again, with the latest change to each fact undoable.
type Fact = { id: string; text: string; state: string; source: { kind: string; label: string }; createdAt: number; changedAt: number; project?: string };
type MemoryEntry = { id: string; factId: string; change: string; actor: string; text: string; at: number; before?: Fact };
const fact = (id: string, text: string, state: string, kind: string, label: string, ago: number): Fact =>
  ({ id, text, state, source: { kind, label }, createdAt: now - ago * MIN, changedAt: now - ago * MIN });
let MEMORY: Fact[] = [
  fact("mem_6", "login.spec.ts is flaky: about 1 run in 6 on main", "new", "run", "run today 9:00", 40),
  fact("mem_5", "Linh owns the billing tests; tag her on real breaks", "new", "chat", "home chat", 95),
  fact("mem_4", "Never merge without asking", "kept", "chat", "home chat", 6 * 1440),
  fact("mem_3", "Release branches are cut on the second Tuesday", "kept", "ticket", "#42 merged", 8 * 1440),
  fact("mem_2", "Changelog lines start with a verb", "kept", "bot", "from Dev", 9 * 1440),
  fact("mem_1", "Start a worker session for each flaky test", "archived", "run", "run Nov 30 9:00", 10 * 1440),
];
if (process.env.FIXTURE_BOT_MEMORY) MEMORY.unshift({ ...fact("mem_7", "Keep the sidebar on the left", "kept", "chat", "home chat", 3 * 60), project: registered.get(repoPath("app-android"))!.id });
type Tidy = { merged: { from: string[]; into: string }[]; archived: string[] };
let MEMORY_LOG: (MemoryEntry & Partial<Tidy>)[] = [
  { id: "mch_7", factId: "", change: "tidied", actor: "tidy", text: "Tidied 5 lines: 2 merged, 3 moved to archive", at: now - 20 * MIN,
    merged: [
      { from: ["login.spec.ts is flaky: about 1 run in 6 on main", "login.spec.ts was fixed by PR #418"], into: "login.spec.ts was flaky (1 in 6) until PR #418 fixed it; flag it if it fails again" },
      { from: ["Never merge without asking", "Don't merge even when CI is green"], into: "Never merge, even when CI is green; ask first" },
    ],
    archived: ["Renovate opens PRs on Mondays", "CI uses Node 18", "The e2e suite takes 14 minutes"] },
  { id: "mch_6", factId: "mem_6", change: "added", actor: "bot", text: MEMORY[0].text, at: now - 40 * MIN },
  { id: "mch_5", factId: "mem_5", change: "added", actor: "bot", text: MEMORY[1].text, at: now - 95 * MIN },
  { id: "mch_4", factId: "mem_1", change: "archived", actor: "owner", text: MEMORY[5].text, at: now - 7 * 1440 * MIN, before: { ...MEMORY[5], state: "kept" } },
  { id: "mch_3", factId: "mem_4", change: "kept", actor: "owner", text: MEMORY[2].text, at: now - 6 * 1440 * MIN + 8 * MIN, before: { ...MEMORY[2], state: "new" } },
  { id: "mch_2", factId: "mem_4", change: "added", actor: "bot", text: MEMORY[2].text, at: now - 6 * 1440 * MIN },
];
let memoryRev = 7;
const memorySnapshot = (id = "") => {
  const latest = new Set<string>();
  const history = MEMORY_LOG.map(({ before: _, ...e }) => {
    const undoable = !latest.has(e.factId);
    latest.add(e.factId);
    return { ...e, undoable };
  });
  return JSON.stringify({ type: "bot.memory", id, botId: "bot_captain", facts: MEMORY, history });
};
const botMemoryVerb = (ws: { send(s: string): unknown }, f: { type: string; id: string; botId?: string; factId?: string; entryId?: string; state?: string; text?: string; forget?: boolean }): boolean => {
  if (BOT_PROTO && f.type === "bot.memory") {
    const facts = f.botId === "bot_zoe" ? [
      fact("mem_2", "Write the changelog in plain English.", "kept", "chat", "home chat", 95),
      fact("mem_1", "Run the checkout suite before opening a release PR.", "kept", "chat", "home chat", 120),
    ] : [];
    ws.send(JSON.stringify({ type: "bot.memory", id: f.id, botId: f.botId, facts, history: [] }));
    return true;
  }
  if (!f.type.startsWith("bot.memory") || f.botId !== "bot_captain") return false;
  const log = (factId: string, change: string, text: string, before?: Fact) => MEMORY_LOG.unshift({ id: `mch_${++memoryRev}`, factId, change, actor: "owner", text, at: Date.now(), before });
  if (f.type === "bot.memory.set") {
    const was = MEMORY.find((m) => m.id === f.factId);
    if (!was) return ws.send(JSON.stringify({ type: "error", id: f.id, code: "unknown_fact", message: "That fact is gone" })), true;
    if (f.forget) {
      MEMORY = MEMORY.filter((m) => m !== was);
      log(was.id, "forgotten", was.text, was);
    } else {
      const next = { ...was, state: f.state ?? was.state, text: f.text ?? was.text, changedAt: Date.now() };
      MEMORY = MEMORY.map((m) => (m === was ? next : m));
      log(was.id, f.text ? "edited" : f.state ?? "edited", next.text, was);
    }
  } else if (f.type === "bot.memory.undo") {
    const e = MEMORY_LOG.find((x) => x.id === f.entryId);
    if (!e || MEMORY_LOG.find((x) => x.factId === e.factId) !== e) return ws.send(JSON.stringify({ type: "error", id: f.id, code: "not_undoable", message: "Only the latest change to a fact can be undone" })), true;
    MEMORY_LOG = MEMORY_LOG.filter((x) => x !== e);
    MEMORY = e.before ? [...MEMORY.filter((m) => m.id !== e.factId), e.before] : MEMORY.filter((m) => m.id !== e.factId);
  }
  if (f.type !== "bot.memory") ws.send(JSON.stringify({ type: "ack", id: f.id }));
  ws.send(memorySnapshot(f.type === "bot.memory" ? f.id : ""));
  return true;
};
// P4's activity: Release captain has tickets, runs, handoffs and memory changes over a week; every other bot has none.
// FIXTURE_BOT_ACTIVITY=error refuses the ask, so the view shows its error state.
const activity = (kind: string, key: string, ago: number, title: string, state: string, extra: Record<string, unknown> = {}) =>
  ({ id: `${kind}:${key}`, kind, at: now - ago * MIN, title, state, ...extra });
const ACTIVITY = [
  activity("ticket", "t7", 7, "Trim scrollback under memory pressure", "live", { ticketId: "t7", number: 7, status: "needsYou" }),
  activity("ticket", "t9", 22, "Rename groups inline in the sidebar", "live", { ticketId: "t9", number: 9, status: "done" }),
  activity("run", "wake_au7_1", 40, "Woke on schedule: Reviewed 3 pull requests and left 2 comments", "done", { trigger: "schedule", automationId: "au7", agentId: "crash", endedAt: now - 40 * MIN + 112_000 }),
  activity("memory", "mch_6", 41, "Remembered “login.spec.ts is flaky: about 1 run in 6 on main”", "added", { detail: "from run today 9:00", undo: "mch_6" }),
  activity("run", "wake_au7_2", 1440 + 30, "Woke on schedule: cargo test failed in composer.rs", "failed", { trigger: "schedule", automationId: "au7", agentId: "haptics", endedAt: now - (1440 + 30) * MIN + 48_000 }),
  activity("handoff", "dlg_1", 1440 + 90, "Asked Dev to look at the flaky login test", "answered", { detail: "Dev answered" }),
  activity("ticket", "t11", 1440 + 200, "Reveal worktree in Finder", "closed", { ticketId: "t11", number: 11, closedWhy: "merged" }),
  activity("memory", "mch_3", 2 * 1440, "Kept “Never merge without asking”", "kept", { detail: "by you" }),
  activity("run", "wake_au7_3", 2 * 1440 + 10, "Woke on schedule", "quiet", { trigger: "schedule", automationId: "au7", agentId: "split", endedAt: now - (2 * 1440 + 10) * MIN + 9_000 }),
  activity("handoff", "dlg_2", 3 * 1440, "Asked QA to retest the Android build", "noanswer", { detail: "QA didn't answer" }),
  activity("ticket", "t12", 3 * 1440 + 60, "Try a denser session list", "closed", { ticketId: "t12", number: 12, closedWhy: "closed" }),
];
// FIXTURE_BOT_P4: the captain's earlier chat (a delivered PR, a connector it asked for, a file it made), its activity
// sorted into Now / Up next / Done with a worker that opened a PR, and the verbs that read them.
const EARLIER = [
  { id: "e1", seq: 0, kind: "user", text: "Ship the Android 2.4 release notes." },
  { id: "e2", seq: 1, kind: "assistant", text: "Dev opened the release-notes PR. I need Linear to close the release tickets." },
  { id: "e3", seq: 2, kind: "delivery", taskIds: ["tk_1"], childIds: ["fix-dev"], titles: ["Write release notes"], agents: ["claude"], outcome: "done", prs: [{ taskId: "tk_1", repo: "acme/app-android", number: 412 }] },
  { id: "e4", seq: 3, kind: "connector_request", name: "linear", reason: "To close the 2.4 tickets once the notes merge." },
  { id: "e5", seq: 4, kind: "file", botId: "bot_captain", fileId: "f_notes", name: "release-notes-2.4.md", size: 18_432 },
  { id: "e6", seq: 5, kind: "result", ok: true, durationMs: 9_000 },
].map((i) => ({ ...i, ts: now - (1440 + 60 - i.seq) * MIN }));
const P4_ACTIVITY = [
  ...(process.env.FIXTURE_BOT_MEMORY ? [activity("worker", "fix-rev", 120, "Fix the coupon rounding", "completed", { agentId: "fix-rev", bucket: "done", endedAt: now - 120 * MIN, recalled: [{ id: "mem_7", text: "Keep the sidebar on the left", project: registered.get(repoPath("app-android"))!.id, source: { kind: "chat", label: "home chat" } }, { id: "mem_3", text: "Release branches are cut on the second Tuesday", source: { kind: "ticket", label: "#42 merged" } }] })] : []),
  activity("worker", "tk_2", 5, "Bump react-native to 0.77", "running", { agentId: "fix-dev", detail: "Dev", bucket: "now", pr: { repo: "acme/app-android", number: 415 } }),
  activity("run", "wake_au7_0", 1, "Woke on schedule", "held", { trigger: "schedule", automationId: "au7", bucket: "next" }),
  activity("worker", "tk_1", 1440 + 50, "Write release notes", "done", { agentId: "fix-dev", detail: "Dev", endedAt: now - (1440 + 50) * MIN, bucket: "done", pr: { repo: "acme/app-android", number: 412 } }),
  ...ACTIVITY.map((e) => ({ ...e, bucket: e.state === "live" && e.status !== "done" ? "now" : "done" })),
];
const botChatVerb = (ws: { send(s: string): unknown }, f: { type: string; id: string; botId?: string; fileId?: string }): boolean => {
  if (f.type === "bot.read") return ws.send(JSON.stringify({ type: "ack", id: f.id })), true;
  if (f.type === "bot.timeline")
    return ws.send(JSON.stringify({ type: "bot.timeline", id: f.id, botId: f.botId, chats: f.botId === "bot_captain" ? [{ agentId: process.env.FIXTURE_BOT_HOST ? "devbox/a9" : "fix-old", startedAt: EARLIER[0].ts, items: EARLIER }] : [], hasOlder: false })), true;
  if (f.type === "bot.attachment")
    return ws.send(JSON.stringify({ type: "bot.attachment", id: f.id, botId: f.botId, fileId: f.fileId, name: "release-notes-2.4.md", data: Buffer.from("# Android 2.4\n").toString("base64") })), true;
  return false;
};
// FIXTURE_SUGGESTIONS=1: a review of the Release captain's work suggests two next steps; bot.suggestion.dismiss takes
// one down and the activity goes out again.
let SUGGESTIONS: Record<string, unknown>[] = process.env.FIXTURE_SUGGESTIONS
  ? [
      { id: "worker:w-build", at: Date.now() - 20 * 60_000, title: "Worker failed: Check the release build", why: "./gradlew assembleRelease exited 1: lint found 3 errors", agentId: "fix", taskId: "w-build" },
      { id: "run:r-nightly", at: Date.now() - 3 * 3_600_000, title: "Run failed: Nightly smoke test", why: "adb: device offline", agentId: "fix" },
    ]
  : [];
const botActivityVerb = (ws: { send(s: string): unknown }, f: { type: string; id: string; botId?: string; suggestionId?: string }): boolean => {
  if (f.type === "bot.suggestion.dismiss") {
    SUGGESTIONS = SUGGESTIONS.filter((s) => s.id !== f.suggestionId);
    ws.send(JSON.stringify({ type: "ack", id: f.id }));
    f = { type: "bot.activity", id: "", botId: f.botId };
  }
  if (f.type !== "bot.activity") return false;
  if (process.env.FIXTURE_BOT_ACTIVITY === "error") return ws.send(JSON.stringify({ type: "error", id: f.id, code: "internal", message: "activity unavailable" })), true;
  const captain = f.botId === "bot_captain";
  ws.send(JSON.stringify({ type: "bot.activity", ...(f.id ? { id: f.id } : {}), botId: f.botId, entries: captain ? (BOT_P4 ? P4_ACTIVITY : ACTIVITY) : [], ...(captain && SUGGESTIONS.length ? { suggestions: SUGGESTIONS } : {}) }));
  return true;
};
let droppedPrompt = false;
let downUntil = 0;

let browserWs: Ws | undefined;
const browserWaits = new Map<string, (result: any) => void>();
const browse = (agentId: string, tool: string, args: object = {}) => new Promise<any>((done) => {
  if (!browserWs) return done({ error: "Use browser_open first" });
  const id = `browser-${browserWaits.size}-${Date.now()}`;
  const timer = setTimeout(() => browserWaits.get(id)?.({ error: "Use browser_open first" }), 30_000);
  browserWaits.set(id, (result) => {
    clearTimeout(timer);
    browserWaits.delete(id);
    done(result);
  });
  browserWs.send(JSON.stringify({ type: "browser.request", id, agentId, tool, args, deadline: Date.now() + 30_000 }));
});
const BROWSER_DEMO = `<!doctype html><title>Release checklist</title><style>
body{font:16px -apple-system,system-ui;margin:0;background:#f6f7f9;color:#1d2330}main{max-width:560px;margin:48px auto;padding:0 24px}
h1{font-size:28px}form{display:flex;gap:8px}input{flex:1;padding:10px 12px;border:1px solid #c9ced8;border-radius:8px;font:inherit}
button{padding:10px 16px;border:0;border-radius:8px;background:#1d2330;color:#fff;font:inherit}li{background:#fff;margin:8px 0;padding:12px 14px;border-radius:8px;list-style:none}
ul{padding:0}</style><main><h1>Release checklist</h1><p>Steps before 0.1.101 ships.</p>
<form onsubmit="event.preventDefault();const li=document.createElement('li');li.textContent=title.value;list.append(li);title.value=''">
<input id="title" placeholder="Add a step"><button id="add">Add</button></form><ul id="list"><li>Changelog written</li><li>Smoke test on macOS</li></ul>
${Array.from({ length: 12 }, (_, i) => `<p>Note ${i + 1}: keep the release notes short and plain.</p>`).join("")}</main>`;
const BROWSER_DEMO_DARK = BROWSER_DEMO.replace("</style>", "body{background:#1b1b1d;color:#d6d6d6}input{background:#232326;color:#d6d6d6;border-color:#3a3a3e}button{background:#d6d6d6;color:#1b1b1d}li{background:#232326}</style>");
const demoPage = (path: string) => {
  const page = { "/browser-demo": BROWSER_DEMO, "/browser-demo-dark": BROWSER_DEMO_DARK }[path];
  return page ? new Response(page, { headers: { "content-type": "text/html" } }) : new Response("fixture");
};
// The agent works through the demo, then its turn ends: its page keeps the tab but shows no glow or pill.
const browserDemo = async (ws: Ws, agentId: string, dark = false) => {
  // Kept in the summary too, so a full list sent meanwhile carries it.
  const status = (to: string) => {
    const s = summaries.find((s) => s.id === agentId);
    if (s) s.status = to;
    update(ws, agentId, to);
  };
  status("working");
  try {
    await drive(agentId, dark);
  } finally {
    status("idle");
  }
};

const drive = async (agentId: string, dark: boolean) => {
  const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const log = (step: string, result: any) => console.log(`[fixture] browser ${step}: ${JSON.stringify(result).slice(0, 160)}`);
  await pause(3000);
  log("open", await browse(agentId, "browser_open", { url: `http://127.0.0.1:${port}/browser-demo${dark ? "-dark" : ""}` }));
  const steps: [string, object][] = [
    ["browser_snapshot", {}],
    ["browser_screenshot", {}],
    ["browser_act", { action: "fill", selector: "#title", value: "Record the agent glow" }],
    ["browser_act", { action: "click", selector: "#add" }],
    ["browser_act", { action: "scroll", delta: 320 }],
    ["browser_act", { action: "scroll", delta: -320 }],
    ["browser_act", { action: "fill", selector: "#title", value: "Open the PR" }],
    ["browser_act", { action: "click", selector: "#add" }],
  ];
  const until = Date.now() + 40_000;
  for (let i = 0; Date.now() < until; i++) {
    await pause(1400);
    const [tool, args] = steps[i % steps.length];
    const result = await browse(agentId, tool, args);
    log(tool, result);
    if (result?.error?.includes("stepped in")) log("browser_snapshot", await browse(agentId, "browser_snapshot"));
    if (result?.error === "Use browser_open first") return;
  }
};

Bun.serve({
  port,
  fetch: (req, server) => (server.upgrade(req) ? undefined : demoPage(new URL(req.url).pathname)),
  websocket: {
    message(ws, raw) {
      const f = JSON.parse(raw.toString());
      // What the desktop sent, for checks that a click or key reached pocketd. A connector's secrets are logged by
      // name only: their values never land in a capture file (task 64).
      const logged = f.secrets ? JSON.stringify({ ...f, secrets: Object.fromEntries(Object.keys(f.secrets).map((k) => [k, "[redacted]"])) }) : raw;
      if (process.env.FIXTURE_LOG) appendFileSync(process.env.FIXTURE_LOG, logged + "\n");
      if (f.type === "browser.result") {
        browserWaits.get(f.id)?.(f.result);
        return;
      }
      if (f.type === "hello") {
        if (f.caps?.includes("browser.v1")) browserWs = ws;
        if (f.caps?.includes("session-move.v1") && SCOPES.includes("owner")) moveClients.add(ws);
        const remoteState = f.caps?.includes("remote-control-state.v1") ? ["remote-control-state.v1"] : [];
        if (f.caps?.includes("machine-policy.v1") && SCOPES.includes("owner")) {
          remoteState.push("machine-policy.v1");
          machineClients.add(ws);
        }
        if(f.caps?.includes("share-work.v1") && SCOPES.includes("owner")) {taskClients.add(ws);remoteState.push("share-work.v1");}
        if (f.caps?.includes("host-links.v1") && SCOPES.includes("owner")) {hostLinkClients.add(ws);remoteState.push("host-links.v1");}
        if (moveClients.has(ws)) remoteState.push("session-move.v1");
        if (f.caps?.includes("board-run.v1")) remoteState.push("board-run.v1");
        if (f.caps?.includes("board-comments.v1")) remoteState.push("board-comments.v1");
        ws.send(JSON.stringify({ type: "hello.ok", id: f.id, serverId: "fixture", hostname: "fixture", protocolVersion: 3, caps: ["pair.v1", "scopes.v1", "summary.v2", "host.v1", "suggest.v1", "automations.v1", "board.v1", "locals.v1", "settings.v1", "access.v1", "workspace.v1", "worktrees.v1", ...(process.env.FIXTURE_IGNORED ? ["project-ignored.v1", "session-move-options.v1"] : []), ...(process.env.FIXTURE_RETITLE ? ["names.v1", "retitle.v1"] : []), ...(process.env.FIXTURE_REGISTRY ? ["registry.v2"] : []), ...(DESIGN ? ["design.v1"] : []), ...(DESIGN_AGENT && f.caps?.includes("design-agent.v1") ? ["design-agent.v1"] : []), ...(process.env.FIXTURE_NO_ORCHESTRATOR ? [] : ["orchestrator.v1"]), ...(process.env.FIXTURE_NO_HOSTS ? [] : ["hosts.v1"]), ...(process.env.FIXTURE_DELIVERY ? ["delivery.v1"] : []), ...(CHECKPOINTS && f.caps?.includes("checkpoint.v1") ? ["checkpoint.v1"] : []), ...(BOTS_V2 ? ["bots.v2"] : []), ...(f.caps?.includes("cloud.v1") ? ["cloud.v1"] : []), ...(process.env.FIXTURE_BOAT && f.caps?.includes("boat.v1") ? ["boat.v1"] : []), ...(process.env.FIXTURE_SIM_URL && f.caps?.includes("sim.v1") ? ["sim.v1"] : []), ...remoteState], protocol: { min: 3, max: 3 }, scopes: SCOPES, host: { tailnet: false, keepingAwake: true } }));
        if (f.caps?.includes("cloud.v1")) ws.send(JSON.stringify({ type: "cloud.status", ...cloud }));
        ws.send(JSON.stringify({ type: "agent.list", agents: [...summaries.map(withRemote), ...(ONE_SIDEBAR ? [{ ...summaries[0], id: "10-0-4-12/holder", terminalId: "10-0-4-12/holder", title: "Holder survives a pocketd crash", cwd: "//10-0-4-12/home/dev/code/app-android-holder", status: "idle", chatOnly: true, attached: true }] : [])] }));
        if (process.env.FIXTURE_REGISTRY) ws.send(registryList());
        ws.send(projectList());
        const none = process.env.FIXTURE_NO_AUTOMATIONS === "1";
        ws.send(JSON.stringify({ type: "automations", automations: none ? [] : AUTOMATIONS, runs: none ? [] : RUNS }));
        if (BOTS_V2) {
          botLists(ws);
          if (process.env.FIXTURE_BOTS) u4Lists(ws);
          if (BOT_P6) for (const request of P6_ASKS) ws.send(JSON.stringify({ type: "permission.request", request }));
          if (FIRST_RUN_ASKS) ws.send(JSON.stringify({ type: "permission.request", request: { requestId: "question-first-run", agentId: "scout-home", toolName: "AskUserQuestion", detail: { kind: "other", name: "AskUserQuestion", input: FIRST_RUN_QUESTION } } }));
          if (BOT_PROTO) ws.send(JSON.stringify({ type: "permission.request", request: { requestId: "question-scout", agentId: "scout-home", toolName: "AskUserQuestion", detail: { kind: "other", name: "AskUserQuestion", input: { questions: [{ question: "The fix changes title regen for everyone. Ship it behind the `title_regen` flag first, or to everyone?", header: "Ship", options: [{ label: "Behind a flag", description: "" }, { label: "To everyone", description: "" }], multiSelect: false }] } } } }));
          else if (!process.env.FIXTURE_BOTS) ws.send(JSON.stringify({ type: "draft.list", drafts: [] }));
        }
        if (boardMode === "loading") setTimeout(() => ws.send(boardSnapshot()), 8000);
        else ws.send(boardSnapshot());
        if (!process.env.FIXTURE_NO_HOSTS) ws.send(JSON.stringify({ type: "host.list", hosts }));
        if (machineClients.has(ws)) ws.send(machinePolicyList());
        if (taskClients.has(ws)) ws.send(taskSettingsList());
        if (hostLinkClients.has(ws)) ws.send(hostLinksList());
        if (moveClients.has(ws)) ws.send(moveList());
        hostsWs = ws;
        // FIXTURE_SUBAGENT_CLOSE_MS=<ms>: the FIXTURE_SUBAGENT session and its subagent close after that long.
        if (process.env.FIXTURE_SUBAGENT && process.env.FIXTURE_SUBAGENT_CLOSE_MS) {
          setTimeout(() => {
            for (const id of [process.env.FIXTURE_SUBAGENT!, `${process.env.FIXTURE_SUBAGENT}-sub`, `devbox/${process.env.FIXTURE_SUBAGENT}-hsub`]) {
              exit(ws, id);
              const i = sessions.findIndex((s) => s.id === id);
              if (i >= 0) sessions.splice(i, 1);
            }
            announce();
          }, Number(process.env.FIXTURE_SUBAGENT_CLOSE_MS));
        }
        for (const a of scenario.agents.filter((a) => a.waiting)) {
          if (boardMode === "question" && a.id === "fix") ask(ws, a.id, "question");
          else ws.send(JSON.stringify({ type: "permission.request", request: { requestId: `ask-${a.id}`, agentId: a.id, toolName: "Bash", detail: { kind: "shell", command: a.waiting } } }));
        }
      }
      if (moveVerb(ws,f)) return;
      if (designVerb(ws, f)) return;
      if (process.env.FIXTURE_SIM_URL && f.type === "sim.open") {
        ws.send(JSON.stringify({ type: "sim.opened", id: f.id, url: process.env.FIXTURE_SIM_URL }));
        return;
      }
      if (f.type === "agent.prompt") {
        const m=[...moveStates.values()].find(m=>m.agentId===f.agentId && ["waiting","packing","sending","opening"].includes(m.state));
        if (m) {if (!moveClients.has(ws) || m.state!=="waiting") {ws.send(JSON.stringify({type:"error",id:f.id,message:"Prompts wait until the move finishes"}));return;}
          if (!m.held.some((h:any)=>h.id===f.id)) m.held.push({id:f.id,text:f.text});ws.send(JSON.stringify({type:"ack",id:f.id}));moveUpdate(ws,m);return;
        }
      }
      if (process.env.FIXTURE_BOAT && (f.type.startsWith("boat.") || f.type === "host.wake" || f.type === "host.sleep")) boatVerb(ws, f);
      else if (f.type.startsWith("host.")) hostVerb(ws, f);
      if (f.type.startsWith("board.")) boardVerb(ws, f);
      if (p5Verb(ws, f)) return;
      if (p7Verb(ws, f)) return;
      if (p6Verb(ws, f)) return;
      if (BOTS_V2 && !botFile(ws, f) && !botSkillVerb(ws, f) && !botMemoryVerb(ws, f) && !botActivityVerb(ws, f) && !((BOT_P4 || process.env.FIXTURE_BOT_HOST) && botChatVerb(ws, f)) && /^(bot|group|draft|template)\./.test(f.type)) botVerb(ws, f);
      if (process.env.FIXTURE_REGISTRY && registryVerb(f)) {
        ws.send(JSON.stringify({ type: "ack", id: f.id }));
        ws.send(registryList());
        ws.send(projectList());
      }
      if (process.env.FIXTURE_IGNORED && f.type === "project.ignored.list") {
        const files = [{ path: ".env", size: 120 }, ...Array.from({ length: Number(process.env.FIXTURE_IGNORED) }, (_, i) => ({ path: `output/run/file-${String(i + 1).padStart(2, "0")}.log`, size: 1024 * (i + 1) }))];
        ws.send(JSON.stringify({ type: "project.ignored", id: f.id, files }));
        return;
      }
      if (f.type === "worktree.inspect" || f.type === "worktree.delete") {
        try {
          if (f.type === "worktree.inspect") {
            const reply = JSON.stringify({ type: "worktree.inspect", id: f.id, ...inspect(f.path) });
            setTimeout(() => ws.send(reply), Number(process.env.FIXTURE_INSPECT_MS ?? 0));
          }
          else {
            deleteTree(f);
            ws.send(projectList());
            ws.send(JSON.stringify({ type: "ack", id: f.id }));
          }
        } catch (e) {
          ws.send(JSON.stringify({ type: "error", id: f.id, code: "git_failed", message: String(e) }));
        }
      }
      if (f.type === "cloud.login") {
        cloud = { ...CLOUD_OUT, pending: CLOUD_CODE };
        ws.send(JSON.stringify({ type: "cloud.login", id: f.id, ...CLOUD_CODE }));
        ws.send(JSON.stringify({ type: "cloud.status", ...cloud }));
      }
      if (f.type === "cloud.cancel" || f.type === "cloud.logout" || f.type === "cloud.deleteAccount") {
        cloud = CLOUD_OUT;
        ws.send(JSON.stringify({ type: "cloud.status", id: f.id, ...cloud }));
      }
      if (CLOUD_SESSIONS && f.type === "cloud.token") {
        ws.send(JSON.stringify(f.hostId === "cloud-runner"
          ? { type: "cloud.token", id: f.id, token: cloudToken, expiresAt: Date.now() + 3_600_000 }
          : { type: "error", id: f.id, message: "Unknown fixture machine" }));
      }
      if (f.type === "cloud.machines") ws.send(machinesFrame(f.id));
      if (f.type === "cloud.devices") ws.send(JSON.stringify({ type: "cloud.devices", id: f.id, devices: cloudDevices }));
      if (f.type === "cloud.revoke") {
        cloudDevices = cloudDevices.filter((d) => d.id !== f.deviceId);
        ws.send(JSON.stringify({ type: "cloud.devices", id: f.id, devices: cloudDevices }));
      }
      if (f.type === "pair.begin") {
        const code = "abcdefghijklmnopqrstuv";
        ws.send(JSON.stringify({ type: "pair.offer", id: f.id, url: `anywhere://pair?v=1&h=100.64.0.1:4517&c=${code}`, code, expiresAt: Date.now() + 300_000 }));
      }
      // FIXTURE_HOST_ONLY: every chat has three tasks whose sessions run on linked hosts, so none is in agent.list.
      // FIXTURE_HOST_DOWN=1 tags them: the second runs on devbox (online), the third on 10.0.4.12 (retrying).
      const hostOnly = (id: string): Task[] => process.env.FIXTURE_HOST_ONLY ? TASKS.map(([title, agent, model], i) => ({ taskId: `${id}-host${i + 1}`, parentId: id, childId: `${process.env.FIXTURE_HOST_DOWN ? (i === 2 ? "10-0-4-12/" : "devbox/") : ""}${id}-host-c${i + 1}`, title, agent, model, status: "working", ...(i === 0 && { question: "Which test runner?" }), createdAt: Date.now() + i })) : [];
      if (f.type === "agent.delegations") ws.send(JSON.stringify({ type: "agent.delegations", id: f.id, agentId: f.agentId, items: tasks.get(f.agentId) ?? hostOnly(f.agentId) }));
      if (f.type === "agent.timeline" && childTimelines.has(f.agentId)) ws.send(JSON.stringify({ type: "agent.timeline", agentId: f.agentId, items: childTimelines.get(f.agentId) }));
      if (f.type === "agent.timeline" && f.beforeSeq != null) ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: f.agentId, ...paged((held.get(f.agentId) ?? []).filter((i) => i.seq < f.beforeSeq), f.limit) }));
      else if (FIRST_RUN_SEEDED && f.type === "agent.timeline" && f.agentId === "scout-home") ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: f.agentId, ...paged(FIRST_RUN_TIMELINE, f.limit) }));
      else if (BOT_PROTO && f.type === "agent.timeline" && PROTO_TIMELINES.has(f.agentId)) ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: f.agentId, ...paged(PROTO_TIMELINES.get(f.agentId)!, f.limit) }));
      else if (BOTS_V2 && process.env.FIXTURE_BOTS && f.type === "agent.timeline" && f.agentId === "ios-pm") ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: "ios-pm", ...paged(stamp("ios-pm", PLANNER_HOME), f.limit) }));
      else if (f.type === "agent.timeline") {
        const a = scenario.agents.find((a) => a.id === f.agentId);
        if (a) {
          // Kept once numbered, so a reload after a rewind finds the same seqs the turns name.
          const all = a.id === CHAT_AGENT && held.has(a.id) ? held.get(a.id)! : process.env.FIXTURE_BOT_MEMORY && a.id === "fix" ? LESSON_CHAT() : timeline(a);
          const items = all.filter((i: any) => i.seq < (cutFrom.get(a.id) ?? Infinity));
          held.set(a.id, items);
          ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: a.id, ...paged(items, f.limit) }));
        } else if (summaries.some((s) => s.id === f.agentId)) {
          // As pocketd: a session just created answers with what it has so far, nothing until its prompt echoes.
          ws.send(JSON.stringify({ type: "agent.timeline", id: f.id, agentId: f.agentId, ...paged([], f.limit) }));
        }
        if (a?.id === CHAT_AGENT && CHECKPOINTS) for (const turn of checkpointTurns(a.id)) ws.send(JSON.stringify({ type: "checkpoint.update", agentId: a.id, turn }));
        if (a?.id === CHAT_AGENT && firstChat.at(-1)?.kind === "user") reply(ws, a.id);
        if (a?.id === CHAT_AGENT && process.env.FIXTURE_CHAT === "permissions") ask(ws, a.id, "permission");
      }
      if (f.type === "checkpoint.list") ws.send(JSON.stringify({ type: "checkpoint.list", id: f.id, agentId: f.agentId, turns: checkpointTurns(f.agentId) }));
      if (f.type === "checkpoint.preview") {
        const later = checkpointTurns(f.agentId).filter((t) => t.itemSeq >= f.itemSeq);
        const paths = [...new Set(later.flatMap((t, n) => ["src/fold.rs", `src/turn_${checkpointTurns(f.agentId).length - later.length + n + 1}.rs`]))].sort();
        ws.send(JSON.stringify({ type: "checkpoint.preview", id: f.id, agentId: f.agentId, itemSeq: f.itemSeq, paths, edited: ["src/fold.rs"], others: [], skipped: [], commits: 1, files: true }));
      }
      if (f.type === "checkpoint.rewind") {
        const prompt = (held.get(f.agentId) ?? []).find((i: any) => i.seq === f.itemSeq) as { text?: string } | undefined;
        setTimeout(() => {
          cutFrom.set(f.agentId, f.itemSeq);
          const s = summaries.find((s) => s.id === f.agentId);
          if (s) s.resets += 1;
          update(ws, f.agentId, "idle");
          ws.send(JSON.stringify({ type: "checkpoint.rewind", id: f.id, agentId: f.agentId, prompt: prompt?.text ?? "", restored: f.files ? ["src/fold.rs"] : [], removed: [] }));
        }, 1200);
      }
      if (f.type === "agent.prompt" && f.queue && streams.has(f.agentId)) enqueue(ws, f.agentId, f.text);
      else if (f.type === "agent.prompt" && process.env.FIXTURE_DROP_FIRST_PROMPT && !droppedPrompt) {
        droppedPrompt = true;
        downUntil = Date.now() + Number(process.env.FIXTURE_DROP_FIRST_PROMPT);
        ws.close();
      }
      else if (f.type === "agent.prompt" && process.env.FIXTURE_DELIVERY) {
        ws.send(JSON.stringify({ type: "ack", id: f.id }));
        const replay = delivered.has(f.id);
        delivered.add(f.id);
        const failure = process.env.FIXTURE_DELIVERY_FAIL;
        setTimeout(() => {
          ws.send(JSON.stringify({ type: "agent.delivery", id: f.id, agentId: f.agentId, state: failure ? "failed" : "started", ...(failure && { error: failure }) }));
          // A resent id is a receipt pocketd replays: the agent took it once.
          if (!failure && !replay) prompted(ws, f);
        }, Number(process.env.FIXTURE_DELIVERED_MS) || 0);
      }
      else if (f.type === "agent.prompt" && p5Prompt(ws, f)) {}
      else if (f.type === "agent.prompt") prompted(ws, f);
      if (f.type === "queue.list") publish(ws, f.agentId, { type: "queue.list", id: f.id });
      if (process.env.FIXTURE_REFUSE_QUEUE && /^queue\.(edit|cancel|reorder|send_now)$/.test(f.type)) return ws.send(JSON.stringify({ type: "error", id: f.id, message: "That queued message was sent or removed" }));
      if (f.type === "queue.edit") {
        const e = queues.get(f.agentId)?.find((e) => e.id === f.entryId);
        if (e) e.text = f.text;
        publish(ws, f.agentId);
      }
      if (f.type === "queue.cancel") {
        queues.set(f.agentId, (queues.get(f.agentId) ?? []).filter((e) => e.id !== f.entryId));
        publish(ws, f.agentId);
      }
      if (f.type === "queue.reorder") {
        const list = queues.get(f.agentId) ?? [];
        const e = list.find((e) => e.id === f.entryId);
        const rest = list.filter((x) => x !== e).sort((a, b) => a.order - b.order);
        const at = f.before ? rest.findIndex((x) => x.id === f.before) : -1;
        if (e) e.order = at < 0 ? Math.max(0, ...rest.map((x) => x.order)) + 1 : at === 0 ? rest[0].order - 1 : (rest[at - 1].order + rest[at].order) / 2;
        queues.set(f.agentId, list.sort((a, b) => a.order - b.order));
        publish(ws, f.agentId);
      }
      // As pocketd: the entry leaves the list once it goes into the turn, and the agent takes it only as the step underway ends.
      if (f.type === "queue.send_now") {
        const e = take(ws, f.agentId, f.entryId);
        if (e && streams.has(f.agentId)) steerLater(f.agentId, e.text);
        else if (e) takeTurn(ws, f.agentId, e.text);
      }
      if (f.type === "agent.commands") {
        const commands = [
          { name: "review", description: "Review a pull request", argumentHint: "<pr>" },
          { name: "release-notes", description: "Draft release notes from the merged pull requests" },
          { name: "goal", description: "Set a goal — keep working until the condition is met" },
          {
            name: "auto-mode-setup",
            description: "Set up auto mode",
            argumentHint: "[--request-id <uuid>] (--wizard posture=… scope=… depth=… --propose | --expect-sha256 <64-hex> --apply-file <path>)",
          },
        ];
        ws.send(JSON.stringify({ type: "agent.commands", id: f.id, agentId: f.agentId, commands }));
      }
      if (f.type === "skills.list") {
        const commands = [{ name: "ship", description: "Commit the changes and open a PR" }];
        ws.send(JSON.stringify({ type: "skills.list", id: f.id, provider: f.provider, account: f.account, project: f.project, commands }));
      }
      if (f.type === "agent.mcp") {
        let servers = mcpServers.get(f.agentId);
        if (!servers) {
          servers = process.env.FIXTURE_MCP_EMPTY === "1" ? [] : [
            { name: "fff", status: "connected", scope: "user" },
            { name: "github", status: "pending", scope: "project" },
            { name: "linear", status: "needsAuth", scope: "claude.ai" },
            { name: "figma", status: "failed", scope: "user", error: "spawn fixture-mcp ENOENT" },
            { name: "sentry", status: "disabled", scope: "local" },
          ];
          mcpServers.set(f.agentId, servers);
        }
        if (f.action && process.env.FIXTURE_MCP_FAIL === "1") {
          ws.send(JSON.stringify({ type: "error", id: f.id, message: "MCP action failed: spawn fixture-mcp ENOENT" }));
        } else {
          const server = servers.find((s) => s.name === f.server);
          if (f.action && server) {
            server.status = "connected";
            server.error = "";
          }
          ws.send(JSON.stringify({ type: "agent.mcp", id: f.id, agentId: f.agentId, servers }));
        }
      }
      if (f.type === "agent.suggest") {
        const text = process.env.FIXTURE_SUGGEST ?? "Commit it and open a PR.";
        setTimeout(() => ws.send(JSON.stringify({ type: "agent.suggestion", id: f.id, agentId: f.agentId, text })), Number(process.env.FIXTURE_SUGGEST_MS ?? 0));
      }
      if (f.type === "agent.remote_control") {
        const s = summaries.find((s) => s.id === f.agentId);
        if (s) {
          if (f.enabled) remoteURLs.set(s.id, remoteURL);
          else remoteURLs.delete(s.id);
          ws.send(JSON.stringify({ type: "agent.update", agent: withRemote(s) }));
        }
        ws.send(JSON.stringify({ type: "agent.remote_control", id: f.id, agentId: f.agentId, url: f.enabled ? remoteURL : undefined }));
      }
      // A session from the New session page: its terminal and agent appear, then the agent answers the prompt.
      if (f.type === "agent.create") {
        const create = () => {
          const { project, checkout, provider, prompt } = f.spec;
          const id = `new-${f.requestId}`;
          const tree = checkout?.worktree ?? (checkout?.new?.name ? join(`${project}.worktrees`, checkout.new.name) : project);
          mkdirSync(tree, { recursive: true });
          const terminal = { id, cmd: provider, args: [], cwd: tree, local: checkout?.local ?? "" };
          if (process.env.FIXTURE_LIST_MS) setTimeout(() => sessions.push(terminal), Number(process.env.FIXTURE_LIST_MS));
          else sessions.push(terminal);
          summaries.push({ ...summaries[0], id, terminalId: id, title: prompt ?? "New session", cwd: tree, provider, status: prompt ? "working" : "idle", pinned: false, chatOnly: !!f.spec.chat, createdAt: Date.now(), updatedAt: Date.now() });
          ws.send(JSON.stringify({ type: "agent.creating", id: f.id, requestId: f.requestId, terminalId: id, cwd: tree, setup: false }));
          ws.send(JSON.stringify({ type: "agent.list", agents: summaries.map(withRemote) }));
          ws.send(JSON.stringify({ type: "agent.created", id: f.id, requestId: f.requestId, agentId: id }));
          if (prompt) {
            setTimeout(() => {
              if (!process.env.FIXTURE_LOST_ECHO) item(ws, id, { id: `u-${Date.now()}`, kind: "user", text: prompt });
              setTimeout(() => reply(ws, id), Number(process.env.FIXTURE_THINK_MS) || 0);
            }, Number(process.env.FIXTURE_ECHO_MS) || 0);
          }
        };
        const wait = Number(process.env.FIXTURE_CREATE_MS);
        if (wait) setTimeout(create, wait);
        else create();
      }
      if (f.type === "agent.retitle" && process.env.FIXTURE_RETITLE_ERROR) ws.send(JSON.stringify({ type: "error", id: f.id, message: process.env.FIXTURE_RETITLE_ERROR }));
      else if (f.type === "agent.retitle") {
        const a = summaries.find((s) => s.id === f.agentId);
        if (a) ws.send(JSON.stringify({ type: "worktree.names", names: { [a.cwd]: "Regenerated title" } }));
        ws.send(JSON.stringify({ type: "ack", id: f.id }));
      }
      // What pocketd sends when the agent is still resuming and can't take Esc yet.
      if (f.type === "agent.interrupt" && process.env.FIXTURE_REFUSE_STOP) ws.send(JSON.stringify({ type: "error", id: f.id, code: "agent_resuming", message: "This session is still resuming" }));
      else if (f.type === "agent.interrupt") {
        setTimeout(() => {
          clearInterval(streams.get(f.agentId));
          streams.delete(f.agentId);
          // As pocketd's Stop: Claude drops the prompts sent mid-turn it hadn't taken.
          steers.delete(f.agentId);
          commands.delete(f.agentId);
          item(ws, f.agentId, { id: `r-${Date.now()}`, kind: "result", ok: false, durationMs: 0, error: "Interrupted" });
          update(ws, f.agentId, "idle");
          hold(ws, f.agentId);
        }, Number(process.env.FIXTURE_STOP_MS) || 0);
      }
      if (f.type === "agent.providers" && BOTS_V2) {
        const guard: Record<string, string> = { claude: "hook", codex: "ask" };
        const providers = PROVIDER_IDS.map((id) => ({ ...provider(id), efforts: id === "claude" ? ["low", "medium", "high", "xhigh", "max"] : EFFORTS[id] ?? [], bots: guard[id] }));
        ws.send(JSON.stringify({ type: "agent.providers", id: f.id, providers, maxAccess: "full", phoneMaxAccess: "ask" }));
      } else if (f.type === "agent.providers" && (process.env.FIXTURE_SEND_NOW || name.startsWith("agents"))) {
        const chat = { interrupt: true, compact: true, sendWhileWorking: true, subAgents: true, sendNow: !!process.env.FIXTURE_SEND_NOW };
        const claude = { id: "claude", available: true, efforts: ["low", "medium", "high", "xhigh", "max"], plan: true, chat };
        const providers = name.startsWith("agents") ? [claude, ...PROVIDER_IDS.slice(1).map(provider)] : [claude];
        ws.send(JSON.stringify({ type: "agent.providers", id: f.id, providers, maxAccess: "full", phoneMaxAccess: "ask" }));
      }
      if (f.type === "agent.send_now") {
        if (commands.has(f.agentId)) {
          clearInterval(streams.get(f.agentId));
          streams.delete(f.agentId);
          item(ws, f.agentId, { id: `r-${Date.now()}`, kind: "result", ok: false, durationMs: 0, error: "Interrupted" });
          update(ws, f.agentId, "idle");
          runCommands(ws, f.agentId);
          takeSteers(ws, f.agentId);
        } else if (steers.has(f.agentId)) {
          clearInterval(streams.get(f.agentId));
          streams.delete(f.agentId);
          takeSteers(ws, f.agentId);
        }
      }
      if (f.type.startsWith("host.links.")) {
        if (!hostLinkClients.has(ws) || !["host.links.list","host.links.set"].includes(f.type) || f.type === "host.links.set" &&
            (typeof f.enabled !== "boolean" || f.sourceId === f.targetId || !hosts.some(h => h.id === f.sourceId) || !hosts.some(h => h.id === f.targetId))) {
          ws.send(JSON.stringify({type:"error",id:f.id,message:"Invalid host link or missing owner capability"}));
        } else {
          if (f.type === "host.links.set") {
            const pair = `${f.sourceId}/${f.targetId}`;
            hostLinks.set(pair,{id:`link-${f.sourceId}-${f.targetId}`,sourceId:f.sourceId,targetId:f.targetId,enabled:f.enabled,lastUsed:Date.now()});
            ws.send(JSON.stringify({type:"ack",id:f.id}));
          }
          ws.send(hostLinksList());
        }
        return;
      }
      if(f.type.startsWith("machine.tasks.")) {
        const p=f.settings;
        if(!taskClients.has(ws) || f.type==="machine.tasks.set" && (!p || !taskSettings.has(p.machineId) || !Number.isInteger(p.limit) || p.limit<1 || p.limit>32 || typeof p.throughMac!=="boolean" || !p.machineId && p.throughMac)) {
          ws.send(JSON.stringify({type:"error",id:f.id,message:"Invalid task settings or missing owner capability"}));
        } else {
          if(f.type==="machine.tasks.set") {taskSettings.set(p.machineId,p);ws.send(JSON.stringify({type:"ack",id:f.id}));}
          ws.send(taskSettingsList());
        }
      }
      if (f.type.startsWith("machine.policy.") && !machineClients.has(ws)) {
        ws.send(JSON.stringify({type:"error",id:f.id,message:"Machine policies need a capable owner client"}));
        return;
      }
      if (f.type === "machine.policy.list") ws.send(machinePolicyList());
      if (f.type === "machine.policy.set") {
        const p = f.policy;
        if (!p || !machinePolicies.has(p.machineId) || !["ask","run","nothing"].includes(p.agentsFromOthers) || !["ask","edits","auto","full"].includes(p.highestAccess)) {
          ws.send(JSON.stringify({type:"error",id:f.id,message:"Invalid machine policy"}));
        } else {
          machinePolicies.set(p.machineId,p);
          ws.send(JSON.stringify({type:"ack",id:f.id}));
        }
        ws.send(machinePolicyList());
      }
      if (f.type === "permission.resolve") {
        const request = machineAsks.get(f.requestId);
        if (request && (!machineClients.has(ws) || !["allow","deny"].includes(f.decision) || (f.option && f.option !== "always"))) {
          ws.send(JSON.stringify({type:"error",id:f.id,message:"Invalid machine approval"}));
          return;
        }
        ws.send(JSON.stringify({ type: "permission.resolved", requestId: f.requestId, decision: f.decision }));
        if (request && f.decision === "allow" && f.option === "always") {
          item(ws,request.agentId,{id:`grant-${Date.now()}`,kind:"notice",origin:`machine-grant:${request.machine.machineId}`,text:`Claude can use ${request.machine.machineName} for zoes`});
        }
        machineAsks.delete(f.requestId);
      }
    },
  },
});
console.log(`ready ${name}`);
