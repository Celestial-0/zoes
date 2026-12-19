// The daemon side of the Zoes Design walkthrough (plan §3, §12), over a real pocketd's websocket.
// Usage: bun walk.ts a|b <base-dir> <out-dir>. `a` writes and checks; restart the daemon; `b` reads what survived.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { Owner, check, results, save, type Frame } from "./lib.ts";

const [phase, base, out] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const sock = `${base}/home/pocketd.sock`;
const repo = readFileSync(`${base}/repo.path`, "utf8");
const stateFile = `${base}/walk-state.json`;
const CAPS = ["registry.v2", "summary.v2", "launch.v1", "worktrees.v1", "orchestrator.v1", "design.v1", "design-agent.v1"];
const b64 = (s: string) => Buffer.from(s).toString("base64");
const html = (title: string) => `<!doctype html><meta charset="utf-8"><h1 id="headline">${title}</h1><p>${title} page</p>`;
const code = (f: Frame) => (f.type === "error" ? f.code ?? f.message : f.type);
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const open = async (name: string, caps = CAPS) => {
  const o = new Owner(sock, `${out}/${name}-frames.jsonl`, caps);
  const hello = await o.open();
  return { o, hello };
};

if (phase === "a") {
  const { o, hello } = await open("walk-a");
  const watcher = (await open("watcher")).o;
  check("hello grants design.v1 and design-agent.v1 to the desktop", hello.caps.includes("design.v1") && hello.caps.includes("design-agent.v1"), hello.caps);

  const empty = await o.call({ type: "design.list" });
  check("list on an empty store", empty.type === "design.list" && empty.folders.length === 0 && empty.designs.length === 0 && empty.catalogVersion === 1, empty);

  const nocall = await o.call({ type: "design.import", agentId: "a1" });
  check("import with no callId is refused as a malformed message (decoded before any store work)", nocall.type === "error" && nocall.message === "Malformed message", nocall);
  check("import of an unknown chat is design_no_page", code(await o.call({ type: "design.import", agentId: "nope", callId: "c1" })) === "design_no_page", "");

  const chat = async () => {
    o.send({ type: "agent.create", id: `c-${++o.n}`, requestId: `q${o.n}`, spec: { project: repo, checkout: { worktree: repo }, provider: "claude", access: "ask", plan: false, chat: true } });
    const made = await o.waitFor((f) => f.type === "agent.created" && f.id === `c-${o.n}`);
    await sleep(2500);
    return made.agentId as string;
  };
  const toolOut = (agent: string, callId: string) => o.waitFor((f) => f.type === "agent.stream" && f.agentId === agent && f.item?.kind === "tool" && f.item?.call?.toolUseId === callId && f.item.call.status !== "running", 20000).catch(() => undefined);
  const call = async (agent: string, callId: string, tool: string, args: object) => {
    o.send({ type: "agent.prompt", id: `p-${callId}`, agentId: agent, text: `mcp-call ${callId} ${tool} ${JSON.stringify(args)}` });
    return toolOut(agent, callId);
  };
  const a1 = await chat();
  const a2 = await chat();
  writeFileSync(`${base}/big.html`, "<!doctype html><p>" + "x".repeat(600 * 1024) + "</p>");

  await call(a1, "html1", "html_render", { title: "Kyoto travel guide", html: html("Kyoto travel guide") });
  await call(a2, "html2", "html_render", { title: "Wave", html: html("Wave") });
  await call(a1, "htmlbig", "html_render", { title: "Too big", path: `${base}/big.html` });
  const big = await o.call({ type: "design.import", agentId: a1, callId: "htmlbig" });
  check("import of a page over 512 KiB is design_too_large", code(big) === "design_too_large", big);
  check("import of a call that rendered nothing is design_no_page", code(await o.call({ type: "design.import", agentId: a1, callId: "never" })) === "design_no_page", "");

  const i1 = await o.call({ type: "design.import", agentId: a1, callId: "html1" });
  check("import saves the page (ack with designId, contentRev 1, catalogVersion)", i1.type === "ack" && i1.designId && i1.contentRev === 1 && i1.catalogVersion > 1, i1);
  const again = await o.call({ type: "design.import", agentId: a1, callId: "html1" });
  check("the same origin twice is the same design", again.designId === i1.designId, again);
  const i2 = await o.call({ type: "design.import", agentId: a2, callId: "html2" });
  const d1 = i1.designId as string, d2 = i2.designId as string;

  let list = await o.call({ type: "design.list" });
  const project = list.designs[0]?.projectId;
  check("list: two designs in the registered project, none in a folder", list.designs.length === 2 && !!project && list.designs.every((d: Frame) => d.projectId === project && d.folderId === null), list);
  let v = list.catalogVersion as number;

  check("the second owner connection was told (design.changed)", !!(await watcher.waitFor((f) => f.type === "design.changed" && f.designId === d2).catch(() => undefined)), "watcher");

  check("folder create with a stale catalogVersion is design_conflict", code(await o.call({ type: "design.folder.create", createId: "0194b3a0-0000-7000-8000-0000000000e1", name: "Summer", expectedCatalogVersion: v - 1 })) === "design_conflict", `expected ${v - 1}, have ${v}`);
  for (const [why, name] of [["Unfiled (reserved)", "Unfiled"], ["empty", ""], ["blank", "   "]] as const)
    check(`folder name ${why} is design_invalid`, code(await o.call({ type: "design.folder.create", createId: "0194b3a0-0000-7000-8000-0000000000e2", name, expectedCatalogVersion: v })) === "design_invalid", "");
  const FOLDER = "0194b3a0-0000-7000-8000-0000000000f1";
  const made = await o.call({ type: "design.folder.create", createId: FOLDER, name: "Summer", expectedCatalogVersion: v, designIds: [d1] });
  check("folder create with a member: ack folderId and catalogVersion+1", made.type === "ack" && made.folderId === FOLDER && made.catalogVersion === v + 1, made);
  v = made.catalogVersion;
  const retry = await o.call({ type: "design.folder.create", createId: FOLDER, name: "Summer", expectedCatalogVersion: v - 1 });
  check("a lost-ack retry of the same createId is one folder", retry.type === "ack" ? true : code(retry) === "design_conflict", retry);
  check("a duplicate name (case) is design_invalid", code(await o.call({ type: "design.folder.create", createId: "0194b3a0-0000-7000-8000-0000000000e3", name: "summer", expectedCatalogVersion: v })) === "design_invalid", "");

  const bad = await o.call({ type: "design.move", designIds: [d2, "0194b3a0-0000-7000-8000-00000000dead"], folderId: FOLDER, expectedCatalogVersion: v });
  list = await o.call({ type: "design.list" });
  check("a batch with a missing id is refused and moves nothing", code(bad) === "design_not_found" && list.designs.find((d: Frame) => d.id === d2).folderId === null && list.catalogVersion === v, bad);
  check("move to a missing folder is refused", ["design_not_found", "design_invalid"].includes(code(await o.call({ type: "design.move", designIds: [d2], folderId: "0194b3a0-0000-7000-8000-00000000f0f0", expectedCatalogVersion: v }))), "");
  const mv = await o.call({ type: "design.move", designIds: [d2], folderId: FOLDER, expectedCatalogVersion: v });
  check("move d2 into Summer: ack catalogVersion+1", mv.type === "ack" && mv.catalogVersion === v + 1, mv);
  v = mv.catalogVersion;
  check("move with a stale catalogVersion is design_conflict", code(await o.call({ type: "design.move", designIds: [d2], folderId: null, expectedCatalogVersion: v - 1 })) === "design_conflict", "");

  const rn = await o.call({ type: "design.folder.rename", folderId: FOLDER, name: "Summer 2027", expectedCatalogVersion: v });
  check("rename keeps identity: ack catalogVersion+1", rn.type === "ack" && rn.catalogVersion === v + 1, rn);
  v = rn.catalogVersion;
  check("rename with a stale catalogVersion is design_conflict", code(await o.call({ type: "design.folder.rename", folderId: FOLDER, name: "X", expectedCatalogVersion: v - 1 })) === "design_conflict", "");

  const got = await o.call({ type: "design.get", designId: d1 });
  const doc = Buffer.from(got.document, "base64").toString();
  check("get returns the saved page", got.design.contentRev === 1 && doc.includes("Kyoto travel guide"), doc.slice(0, 80));
  const s2 = await o.call({ type: "design.save", designId: d1, expectedContentRev: 1, document: b64(html("Kyoto travel guide, edited")) });
  check("save on contentRev 1 appends rev 2", s2.type === "ack" && s2.contentRev === 2, s2);
  const sc = await o.call({ type: "design.save", designId: d1, expectedContentRev: 1, document: b64(html("lost edit")) });
  const after = await o.call({ type: "design.get", designId: d1 });
  check("a second save on the same base rev is design_conflict, rev 2 intact", code(sc) === "design_conflict" && after.design.contentRev === 2 && Buffer.from(after.document, "base64").toString().includes("edited"), sc);
  const huge = await o.call({ type: "design.save", designId: d1, expectedContentRev: 2, document: b64("x".repeat(512 * 1024 + 1)) });
  check("a save over 512 KiB is design_too_large", code(huge) === "design_too_large", huge);

  const del = await o.call({ type: "design.folder.delete", folderId: FOLDER, expectedCatalogVersion: v - 1 });
  check("delete with a stale catalogVersion is design_conflict", code(del) === "design_conflict", del);
  const dl = await o.call({ type: "design.folder.delete", folderId: FOLDER, expectedCatalogVersion: (await o.call({ type: "design.list" })).catalogVersion });
  list = await o.call({ type: "design.list" });
  check("delete Summer: both designs back in Unfiled, rev kept, no extra revision", dl.type === "ack" && list.folders.length === 0 && list.designs.length === 2 && list.designs.every((d: Frame) => d.folderId === null) && list.designs.find((d: Frame) => d.id === d1).contentRev === 2, dl);
  v = list.catalogVersion;

  const KEEP = "0194b3a0-0000-7000-8000-0000000000f2";
  const keep = await o.call({ type: "design.folder.create", createId: KEEP, name: "Keep", expectedCatalogVersion: v, designIds: [d1] });
  v = keep.catalogVersion;

  // design-agent.v1
  const readOut = async (agent: string, callId: string) => {
    const f = await toolOut(agent, callId);
    return JSON.stringify(f?.item?.call ?? "");
  };
  await call(a1, "rev0", "design_review", {});
  const r0 = await readOut(a1, "rev0");
  check("design_review with no desktop presenting is unavailable", /unavailable/.test(r0) && /no_desktop|not_presenting/.test(r0), r0.slice(0, 300));
  check("design.bind of an unknown design is design_not_found", code(await o.call({ type: "design.bind", designId: "0194b3a0-0000-7000-8000-00000000dead", agentId: a1 })) === "design_not_found", "");
  check("design.bind of a malformed id is design_invalid", code(await o.call({ type: "design.bind", designId: "x", agentId: a1 })) === "design_invalid", "");
  check("design.bind of an unknown chat is design_no_project", code(await o.call({ type: "design.bind", designId: d1, agentId: "nope" })) === "design_no_project", "");
  const bound = await o.call({ type: "design.bind", designId: d1, agentId: a1 });
  check("design.bind: ack designId and contentRev, no catalog change", bound.type === "ack" && bound.designId === d1 && bound.contentRev === 2 && bound.catalogVersion === undefined, bound);

  o.send({ type: "agent.prompt", id: "p-rev1", agentId: a1, text: `mcp-call rev1 design_review ${JSON.stringify({ viewports: ["desktop"], targets: ["#headline"] })}` });
  const ask = await o.waitFor((f) => f.type === "design.review" && f.agentId === a1, 20000);
  check("a review request reaches the presenting desktop with the exact rev", ask.designId === d1 && ask.contentRev === 2 && ask.targets?.[0] === "#headline" && ask.viewports?.[0]?.name === "desktop" && ask.viewports[0].width === 1280, ask);
  o.send({ type: "design.reviewResult", id: ask.id, status: "unavailable", designId: d1, contentRev: 2, reason: "This design isn't open in a Design pane" });
  check("design.reviewResult is acked", !!(await o.waitFor((f) => f.type === "ack" && f.id === ask.id).catch(() => undefined)), ask.id);
  const r1 = await readOut(a1, "rev1");
  check("the agent hears unavailable (declined) from that answer", /unavailable/.test(r1) && /declined/.test(r1), r1.slice(0, 300));

  await call(a1, "read1", "design_read", { target: "#headline" });
  const act = await o.waitFor((f) => f.type === "design.activity" && f.agentId === a1 && f.phase === "inspect", 15000).catch(() => undefined);
  check("design_read with a target sends design.activity (inspect) with the selector, no HTML", !!act && act.target?.selector === "#headline" && !JSON.stringify(act).includes("<h1"), act ?? "none");
  const done = await o.waitFor((f) => f.type === "design.activity" && f.agentId === a1 && f.phase === "done", 15000).catch(() => undefined);
  check("then done, once", !!done, done ?? "none");

  writeFileSync(stateFile, JSON.stringify({ d1, d2, KEEP, v: (await o.call({ type: "design.list" })).catalogVersion }));
  o.close(); watcher.close();
} else {
  const st = JSON.parse(readFileSync(stateFile, "utf8"));
  const { o } = await open("walk-b");
  const list = await o.call({ type: "design.list" });
  check("after a restart: same two designs, same ids", list.designs.length === 2 && list.designs.some((d: Frame) => d.id === st.d1) && list.designs.some((d: Frame) => d.id === st.d2), list);
  check("after a restart: folder Keep holds d1, catalogVersion unchanged", list.folders.length === 1 && list.folders[0].id === st.KEEP && list.designs.find((d: Frame) => d.id === st.d1).folderId === st.KEEP && list.catalogVersion === st.v, { v: list.catalogVersion, was: st.v });
  const got = await o.call({ type: "design.get", designId: st.d1 });
  check("after a restart: d1 is at rev 2 with the edited page", got.design.contentRev === 2 && Buffer.from(got.document, "base64").toString().includes("edited"), got.design);
  check("export bytes: get returns the exact saved revision", Buffer.from(got.document, "base64").toString() === html("Kyoto travel guide, edited"), "bytes equal");
  o.close();
}
save(`${out}/walk-${phase}-results.jsonl`);
const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
