import Foundation
import Testing
@testable import Wire

@Suite("Chat handoff")
struct HandoffTests {
    @Test("clearing the history sends an explicit empty context with the reviewed revision")
    func clearedContext() throws {
        let request = ClientFrame(id: "p", .agentHandoff(.init(
            agentId: "a", provider: "codex", model: "gpt-5", revision: "rev", contextText: "", text: "Continue"
        )))
        let encoded = try request.encoded()
        let json = try Golden.json(encoded)
        #expect(json["contextText"] == .string(""))
        #expect(json["revision"] == .string("rev"))
        #expect(try ClientFrame.decode(encoded) == request)
    }

    @Test("a resumed chat preserves handoff metadata without adding it to ordinary prompts")
    func resumedChat() throws {
        let json = #"""
        {"type":"agent.timeline","agentId":"a","epoch":1,"hasOlder":false,"maxSeq":2,"items":[
          {"kind":"user","id":"i1","seq":1,"ts":1,"text":"Hello"},
          {"kind":"user","id":"i2","seq":2,"ts":2,"text":"Continue","handoff":{
            "fromProvider":"codex","toProvider":"claude","from":"gpt-5","to":"opus","resume":true,"bytes":0}}
        ]}
        """#
        let data = Data(json.utf8)
        let frame = try ServerFrame.decode(data)
        guard case .agentTimeline(let timeline) = frame.message else { Issue.record("not a timeline"); return }
        #expect(timeline.items.first?.handoff == nil)
        #expect(timeline.items.last?.handoff?.resume == true)
        #expect(timeline.items.last?.handoff?.edited == nil)
        #expect(try Golden.json(frame.encoded()) == Golden.json(data))
    }
}
