// From ZoesKit AppShell/PhoneRoot.swift, FeatureSessions/{HomeView,HomeHeader,ScopeStrip,HomeSample,SessionRow,UpNextSections}.swift, DesignSystem/{ProjectIcon,MetaLine,StatusGlyph,TabBar}.swift and FeatureChat/{ChatScreen,ChatHeader,PermissionCard,PhaseRow,PromptBubble,WalletChat}.swift.
import { BRANDS, cls, dot, esc, icon } from "./base.js";
import { statusGlyph } from "./status.js";

export const HOME_SAMPLE = {
	mac: "MacBook Pro",
	projects: ["Ferry", "Atlas", "Quill", "Lumen", "Harbor", "Orbit"],
	upNext: [
		{ title: "Wallet connect retry loop", provider: "claude", meta: ["Ferry", "fix/wallet-retry"], status: "needs", ask: "pnpm add -D @wallet/mock-provider" },
		{ title: "Migrate settings to SwiftData", provider: "cursor", meta: ["Lumen", "settings-swiftdata"], status: "needs" },
		{ title: "Calendar drag to reschedule", provider: "opencode", meta: ["Quill", "drag-reschedule"], status: "failed" },
		{ title: "Flight map arc rendering", provider: "codex", meta: ["Atlas", "fix/map-arcs"], status: "done" },
	],
	working: [
		{ title: "Compare SQLite and Realm for offline", provider: "claude", thread: true, status: "working" },
		{ title: "Live Activity for build status", provider: "claude", meta: ["Atlas", "live-activity"], pinned: true, status: "working" },
		{ title: "Apple Pay sheet", provider: "cursor", meta: ["Ferry", "feat/apple-pay"], status: "working" },
	],
	recent: [
		{ title: "Golden hour notification", provider: "claude", meta: ["Ferry", "main"], ago: "2m" },
		{ title: "Tests for backoff", provider: "codex", meta: ["Ferry", "fix/wallet-retry"], ago: "4m" },
		{ title: "Why does tailscale serve return 502?", provider: "claude", thread: true, ago: "2h" },
		{ title: "Offline map tiles", provider: "antigravity", meta: ["Atlas", "offline-tiles"], ago: "3h" },
		{ title: "Prototype onboarding flow", provider: "claude", thread: true, ago: "3d" },
		{ title: "zsh", provider: "codex", thread: true, ago: "5d" },
	],
};

const statusBar = `<div class="z-phone-status" aria-hidden="true">
	<b>9:41</b><i class="z-island"></i>
	<svg width="78" height="14" viewBox="0 0 78 14" fill="currentColor">
		<rect y="8" width="3.5" height="5" rx="1"/><rect x="5" y="6" width="3.5" height="7" rx="1"/>
		<rect x="10" y="3.5" width="3.5" height="9.5" rx="1"/><rect x="15" y="1" width="3.5" height="12" rx="1"/>
		<path d="M25 4.7a13 13 0 0 1 18 0l-2 2a10.2 10.2 0 0 0-14 0Zm3.2 3.2a8.3 8.3 0 0 1 11.6 0l-2 2a5.6 5.6 0 0 0-7.6 0Zm3.2 3.2a3.7 3.7 0 0 1 5.2 0L34 13.7Z"/>
		<rect x="50" y="1" width="24" height="12" rx="3.8" fill="none" stroke="currentColor" opacity=".45"/>
		<rect x="51.6" y="2.6" width="20.8" height="8.8" rx="2.3"/><path opacity=".6" d="M76 5q3 2 0 4Z"/>
	</svg>
</div>`;

export const phone = ({ screen = "", interactive = false, label = "Zoes on iPhone" } = {}) =>
	`<div class="z-ui z-phone" role="${interactive ? "group" : "img"}" aria-label="${esc(label)}"><div class="z-phone-screen">${statusBar}${screen}<i class="z-ihome"></i></div></div>`;

const circle = (name) => `<span class="z-iround">${icon(name, 18)}</span>`;
const tile = (label, face) => `<span class="z-iscope"><span>${face}</span><span class="z-truncate">${esc(label)}</span></span>`;

// ProjectFace.sample and the hashed faces of the demo's four projects, in sprite order.
const faces = { Ferry: 0, Atlas: 1, Quill: 2, Lumen: 3, Harbor: 4, "app-android": 5, "app-ios": 2, "app-hook": 5, marketing: 0 };
const initial = (name) => esc(name.slice(0, 1).toUpperCase());
const scopes = (projects) =>
	`<div class="z-iscopes">${tile("All", icon("layers", 24))}${tile("Threads", icon("conversation", 24))}${projects.length ? "<i></i>" : ""}${projects.map((name) =>
		tile(name, Object.hasOwn(faces, name) ? `<i style="background-position-x:-${faces[name] * 32}px"></i>` : initial(name)),
	).join("")}</div>`;

const metaLine = ({ meta: [project, branch] = [], thread, pinned }) => {
	if (!thread && !project) return "";
	const place = thread ? `${icon("conversation", 11, "zi-text-3")}Threads` : `<b>${initial(project)}</b>${esc(project)}`;
	const tree = branch && !branch.startsWith("+") ? `<i>·</i>${icon("branch", 12, "zi-text-3")}<span class="z-truncate">${esc(branch)}</span>` : "";
	return `<span class="z-imeta">${pinned ? icon("pin", 11, "zi-text-3") : ""}${place}${tree}</span>`;
};

const answers = (allow, middle = "") => `<span class="z-ibtn"><span>Deny</span></span>${middle}<span class="z-ibtn z-iprimary"><span>${allow}</span></span>`;

const sessionRow = (row) => {
	const { id, title, provider = "claude", status, ago = "2m", ask } = row;
	const trailing = status === "needs" ? '<span class="z-ineeds">Needs you</span>' : statusGlyph(status, 14) || `<span class="z-iago">${esc(ago)}</span>`;
	const answer = ask ? `<div class="z-iask"${id ? ` data-sid="${esc(id)}"` : ""}><span class="z-truncate" title="${esc(ask)}">${esc(ask)}</span>${answers("Approve")}</div>` : "";
	return `<div class="z-irow"><span class="z-itile" data-agent="${esc(provider)}">${icon(BRANDS[provider]?.glyph ?? "sparkle", 18)}</span>
		<span class="z-irow-text"><b class="${cls("z-truncate", status === "working" && "z-ishimmer")}">${esc(title || "New session")}</b>${metaLine(row)}</span>${trailing}</div>${answer}`;
};

const group = (title, count, rows) =>
	rows.length ? `<div class="z-isection"><span>${title}</span>${count ? `<em>${count}</em>` : ""}</div><div class="z-igroup">${rows.map(sessionRow).join("")}</div>` : "";

const tabBar = (badge) =>
	`<div class="z-itabs"><span class="z-itab z-on">${icon("conversation", 24)}<small>Sessions</small>${badge ? `<em>${badge}</em>` : ""}</span><span class="z-itab">${icon("settings", 24)}<small>Settings</small></span></div>`;

export const phoneSessions = ({ mac = "MacBook Pro", upNext = [], working = [], recent = [], projects } = {}) => {
	const rows = [...upNext, ...working, ...recent];
	const asking = upNext.filter((s) => s.status === "needs").length;
	return `<div class="z-iscreen">
		<div class="z-itop">${circle("more")}${circle("plus")}</div>
		<div class="z-imac">${esc(mac)}${icon("chevron-down", 18, "zi-text-2")}</div>
		<div class="z-ilink">${dot(6, "zi-green-bar")}Connected over Tailscale · ${rows.length} session${rows.length === 1 ? "" : "s"}</div>
		<div class="z-isearch">${icon("search", 16)}Search sessions, branches</div>
		${scopes(projects ?? [...new Set(rows.map((r) => r.meta?.[0]).filter(Boolean))])}
		${group("Up next", asking ? `${asking} need${asking === 1 ? "s" : ""} you` : "", upNext)}
		${group("Working", working.length, working)}${group("Recent", "", recent)}
	</div>${tabBar(upNext.length)}`;
};

export const phoneChat = ({ title, provider, branch, added, removed, prompt, reply, phase, steps, ask, replying }) =>
	`<div class="z-ichat">
		<div class="z-itop">${circle("chevron-right")}<div class="z-grow"><b class="z-truncate">${esc(title)}</b>
			<div class="z-ibranch"><span class="z-truncate">${esc(branch)}</span>${dot(2.5, "zi-text-3")}<span>+${esc(added)}</span><span>-${esc(removed)}</span></div>
		</div>${circle("more")}</div>
		<div class="z-ilog"><div class="z-iprompt">${esc(prompt)}</div><div>${esc(reply)}</div>
			<div class="z-iphase"><b class="z-truncate">${esc(phase)}</b> · ${esc(steps)} steps ${icon("chevron-right", 12)}</div>
		</div>
		<div class="z-ipermission">
			<div class="z-iquestion">${icon("terminal", 18, "zi-amber")}<div><b>Allow Bash?</b>${esc(BRANDS[provider].short)} is paused until you answer</div></div>
			<div class="z-icommand">${esc(ask)}</div>
			${replying ? '<input class="z-ifeedback" aria-label="Reply" placeholder="Tell the agent what to do instead">' : ""}
			<div class="z-iactions">${answers("Allow once", replying ? '<button type="button" class="z-isend" disabled>Send</button>' : '<span class="z-ireply">Reply</span>')}</div>
		</div>
	</div>`;
