import Foundation
import Testing
@testable import Wire

private func frame(_ json: String) throws -> ServerFrame {
    try ServerFrame.decode(Data(json.utf8))
}

@Suite("Bots")
struct BotsTests {
    /// A bot with every field decodes, and encodes back to the same JSON (paused stays a present true, the rest absent when unset).
    @Test("a bot list decodes every field and encodes back to the same JSON")
    func botList() throws {
        let json = #"{"type":"bot.list","bots":[{"id":"bot-1","name":"Tech Lead","project":"/Users/me/dev/pocket","template":"tpl_abcdefghijklmnop","model":"opus","effort":"high","access":"full","githubIdentity":"app","paused":true,"terminalId":"t1","createdAt":1},{"id":"bot-2","name":"Scout","access":"ask","createdAt":2}]}"#
        let decoded = try frame(json)
        guard case .botList(let list) = decoded.message else {
            Issue.record("not a bot list: \(decoded.message)")
            return
        }
        #expect(list.bots.map(\.name) == ["Tech Lead", "Scout"])
        #expect(list.bots[0].paused == true)
        #expect(list.bots[1].project == nil)
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// A bot names the harness it runs on and those its workers may run on.
    @Test("a harness switch notice carries both harnesses beside its words")
    func switchNotice() throws {
        let json = #"{"id":"i9","seq":9,"ts":18,"kind":"notice","text":"Switched from Claude Code to Codex","switch":{"from":"claude","to":"codex"}}"#
        let item = try JSONDecoder().decode(TimelineItem.self, from: Data(json.utf8))
        #expect(item.body == .notice(text: "Switched from Claude Code to Codex", error: nil, switched: HarnessSwitch(from: "claude", to: "codex")))
    }

    @Test("a bot list carries each bot's harness and its workers' harnesses")
    func botHarness() throws {
        let json = #"{"type":"bot.list","bots":[{"id":"bot-4","name":"Reviewer","agent":"codex","workers":["codex","claude"],"access":"ask","createdAt":4}]}"#
        let decoded = try frame(json)
        guard case .botList(let list) = decoded.message else {
            Issue.record("not a bot list: \(decoded.message)")
            return
        }
        #expect(list.bots[0].agent == "codex")
        #expect(list.bots[0].workers == ["codex", "claude"])
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// A bot names the linked host it runs on, its Home chat there, and why that host can't be reached.
    @Test("a bot list carries the host a bot runs on, its Home chat there and the host's failure")
    func botHost() throws {
        let json = #"{"type":"bot.list","bots":[{"id":"bot-5","name":"Builder","access":"auto","createdAt":5,"host":"devbox","homeAgentId":"devbox/a9"},{"id":"bot-6","name":"Nightly","access":"auto","createdAt":6,"host":"devbox","hostError":"Couldn't reach devbox"}]}"#
        let decoded = try frame(json)
        guard case .botList(let list) = decoded.message else {
            Issue.record("not a bot list: \(decoded.message)")
            return
        }
        #expect(list.bots[0].host == "devbox")
        #expect(list.bots[0].homeAgentId == "devbox/a9")
        #expect(list.bots[1].hostError == "Couldn't reach devbox")
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// A bot.update moves a bot to a host, or back here with "".
    @Test("a bot.update moves a bot to a host or back to this computer")
    func botUpdateHost() throws {
        for (json, want) in [
            (#"{"type":"bot.update","id":"bh","botId":"bot-1","patch":{"host":"devbox"}}"#, "devbox"),
            (#"{"type":"bot.update","id":"bh","botId":"bot-1","patch":{"host":""}}"#, ""),
        ] {
            let decoded = try ClientFrame.decode(Data(json.utf8))
            guard case .botUpdate(let m) = decoded.message else {
                Issue.record("not a bot.update: \(decoded.message)")
                return
            }
            #expect(m.patch.host == want)
            #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
        }
    }

    /// A group keeps its members in order and its (possibly empty) GitHub identity.
    @Test("a group list decodes its members in order")
    func groupList() throws {
        let json = #"{"type":"group.list","groups":[{"id":"team-a1b2c3","name":"Crew","project":"/Users/me/dev/pocket","template":"tpl_abcdefghijklmnop","githubIdentity":"","members":["bot-1","bot-2"],"createdAt":1}]}"#
        let decoded = try frame(json)
        guard case .groupList(let list) = decoded.message else {
            Issue.record("not a group list: \(decoded.message)")
            return
        }
        #expect(list.groups[0].members == ["bot-1", "bot-2"])
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// A request a member asked, shown on its chain root, says which session and bot asked.
    @Test("a permission request shown on the chain root carries the member that asked")
    func permissionFrom() throws {
        let json = #"{"type":"permission.request","request":{"requestId":"r1","agentId":"a1","toolName":"Bash","detail":{"kind":"shell","command":"rm x","description":"remove"},"feedback":true,"fromAgentId":"a2","fromBot":"Tech Lead"}}"#
        guard case .permissionRequest(let ask) = try frame(json).message else {
            Issue.record("not a permission request")
            return
        }
        #expect(ask.request.fromAgentId == "a2")
        #expect(ask.request.fromBot == "Tech Lead")
    }

    @Test("the bots.v2 cap is pocketd's string")
    func cap() {
        #expect(Caps.botsV2 == "bots.v2")
    }

    @Test("the phone asks for the bot list and the board, which tells who filed a ticket")
    func phoneCaps() {
        #expect(Caps.board == "board.v1")
        #expect(Caps.phone.contains(Caps.botsV2) && Caps.phone.contains(Caps.board))
    }

    /// A bot.update decodes only the patch fields it was sent, and encodes back to the same JSON.
    @Test("a bot.update keeps only the patch fields it was sent")
    func botUpdate() throws {
        let json = #"{"type":"bot.update","id":"bu","botId":"bot-1","patch":{"model":"","allTools":true}}"#
        let decoded = try ClientFrame.decode(Data(json.utf8))
        guard case .botUpdate(let m) = decoded.message else {
            Issue.record("not a bot.update: \(decoded.message)")
            return
        }
        #expect(m.botId == "bot-1")
        #expect(m.patch.model == "")
        #expect(m.patch.allTools == true)
        #expect(m.patch.name == nil)
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// A draft list holds each kind and the bot accept made.
    @Test("a draft list decodes a skill draft and an accepted bot draft")
    func draftList() throws {
        let json = #"{"type":"draft.list","drafts":[{"id":"drf-1","kind":"skill","proposerBotId":"bot-1","status":"open","why":"asked twice","skill":{"name":"weekly-report","body":"x"},"createdAt":1,"expiresAt":2},{"id":"drf-3","kind":"bot","proposerBotId":"bot-1","status":"accepted","bot":{"name":"Scout","soul":"","skills":[],"connectors":[]},"result":{"botIds":["bot-3"]},"createdAt":1,"expiresAt":2}]}"#
        let decoded = try frame(json)
        guard case .draftList(let list) = decoded.message else {
            Issue.record("not a draft list: \(decoded.message)")
            return
        }
        #expect(list.drafts.map(\.kind) == ["skill", "bot"])
        #expect(list.drafts[1].bot?.name == "Scout")
        #expect(list.drafts[1].result?.botIds == ["bot-3"])
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// group.open is gone: groups no longer open a lead's chat, so the verb is an unknown message type.
    @Test("a group.open frame no longer decodes")
    func groupOpenGone() {
        #expect(throws: (any Error).self) { try ClientFrame.decode(Data(#"{"type":"group.open","id":"go","groupId":"grp-1"}"#.utf8)) }
    }

    /// A file answer keeps its request id on the frame and its revision, "" for a file not made yet.
    @Test("a bot file decodes its content and revision")
    func botFile() throws {
        let json = #"{"type":"bot.file","id":"r2","botId":"bot-1","path":"skills/seo/SKILL.md","content":"","revision":""}"#
        let decoded = try frame(json)
        guard case .botFile(let file) = decoded.message else {
            Issue.record("not a bot file: \(decoded.message)")
            return
        }
        #expect(decoded.id == "r2")
        #expect(file.revision == "")
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    /// A bot in the list carries its avatar and whether its first-run setup is still ahead.
    @Test("a bot decodes its avatar and first run")
    func botAvatarAndFirstRun() throws {
        let bot = try JSONDecoder().decode(BotInfo.self, from: Data(#"{"id":"bot-3","name":"SEO watcher","access":"ask","avatar":"🔎","firstRun":true,"createdAt":3}"#.utf8))
        #expect(bot.avatar == "🔎")
        #expect(bot.firstRun == true)
    }

    /// summary.bot carries the bot id; a session saved before bots had ids has none.
    @Test("summary.bot carries the bot id")
    func summaryBotId() throws {
        let bot = try JSONDecoder().decode(Bot.self, from: Data(#"{"role":"pm","name":"PM","botId":"bot-1"}"#.utf8))
        #expect(bot.botId == "bot-1")
        let old = try JSONDecoder().decode(Bot.self, from: Data(#"{"role":"pm","name":"PM"}"#.utf8))
        #expect(old.botId == nil)
    }

    /// A bot.connector.set keeps its config as JSON and its secrets as text, and encodes back to the same JSON.
    @Test("a bot.connector.set round-trips its config and secrets")
    func connectorSet() throws {
        let json = #"{"type":"bot.connector.set","id":"cs","botId":"bot-1","name":"linear","config":{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"{{secret:TOKEN}}"}},"secrets":{"TOKEN":"Bearer lin_123"}}"#
        let decoded = try ClientFrame.decode(Data(json.utf8))
        guard case .botConnectorSet(let m) = decoded.message else {
            Issue.record("not a bot.connector.set: \(decoded.message)")
            return
        }
        #expect(m.botId == "bot-1")
        #expect(m.name == "linear")
        #expect(m.secrets == ["TOKEN": "Bearer lin_123"])
        #expect(try Golden.json(decoded.encoded()) == Golden.json(Data(json.utf8)))
    }

    @Test("a bot lists its connectors by name")
    func botConnectors() throws {
        let bot = try JSONDecoder().decode(BotInfo.self, from: Data(#"{"id":"b","name":"PM","access":"ask","createdAt":1,"connectors":["linear"]}"#.utf8))
        #expect(bot.connectors == ["linear"])
    }
}
