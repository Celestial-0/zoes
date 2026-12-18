/// How many of a bot's tasks are in each inbox group.
public struct TaskCounts: Codable, Hashable, Sendable {
    public var needs: Int
    public var working: Int
    public var todo: Int
    public var done: Int
    public var failed: Int
    public var stopped: Int
}

/// A task in a bot's inbox. `group` is needs, working, todo, done, failed or stopped; `updatedAt` is when it settled.
public struct TaskRow: Codable, Hashable, Sendable {
    public var taskId: String
    public var title: String
    public var group: String
    public var createdAt: Int64
    public var preview: String
    public var updatedAt: Int64?
    public var agent: String?
    public var branch: String?
}

/// One thing in a task's activity; `time` is unix ms, `requestId` a question's or permission's.
public struct TaskEvent: Codable, Hashable, Sendable {
    public var id: String
    public var time: Int64
    public var kind: String
    public var title: String
    public var text: String?
    public var file: String?
    public var result: String?
    public var requestId: String?
}

/// A comment on a task; `authorKind` is owner or bot.
public struct TaskComment: Codable, Hashable, Sendable {
    public var id: String
    public var authorKind: String
    public var authorId: String
    public var text: String
    public var createdAt: Int64
}

/// The answer to `bot.tasks.list`: every group's count, a page of rows (none for a count-only read) and the next page's cursor.
public struct BotTasks: Codable, Hashable, Sendable {
    public var botId: String
    public var counts: TaskCounts
    public var rows: [TaskRow]
    public var cursor: String?
}

/// The answer to `bot.task.detail`; `steps` is every step of its worker's task list.
public struct BotTaskDetail: Codable, Hashable, Sendable {
    public var botId: String
    public var taskId: String
    public var delegation: Delegation
    public var brief: String
    public var steps: [WorkStep]
    public var commentCount: Int
}

/// The answer to `bot.task.activity`, newest first.
public struct BotTaskActivity: Codable, Hashable, Sendable {
    public var botId: String
    public var taskId: String
    public var events: [TaskEvent]
    public var cursor: String?
}

/// The answer to `bot.task.comments`, newest first.
public struct BotTaskComments: Codable, Hashable, Sendable {
    public var botId: String
    public var taskId: String
    public var comments: [TaskComment]
    public var cursor: String?
}

/// The answer to `bot.task.comment`: the comment as saved.
public struct BotTaskComment: Codable, Hashable, Sendable {
    public var botId: String
    public var taskId: String
    public var comment: TaskComment
}

/// Read again what is shown of task `taskId`, or of any for ""; `sections` names the parts that changed.
public struct BotTasksChanged: Codable, Hashable, Sendable {
    public var botId: String
    public var taskId: String
    public var sections: [String]?
}

extension ClientMessage {
    /// A page of a bot's tasks, all or one group's; `countOnly` reads just the counts.
    public struct BotTasksList: Codable, Hashable, Sendable {
        public var botId: String
        public var group: String?
        public var cursor: String?
        public var limit: Int?
        public var countOnly: Bool?
        public var unwatch: Bool?
    }

    /// A page of a task's activity or comments.
    public struct TaskPage: Codable, Hashable, Sendable {
        public var botId: String
        public var taskId: String
        public var cursor: String?
        public var limit: Int?
    }

    /// The owner's comment; sent again with the same `commentId` and text, pocketd answers with the one it saved.
    public struct BotTaskComment: Codable, Hashable, Sendable {
        public var botId: String
        public var taskId: String
        public var commentId: String
        public var text: String
    }
}
