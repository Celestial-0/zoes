import Foundation
import Testing
@testable import Wire

@Suite("Bot tasks")
struct BotTasksTests {
    @Test("a task list page carries the counts, the rows and the next page's cursor")
    func list() throws {
        let decoded = try ServerFrame.decode(Golden.data("server", "bot_tasks_list.json"))
        guard case .botTasks(let page) = decoded.message else {
            Issue.record("not a task list: \(decoded.message)")
            return
        }
        #expect(decoded.id == "tl")
        #expect(page.counts.needs == 2)
        #expect(page.rows.map(\.taskId) == ["task2", "task1"])
        #expect(page.rows[1].branch == nil)
        #expect(page.cursor == "c2")
    }

    @Test("a task's detail carries every step beside the delegation's last few")
    func detail() throws {
        let decoded = try ServerFrame.decode(Golden.data("server", "bot_task_detail.json"))
        guard case .botTaskDetail(let d) = decoded.message else {
            Issue.record("not a task detail: \(decoded.message)")
            return
        }
        #expect(d.steps.count == 2)
        #expect(d.delegation.steps?.count == 1)
        #expect(d.commentCount == 3)
    }

    @Test("a change to the whole bot names no task and no sections")
    func changed() throws {
        let decoded = try ServerFrame.decode(Golden.data("server", "bot_tasks_changed_all.json"))
        #expect(decoded.message == .botTasksChanged(BotTasksChanged(botId: "bot-1", taskId: "", sections: nil)))
    }

    @Test("a comment sent again carries the id the client made for it")
    func comment() throws {
        let decoded = try ClientFrame.decode(Golden.data("client", "bot_task_comment.json"))
        guard case .botTaskComment(let c) = decoded.message else {
            Issue.record("not a task comment: \(decoded.message)")
            return
        }
        #expect(c.commentId == "cm-1")
    }
}
