/// A child session's delegation, on its `AgentSummary`.
public struct DelegationRef: Codable, Hashable, Sendable {
    public var taskId: String
    public var status: Delegation.Status
    public var workState: String?

    public init(taskId: String, status: Delegation.Status, workState: String? = nil) {
        self.taskId = taskId
        self.status = status
        self.workState = workState
    }
}

/// One session a chat delegated to, as its panel shows it.
public struct Delegation: Codable, Hashable, Sendable, Identifiable {
    public struct Status: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let queued: Self = "queued"
        public static let starting: Self = "starting"
        public static let working: Self = "working"
        public static let completed: Self = "completed"
        public static let failed: Self = "failed"
        public static let cancelled: Self = "cancelled"
    }

    public var taskId: String
    public var parentId: String
    public var childId: String?
    public var title: String
    public var agent: String
    public var model: String?
    public var status: Status
    public var summary: String?
    public var error: String?
    public var question: String?
    /// Unix milliseconds.
    public var createdAt: Int
    /// Unix milliseconds.
    public var settledAt: Int?
    /// The host a task runs on; `childId` then carries that host's tag, `<hostId>/<theirId>`.
    public var environmentId: String?
    /// The pull request a worker had opened when its task completed.
    public var pr: PRRef?
    public var machineName: String?
    public var placedAuto: Bool?
    public var resultBranch: String?
    /// The worker's latest steps, at most 5, oldest first. `earlier` came before them; of `total`, those left after them are still to do.
    public var steps: [WorkStep]?
    public var earlier: Int?
    public var total: Int?
    public var branch: String?
    /// What the worker changed on its branch, once its task settled.
    public var diff: WorkDiff?
    /// Why a queued task waits: "slot" for a free one, "start" for the owner to say Start.
    public var queuedFor: String?
    /// The permission the worker waits on, answered with `permission.resolve`.
    public var ask: WorkAsk?
    /// The request the task works toward, shared by every task of it.
    public var goal: BotGoal?

    public var id: String { taskId }

    public init(
        taskId: String, parentId: String, childId: String? = nil, title: String, agent: String, model: String? = nil, status: Status,
        summary: String? = nil, error: String? = nil, question: String? = nil, createdAt: Int, settledAt: Int? = nil, environmentId: String? = nil,
        pr: PRRef? = nil
    ) {
        self.taskId = taskId
        self.parentId = parentId
        self.childId = childId
        self.title = title
        self.agent = agent
        self.model = model
        self.status = status
        self.summary = summary
        self.error = error
        self.question = question
        self.createdAt = createdAt
        self.settledAt = settledAt
        self.environmentId = environmentId
        self.pr = pr
    self.machineName = nil
    self.placedAuto = nil
    self.resultBranch = nil
    }
}

/// One request an owner made of a bot, followed across its workers and hand-offs.
public struct BotGoal: Codable, Hashable, Sendable {
    public var id: String
    public var text: String
    public var owner: String?
    /// "open", "done" or "closed".
    public var state: String
    public var blocker: String?
    public var needsYou: String?
    public var next: String?
    public var retries: Int?
    public var attempts: Int?
    public var criteria: [BotGoalCriterion]?
}

/// A criterion with its latest result: "unchecked", "passed", "failed" or "unverified"; `previous` is the one before it.
public struct BotGoalCriterion: Codable, Hashable, Sendable {
    public var text: String
    public var verify: Bool?
    public var status: String
    public var previous: String?
    public var stale: Bool?
    public var claim: Bool?
    public var how: String?
    public var evidence: String?
    public var revision: String?
    public var reason: String?
    public var next: String?
}

/// An entry of a worker's task list, or a tool it ran when it keeps none.
public struct WorkStep: Codable, Hashable, Sendable {
    public struct State: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let done: Self = "done"
        public static let cur: Self = "cur"
        public static let todo: Self = "todo"
        public static let fail: Self = "fail"
    }

    public var text: String
    public var state: State
    public init(text: String, state: State) {
        self.text = text
        self.state = state
    }
}

public struct WorkDiff: Codable, Hashable, Sendable {
    public var additions: Int
    public var deletions: Int
    public var files: Int
    public init(additions: Int, deletions: Int, files: Int) {
        self.additions = additions
        self.deletions = deletions
        self.files = files
    }
}

public struct WorkAsk: Codable, Hashable, Sendable {
    public var requestId: String
    public var agentId: String
    public var command: String
    public init(requestId: String, agentId: String, command: String) {
        self.requestId = requestId
        self.agentId = agentId
        self.command = command
    }
}

public struct PRRef: Codable, Hashable, Sendable {
    /// owner/name
    public var repo: String
    public var number: Int
    public init(repo: String, number: Int) {
        self.repo = repo
        self.number = number
    }
}

/// `agent.delegations`: every delegation of one chat.
public struct AgentDelegations: Codable, Hashable, Sendable {
    public var agentId: String
    public var items: [Delegation]
    public init(agentId: String, items: [Delegation]) {
        self.agentId = agentId
        self.items = items
    }
}

public struct DelegationUpdate: Codable, Hashable, Sendable {
    public var agentId: String
    public var delegation: Delegation
    public init(agentId: String, delegation: Delegation) {
        self.agentId = agentId
        self.delegation = delegation
    }
}

/// A timeline item: what pocketd told the parent about its children. The arrays run in step.
public struct ChildDelivery: Codable, Hashable, Sendable {
    public struct Outcome: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let done: Self = "done"
        public static let failed: Self = "failed"
        public static let asks: Self = "asks"
    }

    public var taskIds: [String]
    public var childIds: [String]
    public var titles: [String]
    public var agents: [String]
    public var outcome: Outcome
    public var question: String?
    /// The tasks above that opened a pull request.
    public var prs: [TaskPR]?

    public struct TaskPR: Codable, Hashable, Sendable {
        public var taskId: String
        public var repo: String
        public var number: Int
        public init(taskId: String, repo: String, number: Int) {
            self.taskId = taskId
            self.repo = repo
            self.number = number
        }
    }

    public init(taskIds: [String], childIds: [String], titles: [String], agents: [String], outcome: Outcome, question: String? = nil, prs: [TaskPR]? = nil) {
        self.taskIds = taskIds
        self.childIds = childIds
        self.titles = titles
        self.agents = agents
        self.outcome = outcome
        self.question = question
        self.prs = prs
    }
}

/// A timeline item: a card where a bot asks its owner for a connector, added with `bot.connector.set`.
public struct ConnectorRequest: Codable, Hashable, Sendable {
    public var name: String
    public var reason: String
    public init(name: String, reason: String) {
        self.name = name
        self.reason = reason
    }
}

/// A timeline item: a file a bot sent its owner, read with `bot.attachment`.
public struct SentFile: Codable, Hashable, Sendable {
    public var botId: String
    public var fileId: String
    public var name: String
    public var size: Int
    public init(botId: String, fileId: String, name: String, size: Int) {
        self.botId = botId
        self.fileId = fileId
        self.name = name
        self.size = size
    }
}

/// A message waiting for its session's turn to end.
public struct QueueEntry: Codable, Hashable, Sendable, Identifiable {
    public struct Origin: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let user: Self = "user"
        public static let wake: Self = "wake"
        public static let question: Self = "question"
        public static let context: Self = "context"
    }

    public struct State: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let pending: Self = "pending"
        public static let sending: Self = "sending"
        public static let held: Self = "held"
    }

    public var id: String
    public var text: String
    public var origin: Origin
    public var state: State
    public var order: Double

    public init(id: String, text: String, origin: Origin, state: State, order: Double) {
        self.id = id
        self.text = text
        self.origin = origin
        self.state = state
        self.order = order
    }
}

/// `queue.list` and `queue.update`: a chat's whole queue.
public struct QueueList: Codable, Hashable, Sendable {
    public var agentId: String
    public var entries: [QueueEntry]
    public init(agentId: String, entries: [QueueEntry]) {
        self.agentId = agentId
        self.entries = entries
    }
}

extension ClientMessage {
    /// `queue.cancel` and `queue.send_now`.
    public struct QueueEntryRef: Codable, Hashable, Sendable {
        public var agentId: String
        public var entryId: String
        public init(agentId: String, entryId: String) {
            self.agentId = agentId
            self.entryId = entryId
        }
    }

    public struct QueueEdit: Codable, Hashable, Sendable {
        public var agentId: String
        public var entryId: String
        public var text: String
        public init(agentId: String, entryId: String, text: String) {
            self.agentId = agentId
            self.entryId = entryId
            self.text = text
        }
    }

    /// Moves the entry before `before`, or to the end without it.
    public struct QueueReorder: Codable, Hashable, Sendable {
        public var agentId: String
        public var entryId: String
        public var before: String?
        public init(agentId: String, entryId: String, before: String? = nil) {
            self.agentId = agentId
            self.entryId = entryId
            self.before = before
        }
    }
}
