import assert from "node:assert/strict";
import { test } from "node:test";
import { Either, Schema } from "effect";
import * as protocol from "../dist/index.js";

const decode = (raw) => Schema.decodeUnknownEither(protocol.ServerMessage)(raw, { onExcessProperty: "error" });
const ok = (raw) => {
  const decoded = decode(raw);
  assert.ok(Either.isRight(decoded), Either.isLeft(decoded) ? String(decoded.left) : "");
  return decoded.right;
};

// The cap and the hand-off error codes are the strings pocketd sends.
test("the bots.v2 cap and the hand-off error codes are pocketd's strings", () => {
  assert.equal(protocol.CAP_BOTS_V2, "bots.v2");
  assert.equal(protocol.CODE_NOT_A_MEMBER, "not_a_member");
  assert.equal(protocol.CODE_CHAIN_TOO_DEEP, "chain_too_deep");
  assert.equal(protocol.CODE_CHAIN_LOOP, "chain_loop");
});

// A bot with every field set decodes, and one with only the required fields does too.
test("a bot list decodes a full bot and a bare one", () => {
  const msg = ok({
    type: "bot.list",
    bots: [
      {
        id: "bot-1",
        name: "Tech Lead",
        project: "/Users/me/dev/pocket",
        template: "tpl_abcdefghijklmnop",
        model: "opus",
        effort: "high",
        access: "full",
        githubIdentity: "app",
        paused: true,
        terminalId: "t1",
        createdAt: 1,
      },
      { id: "bot-2", name: "Scout", access: "ask", createdAt: 2 },
    ],
  });
  assert.equal(msg.type, "bot.list");
  assert.deepEqual(
    msg.bots.map((b) => b.name),
    ["Tech Lead", "Scout"],
  );
});

// A group lists its members in order; a group without githubIdentity or members is refused.
test("a group list decodes its members, and a group missing its required fields is refused", () => {
  const msg = ok({
    type: "group.list",
    groups: [
      {
        id: "team-a1b2c3",
        name: "Crew",
        project: "/Users/me/dev/pocket",
        template: "tpl_abcdefghijklmnop",
        githubIdentity: "",
        members: ["bot-1", "bot-2"],
        createdAt: 1,
      },
    ],
  });
  assert.deepEqual(msg.groups[0].members, ["bot-1", "bot-2"]);
  assert.ok(Either.isLeft(decode({ type: "group.list", groups: [{ id: "g", name: "G", createdAt: 1 }] })));
});

// A request a member asked, shown on its chain root, says which session and bot asked.
test("a permission request shown on the chain root carries the member that asked", () => {
  const msg = ok({
    type: "permission.request",
    request: {
      requestId: "r1",
      agentId: "a1",
      toolName: "Bash",
      detail: { kind: "shell", command: "rm x", description: "remove" },
      feedback: true,
      fromAgentId: "a2",
      fromBot: "Tech Lead",
    },
  });
  assert.equal(msg.request.fromAgentId, "a2");
  assert.equal(msg.request.fromBot, "Tech Lead");
});

const decodeClient = (raw) => Schema.decodeUnknownEither(protocol.ClientMessage)(raw, { onExcessProperty: "error" });
const clientOk = (raw) => {
  const decoded = decodeClient(raw);
  assert.ok(Either.isRight(decoded), Either.isLeft(decoded) ? `${raw.type}: ${String(decoded.left)}` : "");
  return decoded.right;
};

// The Phase 1 codes are the strings pocketd sends.
test("the bots.v2 Phase 1 error codes are pocketd's strings", () => {
  assert.equal(protocol.CODE_BOT_EXISTS, "bot_exists");
  assert.equal(protocol.CODE_UNKNOWN_BOT, "unknown_bot");
  assert.equal(protocol.CODE_UNKNOWN_GROUP, "unknown_group");
  assert.equal(protocol.CODE_STALE_FILE, "stale_file");
  assert.equal(protocol.CODE_DRAFT_GONE, "draft_gone");
  assert.equal(protocol.CODE_OWN_LOGIN_NOT_ACKNOWLEDGED, "own_login_not_acknowledged");
});

// Every Phase 1 client verb decodes with all its fields, and with only the ones it needs.
test("every bots.v2 Phase 1 client verb decodes", () => {
  const scout = { name: "Scout", soul: "Finds pages.", skills: [{ name: "crawl", body: "Crawl the sitemap." }], connectors: ["linear"] };
  for (const raw of [
    { type: "bot.create", id: "r1", name: "SEO watcher", hostId: "h1", project: "/Users/me/site", template: "seo", job: "Watch rankings weekly", avatar: "sparkles", githubIdentity: "owner", ackOwnLogin: true },
    { type: "bot.create", id: "r2", name: "Scout" },
    { type: "bot.update", id: "r1", botId: "bot_a", patch: { name: "Ranker", model: "", access: "edits", paused: true, tools: ["Read"], disallowedTools: ["Bash(git push *)"], askers: ["owner"], githubIdentity: "" } },
    { type: "bot.update", id: "r2", botId: "bot_a", patch: { allTools: true }, ackOwnLogin: true },
    { type: "bot.delete", id: "r1", botId: "bot_a" },
    { type: "bot.open", id: "r1", botId: "bot_a" },
    { type: "bot.file.read", id: "r1", botId: "bot_a", path: "SOUL.md" },
    { type: "bot.file.write", id: "r1", botId: "bot_a", path: "SOUL.md", content: "I watch rankings.", baseRevision: "" },
    { type: "bot.skill.approve", id: "r1", botId: "bot_a", name: "weekly-report", sha: "abc" },
    { type: "bot.skill.reject", id: "r1", botId: "bot_a", name: "weekly-report" },
    { type: "group.create", id: "r1", name: "SEO desk", project: "/Users/me/site", members: ["bot_a", "bot_b"], githubIdentity: "owner", ackOwnLogin: true },
    { type: "group.create", id: "r2", name: "Crew", template: "tpl_abcdefghijklmnop", omit: ["designer"], githubIdentity: "app" },
    { type: "group.update", id: "r1", groupId: "grp_a", patch: { name: "Desk", members: ["bot_a"], githubIdentity: "app" } },
    { type: "group.delete", id: "r1", groupId: "grp_a" },
    { type: "group.move", id: "r1", botId: "bot_a", groupId: "grp_a" },
    { type: "group.move", id: "r2", botId: "bot_a" },
    { type: "bot.update", id: "r3", botId: "bot_a", patch: { tickets: true } },
    { type: "draft.accept", id: "r1", draftId: "drf_a", edits: { bot: scout } },
    { type: "draft.accept", id: "r2", draftId: "drf_b" },
    { type: "draft.dismiss", id: "r1", draftId: "drf_a" },
    { type: "template.list", id: "r1" },
    { type: "template.save", id: "r1", groupId: "grp_a", name: "SEO desk" },
    { type: "template.delete", id: "r1", templateId: "tpl_a" },
  ]) {
    assert.equal(clientOk(raw).type, raw.type);
  }
});

// What pocketd refuses, the schema refuses too: a patch field it does not know, an identity it does not know, a
// group with no identity, a write with no base revision, and the group lead and group drafts that are gone.
test("a bots.v2 client message pocketd would refuse does not decode", () => {
  for (const raw of [
    { type: "bot.update", id: "r1", botId: "bot_a", patch: { colour: "red" } },
    { type: "bot.update", id: "r1", botId: "bot_a", patch: { access: "settings" } },
    { type: "bot.create", id: "r1", name: "A", githubIdentity: "me" },
    { type: "group.create", id: "r1", name: "Desk", members: ["bot_a"] },
    { type: "group.update", id: "r1", groupId: "grp_a", patch: { githubIdentity: "" } },
    { type: "bot.file.write", id: "r1", botId: "bot_a", path: "SOUL.md", content: "x" },
    { type: "group.create", id: "r1", name: "Desk", members: ["bot_a"], leadBotId: "bot_a", githubIdentity: "app" },
    { type: "group.update", id: "r1", groupId: "grp_a", patch: { leadBotId: "" } },
    { type: "group.open", id: "r1", groupId: "grp_a" },
    { type: "draft.accept", id: "r1", draftId: "drf_a", edits: { group: { name: "SEO desk", members: [{ key: "lead", botId: "bot_a" }] } } },
    { type: "bot.file.write", id: "r1", botId: "bot_a", path: "SOUL.md", text: "x", baseRevision: "" },
  ]) {
    assert.ok(Either.isLeft(decodeClient(raw)), JSON.stringify(raw));
  }
});

// The Phase 1 server messages decode: a file with its revision, a bot's skills, drafts of each kind, templates.
test("bot.file, bot.skills, draft.list and template.list decode", () => {
  assert.equal(ok({ type: "bot.file", id: "r1", botId: "bot_a", path: "SOUL.md", content: "", revision: "" }).revision, "");
  assert.ok(Either.isLeft(decode({ type: "bot.file", id: "r1", botId: "bot_a", path: "SOUL.md", text: "", revision: "" })));
  const [bot] = ok({ type: "bot.list", bots: [{ id: "bot_a", name: "SEO watcher", access: "ask", avatar: "🔎", firstRun: true, createdAt: 1 }] }).bots;
  assert.ok(bot.avatar === "🔎" && bot.firstRun === true);
  assert.deepEqual(
    ok({ type: "bot.skills", botId: "bot_a", skills: [{ name: "weekly-report", sha: "abc", approved: false }] }).skills.map((s) => s.approved),
    [false],
  );
  const drafts = ok({
    type: "draft.list",
    drafts: [
      { id: "drf_s", kind: "skill", proposerBotId: "bot_a", status: "open", why: "asked twice", skill: { name: "weekly-report", body: "Every Monday…" }, createdAt: 1, expiresAt: 2 },
      {
        id: "drf_b",
        kind: "bot",
        proposerBotId: "bot_a",
        status: "accepted",
        bot: { name: "Scout", soul: "", skills: [], connectors: [] },
        result: { botIds: ["bot_b"] },
        createdAt: 1,
        expiresAt: 2,
      },
    ],
  });
  assert.deepEqual(drafts.drafts.map((d) => d.kind), ["skill", "bot"]);
  assert.deepEqual(drafts.drafts[1].result?.botIds, ["bot_b"]);
  const groupDraft = { id: "drf_g", kind: "group", proposerBotId: "bot_a", status: "open", group: { name: "SEO desk", members: [] }, createdAt: 1, expiresAt: 2 };
  assert.ok(Either.isLeft(decode({ type: "draft.list", drafts: [groupDraft] })));
  assert.ok(Either.isLeft(decode({ type: "draft.list", drafts: [{ id: "drf_b", kind: "bot", proposerBotId: "bot_a", status: "accepted", result: { botIds: [], groupId: "grp_a" }, createdAt: 1, expiresAt: 2 }] })));
  assert.ok(Either.isLeft(decode({ type: "group.list", groups: [{ id: "g", name: "G", leadBotId: "bot_a", githubIdentity: "", members: [], createdAt: 1 }] })));
  const templates = ok({
    type: "template.list",
    id: "r1",
    templates: [{ id: "tpl_abcdefghijklmnop", name: "Crew", source: "builtin", githubIdentity: "app", members: [{ key: "pm", name: "PM", model: "opus", skills: ["triage"] }], connectors: ["jira"], automations: 1 }],
  });
  assert.equal(templates.templates[0].members[0].key, "pm");
  assert.deepEqual([templates.templates[0].members[0].skills, templates.templates[0].connectors, templates.templates[0].automations], [["triage"], ["jira"], 1]);
  assert.ok(ok({ type: "template.list", templates: [] }));
  assert.ok(Either.isLeft(decode({ type: "template.list", templates: [{ id: "t", name: "T", source: "user", lead: "pm", githubIdentity: "app", members: [], connectors: [], automations: 0 }] })));
});

// summary.bot carries the bot id beside its role and name; a session saved before bots had ids has none.
test("summary.bot carries the bot id", () => {
  const withId = Schema.decodeUnknownEither(protocol.Bot)({ role: "pm", name: "PM", botId: "bot_a" }, { onExcessProperty: "error" });
  assert.ok(Either.isRight(withId) && withId.right.botId === "bot_a");
  assert.ok(Either.isRight(Schema.decodeUnknownEither(protocol.Bot)({ role: "pm", name: "PM" })));
});

test("the connector verbs decode, and a bot lists its connectors by name", () => {
  clientOk({ type: "bot.connector.set", id: "c1", botId: "bot_a", name: "linear", config: { type: "http", url: "https://mcp.linear.app/mcp", headers: { Authorization: "{{secret:TOKEN}}" } }, secrets: { TOKEN: "Bearer lin_123" } });
  clientOk({ type: "bot.connector.set", id: "c2", botId: "bot_a", name: "files", config: { command: "npx", args: ["-y", "files-mcp"] } });
  clientOk({ type: "bot.connector.delete", id: "c3", botId: "bot_a", name: "linear" });
  assert.ok(Either.isLeft(decodeClient({ type: "bot.connector.delete", id: "c4", botId: "bot_a" })));
  const list = Schema.decodeUnknownSync(protocol.ServerMessage)({ type: "bot.list", bots: [{ id: "bot_a", name: "PM", access: "ask", createdAt: 1, connectors: ["linear"] }] }, { onExcessProperty: "error" });
  assert.deepEqual(list.bots[0].connectors, ["linear"]);
});

// New work starts only now or after asking; a reaction mark lists its emoji in order.
test("a bot's new work is now or ask, and bot.marks lists each item's reactions", () => {
  assert.ok(Either.isLeft(decode({ type: "bot.list", bots: [{ id: "b", name: "S", access: "ask", createdAt: 1, newWork: "later" }] })));
  const msg = ok({ type: "bot.marks", botId: "b", marks: [{ agentId: "a1", itemId: "i1", reactions: ["👍", "🎉"], pinned: true }] });
  assert.deepEqual(msg.marks[0].reactions, ["👍", "🎉"]);
});
