import ChatModel
import Fixtures
import Foundation
import MarkdownView
import Stores
import Testing
import Wire
@testable import FeatureChat

@MainActor
private func rows(_ s: ChatStore) -> [RowItem] {
    let b = RowBuilder(
        session: s.session, provider: s.provider, model: s.summary?.model, ask: s.ask.map { !$0.questions.isEmpty }, stopping: s.stopping,
        canSendNow: true, now: Sample.now)
    return s.session.rows.indices.map(b.item)
}

private func shown(_ items: [RowItem]) -> [RowContent] {
    items.map(\.content).filter { $0 != .hidden }
}

@Suite("Chat rows")
@MainActor
struct FeatureChatTests {
    @Test("a shut fold hides the work and keeps the answer")
    func shutFold() {
        let all = shown(rows(ChatGallery.store(Sample.chat("every-tool-kind"))))
        #expect(!all.contains { if case .phase = $0 { true } else { false } })
        #expect(!all.contains { if case .tasks = $0 { true } else { false } })
        #expect(all.contains { if case .text(let t) = $0 { t.text.hasPrefix("Tool runs now fold") } else { false } })
        #expect(all.contains { if case .fold(let label, false, _) = $0 { label == "Claude worked for 1m 4s" } else { false } })
    }

    @Test("an open fold shows its phases open on their steps, then the tasks")
    func openFold() {
        let s = ChatGallery.store(Sample.chat("every-tool-kind"))
        let fold = s.session.ids.first { $0.hasSuffix("#fold") }!
        s.toggle(fold, false)
        let phases = shown(rows(s)).compactMap { c -> PhaseContent? in if case .phase(let p) = c { p } else { nil } }
        #expect(!phases.isEmpty)
        #expect(phases.allSatisfy { $0.open })
        #expect(shown(rows(s)).contains { if case .tasks = $0 { true } else { false } })
    }

    @Test("a shut phase stays shut")
    func shutPhase() {
        let s = ChatGallery.store(Sample.chat("every-tool-kind"))
        s.toggle(s.session.ids.first { $0.hasSuffix("#fold") }!, false)
        let id = shown(rows(s)).compactMap { c -> String? in if case .phase(let p) = c { p.id } else { nil } }.first!
        s.toggle(id, true)
        #expect(shown(rows(s)).contains { if case .phase(let p) = $0 { p.id == id && !p.open } else { false } })
    }

    @Test("the live reply's fold gives way to the live line at the bottom")
    func liveTail() {
        let items = rows(ChatGallery.store(Sample.chat("streaming-live")))
        #expect(items.contains { $0.id.hasSuffix("#fold") && $0.content == .hidden })
        guard case .live(let live) = items.last?.content else { return #expect(Bool(false), "the last row is the live line") }
        #expect(live.label(now: (live.start ?? 0) + 7_000).hasSuffix("working for 7s"))
    }

    @Test("the live line gives way to an ask, whose card says the agent waits on it")
    func liveLineGivesWayToAnAsk() {
        let live = { (items: [RowItem]) in items.contains { if case .live = $0.content { true } else { false } } }
        #expect(live(rows(ChatGallery.wallet(WalletChat.solo))))
        #expect(!live(rows(ChatGallery.wallet(WalletChat.solo, requests: [WalletChat.permission(agentId: ChatGallery.agentId)]))))
        #expect(!live(rows(ChatGallery.wallet(WalletChat.solo, requests: [WalletChat.question(agentId: ChatGallery.agentId)]))))
    }

    @Test("a background command reads as what it last printed")
    func backgroundCommandLastLine() {
        #expect(BackgroundTray.lastLine("VITE ready\n  localhost:5173  \n\n") == "localhost:5173")
        #expect(BackgroundTray.lastLine("\n  \n") == nil)
        #expect(BackgroundTray.lastLine(nil) == nil)
    }

    @Test("a steer under the reply says when the agent reads it")
    func steer() {
        let s = ChatGallery.store(Sample.chat("streaming-live"), status: .working)
        s.draft.text = "also the tests"
        s.send()
        s.flush()
        guard case .pending(let p)? = shown(rows(s)).first(where: { if case .pending = $0 { true } else { false } }) else {
            return #expect(Bool(false), "the steer shows as a pending bubble")
        }
        #expect(p.delivery == .steered)
        #expect(p.waiting == "Claude reads this after its current step")
    }

    @Test("a settled reply's footer copies only the answer and retries its prompt")
    func footer() {
        let items = shown(rows(ChatGallery.store(Sample.chat("every-tool-kind"))))
        guard case .end(.done(let footer?))? = items.last else { return #expect(Bool(false), "the reply ends on its footer") }
        #expect(footer.answer.hasPrefix("## Plan") && footer.answer.contains("Tool runs now fold"))
        #expect(!footer.answer.contains("I'll start by reading"), "narration between the work is not the answer")
        #expect(footer.retry == 0)
        #expect(footer.stats.hasPrefix("1m 4s · "))
    }

    @Test("a prompt offers Edit from here only when its turn is kept, and its answer says what the turn changed")
    func checkpoints() {
        var items = Sample.chat("every-tool-kind")
        items[0].id = "i1"
        let s = ChatGallery.store(items)
        func built(_ turns: [CheckpointTurn], rewinds: Bool) -> [RowContent] {
            let b = RowBuilder(
                session: s.session, provider: s.provider, model: s.summary?.model, ask: nil, stopping: false, canSendNow: true, now: Sample.now,
                checkpoints: Checkpoints(turns), rewinds: rewinds)
            return shown(s.session.rows.indices.map(b.item))
        }
        func edit(_ rows: [RowContent]) -> Int? { rows.compactMap { if case .prompt(let p) = $0 { p.edit } else { nil } }.first }
        func changed(_ rows: [RowContent]) -> TurnChange? { rows.compactMap { if case .end(.done(let f?)) = $0 { f.changed } else { nil } }.first }
        let done = CheckpointTurn(itemSeq: 1, top: "/w", start: "s1", end: "e1", files: 7, added: 120, removed: 34)
        #expect(edit(built([done], rewinds: true)) == 1)
        #expect(changed(built([done], rewinds: true)) == TurnChange(files: 7, added: 120, removed: 34, tree: "/w", range: "s1..e1", number: 1))
        #expect(edit(built([done], rewinds: false)) == nil, "a phone that only watches, or a pocketd without checkpoints, offers no rewind")
        #expect(changed(built([done], rewinds: false)) != nil)
        var running = done
        running.end = ""
        #expect(changed(built([running], rewinds: true)) == nil)
        #expect(edit(built([], rewinds: true)) == nil)
    }

    @Test("a failed turn shows its error and a stopped one asks what to do instead")
    func ends() {
        let ends = shown(rows(ChatGallery.store(Sample.chat("repro-ingestion-interrupt-then-done")))).compactMap { c -> EndContent? in
            if case .end(let e) = c { e } else { nil }
        }
        #expect(ends.contains(.interrupted("Interrupted · What should Claude do instead?")))
    }

    @Test("every scenario has a light and a dark scene")
    func scenes() {
        let names = ChatGallery.scenes.map(\.name)
        for scenario in Sample.chatScenarios {
            #expect(names.contains("chat-\(scenario.name)") && names.contains("chat-\(scenario.name)-dark"))
        }
    }
}

@MainActor
private func calls(_ items: [TimelineItem]) -> [Call] {
    func all(_ t: Transcript) -> [Call] {
        t.turns.flatMap(\.blocks).compactMap(\.call).flatMap { c in [c] + (c.agent.map { all($0.transcript) } ?? []) }
    }
    return all(ChatGallery.wallet(items).session.transcript)
}

@Suite("Tool rows")
@MainActor
struct ToolRowTests {
    @Test("a read counts its lines, a search its results, and an edit its diff")
    func outcomes() {
        let tools = calls(WalletChat.running).map(ToolSummary.of)
        #expect(tools.contains { $0.verb == "Read" && $0.arg == "src/wallet/connect.ts" && $0.outcome == .count("84 lines") })
        #expect(tools.contains { $0.verb == "Search" && $0.outcome == .count("6 results") })
        #expect(tools.contains { $0.verb == "Edit" && $0.arg == "src/wallet/session.ts" && $0.outcome == .diff(added: 2, removed: 1) })
        #expect(tools.contains { $0.verb == "Bash" && $0.arg.contains("pnpm test wallet") })
    }

    @Test("edits open while their phase is live, failures always, reads and commands never")
    func opens() {
        let all = calls(WalletChat.running)
        let edit = all.first { $0.name == "Edit" }!
        let read = all.first { $0.name == "Read" }!
        var failed = read
        failed.status = .failed
        #expect(RowBuilder.opens(edit, live: true))
        #expect(!RowBuilder.opens(edit, live: false))
        #expect(!RowBuilder.opens(read, live: true))
        #expect(!RowBuilder.opens(all.first { $0.name == "Bash" }!, live: true))
        #expect(RowBuilder.opens(failed, live: false))
    }

    @Test("a sub-agent's line says how far it got in tool calls, or that it waits")
    func subAgentLine() {
        let agents = calls(WalletChat.team).filter { $0.agent != nil }
        let line = { (name: String) in agents.first { $0.agent.map(Agent.name)?.hasPrefix(name) == true }.map { SubAgentLine.status($0, $0.agent!) } }
        #expect(line("Explore") == "Done · 9 tool calls")
        #expect(line("Test runner") == "Running · 1 tool call")
        #expect(line("Lint") == "Waiting to start")
    }
}

@Test("the agents tree puts each agent under its spawner, its elbow ending at the last sibling")
func agentTree() {
    // 0 and 1 by the main agent, 2 and 3 by 0, 4 by 2.
    let rows = AgentTree.rows([nil, nil, 0, 0, 2])
    #expect(rows.map(\.index) == [0, 2, 4, 3, 1])
    #expect(rows.map(\.depth) == [1, 2, 3, 2, 1])
    #expect(rows.map(\.last) == [false, false, true, true, true])
    #expect(rows.first { $0.index == 4 }?.through == [true, true])
    #expect(rows.first { $0.index == 3 }?.through == [true])
}

@Test("layout scrolls to the end at most 120 times a second, and may again the next second")
func layoutScrollsToTheEndAreCappedPerSecond() {
    var limit = SnapLimit()
    let start = Date(timeIntervalSinceReferenceDate: 0)
    let burst = (0..<121).map { _ in limit.allows(at: start) }
    #expect(burst.filter { $0 }.count == 120)
    #expect(burst.last == false)
    let nextSecond = limit.allows(at: start.addingTimeInterval(1))
    #expect(nextSecond)
}

@Test("the Simulator page's posts read as a shot, a prompt or a close, and anything else is ignored")
func simulatorPosts() {
    let jpeg = Data([0xFF, 0xD8, 0xFF])
    #expect(SimulatorPost(#"{"kind":"sim.shot","path":"/tmp/a.png","thumb":"data:image/jpeg;base64,\#(jpeg.base64EncodedString())"}"#) == .shot(path: "/tmp/a.png", thumbnail: jpeg))
    #expect(SimulatorPost(#"{"kind":"sim.shot","path":"/tmp/a.png","thumb":"data:image/png;base64,AAAA"}"#) == .shot(path: "/tmp/a.png", thumbnail: nil))
    #expect(SimulatorPost(#"{"kind":"sim.ask","text":"Set up serve-sim"}"#) == .ask("Set up serve-sim"))
    #expect(SimulatorPost(#"{"kind":"sim.close"}"#) == .close)
    for junk in [#"{"kind":"sim.shot","path":""}"#, #"{"kind":"sim.ask","text":""}"#, #"{"kind":"sim.appstore"}"#, "not json", "[]"] {
        #expect(SimulatorPost(junk) == nil, "\(junk)")
    }
}

@Test("chat HTML links preview project pages, leaving line references and other files in Files")
func chatPageLinks() throws {
    func page(_ link: String) -> ChatPageLink? {
        guard case .file(let path, let line) = MarkdownLink.target(link) else { return nil }
        return ChatPageLink(path: path, line: line, tree: "/project")
    }
    #expect(page("/project/dashboard.html")?.path == "dashboard.html")
    #expect(page("file:///project/site/Study%20report.HTM")?.path == "site/Study report.HTM")
    #expect(page("./site/index.html")?.path == "site/index.html")
    #expect(page("/tmp/report.html")?.path == "/tmp/report.html")
    for link in ["../outside.html", "notes.md", "folder.html/", "example.html:5:1", "example.html#L42", "https://example.org/index.html"] {
        #expect(page(link) == nil)
    }
}

@Test("a linked dashboard reads the page and its sibling assets and handles an unavailable file")
@MainActor func chatPageLoad() async throws {
    let files = ["report/index.html": #"<script src="chart.js"></script>"#, "report/chart.js": "draw()"]
    let page = try #require(ChatPageLink(path: "/project/report/index.html", line: nil, tree: "/project"))
    let loaded = await PageText.load(page.path) { files[$0] }
    #expect(loaded?.complete == true)
    #expect(loaded?.html.contains("data:text/javascript") == true)
    #expect(await PageText.load("missing.html") { files[$0] } == nil)
}

@Test("a page shared as a file gets a safe .html name")
func aPageSharedAsAFileGetsASafeHtmlName() {
    #expect(PageFile.fileName("build-only-you.html") == "build-only-you.html")
    #expect(PageFile.fileName("Q3 sales by region") == "Q3 sales by region.html")
    #expect(PageFile.fileName("a/b: c?") == "a-b- c-.html")
    #expect(PageFile.fileName("  ") == "page.html")
    #expect(PageFile.fileName("Index.HTM") == "Index.HTM")
}

@Test("a page shared as a file leaves nothing behind once removed")
func aPageSharedAsAFileLeavesNothingBehindOnceRemoved() throws {
    let url = try #require(PageFile.write("<h1>Hi</h1>", named: "a"))
    #expect(try String(contentsOf: url, encoding: .utf8) == "<h1>Hi</h1>")
    PageFile.remove(url)
    #expect(!FileManager.default.fileExists(atPath: url.deletingLastPathComponent().path))
    PageFile.remove(nil)
}

@Test("a page file's own stylesheet and script go into it, and nothing else does")
@MainActor func aPageFilesOwnStylesheetAndScriptGoIntoItAndNothingElseDoes() async {
    let files = ["/r/site/app.js": "go()</script>", "/r/site/css/a.css": "b{}"]
    let html = #"<link rel="stylesheet" href="css/a.css"><script src="./app.js"></script><script src="https://x/y.js"></script><script src="gone.js"></script>"#
    let out = await PageAssets.inlined(html, at: "/r/site/index.html") { files[$0] }
    #expect(out.html == #"<link rel="stylesheet" href="data:text/css;charset=utf-8;base64,Ynt9"><script src="data:text/javascript;charset=utf-8;base64,Z28oKTwvc2NyaXB0Pg=="></script><script src="https://x/y.js"></script><script src="gone.js"></script>"#)
    #expect(!out.complete, "gone.js couldn't be read")
    let kept = #"<script type="module" src="app.js"></script><script defer src="app.js"></script><link rel="stylesheet" media="print" href="css/a.css">"#
    let same = await PageAssets.inlined(kept, at: "/r/site/index.html") { files[$0] }
    #expect(same.html == kept && same.complete, "inline, these would run or apply differently")
    let nested = #"<script src="app.js" data-x="<link rel='stylesheet' href='css/a.css'>"></script>"#
    #expect(await PageAssets.inlined(nested, at: "/r/site/index.html") { files[$0] }.html == nested, "a tag inside another's attribute is left alone")
    let text = #"<!-- <link rel="stylesheet" href="css/a.css"> --><script>const m='<link rel="stylesheet" href="css/a.css">'</script><textarea><script src="app.js"></script></textarea>"#
    #expect(await PageAssets.inlined(text, at: "/r/site/index.html") { files[$0] }.html == text, "text in a comment, a script or a textarea is no element")
    #expect(await PageAssets.inlined(#"<link rel="stylesheet" href="css/a.css"#, at: "/r/site/index.html") { files[$0] }.html == #"<link rel="stylesheet" href="css/a.css"#, "a tag never closed")
    for closed in [#"<!-->"#, #"<!--->"#, #"<!-- x --!>"#] {
        let page = closed + #"<script src="app.js"></script>"#
        #expect(await PageAssets.inlined(page, at: "/r/site/index.html") { files[$0] }.html == closed + #"<script src="data:text/javascript;charset=utf-8;base64,Z28oKTwvc2NyaXB0Pg=="></script>"#, "\(closed) ends its comment")
    }
    let reads = Reads()
    _ = await PageAssets.inlined(#"<script src="gone.js"></script><script src="gone.js"></script>"#, at: "/r/site/index.html") { _ in
        reads.count += 1
        return nil
    }
    #expect(reads.count == 1, "a file that couldn't be read is tried once")
    #expect(PageAssets.reference("a&amp;b%20c&#x2E;js") == "a&b%20c.js")
    let escaped = await PageAssets.inlined(#"<script src="a%23b%20c.js"></script><script src="d.js#x"></script>"#, at: "/r/site/index.html") { ["/r/site/a#b c.js": "x()"][$0] }
    #expect(escaped.html == #"<script src="data:text/javascript;charset=utf-8;base64,eCgp"></script><script src="d.js#x"></script>"#, "an escaped # is part of the name; a real one is a fragment")
    #expect(PageAssets.reference("a&b&unknown;.js") == "a&b&unknown;.js", "an & that starts no reference stays")
    #expect(PageAssets.sibling("../lib/app.js", of: "index.html") == "../lib/app.js", "a .. above the page's folder stays")
    #expect(PageAssets.sibling("../../x.js", of: "/r/a.html") == "/x.js")
    #expect(PageAssets.sibling("../lib/x.js", of: "/r/site/index.html") == "/r/lib/x.js")
    #expect(PageAssets.sibling("app.js", of: "index.html") == "app.js")
}

@MainActor
private final class Reads {
    var count = 0
}
