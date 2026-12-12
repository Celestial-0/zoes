import Foundation
import Testing
@testable import Wire

@Suite("Automations run as a bot")
struct AutomationBotTests {
    @Test("an automation keeps the bot it runs as, the bot that made it and who turned it on")
    func botFields() throws {
        let json = #"{"id":"a1","name":"Nightly","prompt":"p","provider":"claude","folder":"/r","schedule":{"kind":"interval","everyMin":60},"enabled":true,"botId":"bot_pm","createdByBot":"bot_lead","enabledBy":"owner","enabledAt":1764000000000}"#
        let a = try JSONDecoder().decode(Automation.self, from: Data(json.utf8))
        #expect(a.botId == "bot_pm")
        #expect(a.createdByBot == "bot_lead")
        #expect(a.enabledBy == "owner")
        #expect(a.enabledAt == 1764000000000)
    }

    @Test("an automation from an older pocketd has no bot")
    func noBot() throws {
        let json = #"{"id":"a1","name":"Nightly","prompt":"p","provider":"claude","folder":"/r","schedule":{"kind":"interval","everyMin":60},"enabled":true}"#
        let a = try JSONDecoder().decode(Automation.self, from: Data(json.utf8))
        #expect(a.botId == nil && a.enabledBy == nil && a.enabledAt == nil)
    }
}
