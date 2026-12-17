public struct DiffLine: Codable, Hashable, Sendable {
    public struct Kind: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let add: Self = "add"
        public static let del: Self = "del"
        public static let context: Self = "context"
    }

    public var number: Int?
    public var kind: Kind
    public var text: String

    public init(number: Int? = nil, kind: Kind, text: String) {
        self.number = number
        self.kind = kind
        self.text = text
    }
}

public struct FileDiff: Codable, Hashable, Sendable {
    public var lines: [DiffLine]
    public var additions: Int
    public var deletions: Int
    /// A write with no prior contents to compare against, so every line reads as added.
    public var contentOnly: Bool?

    public init(lines: [DiffLine], additions: Int, deletions: Int, contentOnly: Bool? = nil) {
        self.lines = lines
        self.additions = additions
        self.deletions = deletions
        self.contentOnly = contentOnly
    }
}

/// What a tool call acts on, keyed by `kind`.
public enum ToolDetail: Codable, Hashable, Sendable {
    case shell(command: String, description: String?)
    case read(path: String)
    case edit(path: String, diff: FileDiff?)
    case write(path: String, diff: FileDiff?)
    case search(query: String, path: String?)
    /// A sub-agent: `tokens` is the context it last answered from.
    case task(description: String, model: String?, tokens: Int?, phase: String?)
    /// `description` says what the call is about in words: the task a TaskStop or TaskOutput acts on.
    case other(name: String, input: JSONValue, description: String?)
    case unknown(kind: String)

    enum Keys: String, CodingKey {
        case kind, command, description, path, diff, query, model, tokens, phase, name, input
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "shell":
            self = .shell(command: try c.decode(String.self, forKey: .command), description: try c.decodeIfPresent(String.self, forKey: .description))
        case "read":
            self = .read(path: try c.decode(String.self, forKey: .path))
        case "edit":
            self = .edit(path: try c.decode(String.self, forKey: .path), diff: try c.decodeIfPresent(FileDiff.self, forKey: .diff))
        case "write":
            self = .write(path: try c.decode(String.self, forKey: .path), diff: try c.decodeIfPresent(FileDiff.self, forKey: .diff))
        case "search":
            self = .search(query: try c.decode(String.self, forKey: .query), path: try c.decodeIfPresent(String.self, forKey: .path))
        case "task":
            self = .task(
                description: try c.decode(String.self, forKey: .description),
                model: try c.decodeIfPresent(String.self, forKey: .model),
                tokens: try c.decodeIfPresent(Int.self, forKey: .tokens),
                phase: try c.decodeIfPresent(String.self, forKey: .phase))
        case "other":
            self = .other(
                name: try c.decode(String.self, forKey: .name),
                input: try c.decodeIfPresent(JSONValue.self, forKey: .input) ?? .null,
                description: try c.decodeIfPresent(String.self, forKey: .description))
        default:
            self = .unknown(kind: kind)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        try c.encode(kind, forKey: .kind)
        switch self {
        case .shell(let command, let description):
            try c.encode(command, forKey: .command)
            try c.encodeIfPresent(description, forKey: .description)
        case .read(let path):
            try c.encode(path, forKey: .path)
        case .edit(let path, let diff), .write(let path, let diff):
            try c.encode(path, forKey: .path)
            try c.encodeIfPresent(diff, forKey: .diff)
        case .search(let query, let path):
            try c.encode(query, forKey: .query)
            try c.encodeIfPresent(path, forKey: .path)
        case .task(let description, let model, let tokens, let phase):
            try c.encode(description, forKey: .description)
            try c.encodeIfPresent(model, forKey: .model)
            try c.encodeIfPresent(tokens, forKey: .tokens)
            try c.encodeIfPresent(phase, forKey: .phase)
        case .other(let name, let input, let description):
            try c.encode(name, forKey: .name)
            try c.encode(input, forKey: .input)
            try c.encodeIfPresent(description, forKey: .description)
        case .unknown:
            break
        }
    }

    public var kind: String {
        switch self {
        case .shell: "shell"
        case .read: "read"
        case .edit: "edit"
        case .write: "write"
        case .search: "search"
        case .task: "task"
        case .other: "other"
        case .unknown(let kind): kind
        }
    }

    /// The file a read, edit or write acts on.
    public var path: String? {
        switch self {
        case .read(let path), .edit(let path, _), .write(let path, _): path
        default: nil
        }
    }
}

public struct ToolCall: Codable, Hashable, Sendable {
    public struct Status: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let running: Self = "running"
        public static let ok: Self = "ok"
        public static let error: Self = "error"
    }

    public var toolUseId: String
    public var name: String
    public var detail: ToolDetail
    public var status: Status
    public var output: String?
    public var durationMs: Int?

    public init(toolUseId: String, name: String, detail: ToolDetail, status: Status, output: String? = nil, durationMs: Int? = nil) {
        self.toolUseId = toolUseId
        self.name = name
        self.detail = detail
        self.status = status
        self.output = output
        self.durationMs = durationMs
    }
}

public struct TaskItem: Codable, Hashable, Sendable {
    public struct Status: OpenString {
        public let rawValue: String
        public init(rawValue: String) { self.rawValue = rawValue }
        public static let pending: Self = "pending"
        public static let inProgress: Self = "in_progress"
        public static let completed: Self = "completed"
    }

    public var text: String
    public var status: Status

    public init(text: String, status: Status) {
        self.text = text
        self.status = status
    }
}

public struct TurnUsage: Codable, Hashable, Sendable {
    public var inputTokens: Int
    public var outputTokens: Int
    public var cacheReadTokens: Int?

    public init(inputTokens: Int, outputTokens: Int, cacheReadTokens: Int? = nil) {
        self.inputTokens = inputTokens
        self.outputTokens = outputTokens
        self.cacheReadTokens = cacheReadTokens
    }
}

/// A bot moved to another harness; `from` and `to` are provider ids.
public struct HarnessSwitch: Codable, Hashable, Sendable {
    public var from: String
    public var to: String

    public init(from: String, to: String) {
        self.from = from
        self.to = to
    }
}

/// What a timeline item holds, keyed by `kind`.
public enum TimelineBody: Hashable, Sendable {
    case user(text: String)
    case assistant(text: String)
    case thinking(text: String)
    case tool(ToolCall)
    case tasks([TaskItem])
    case plan(text: String)
    case compact(trigger: String)
    case result(ok: Bool, durationMs: Int, error: String?, usage: TurnUsage?)
    /// Why the agent went on without a prompt, or an error it went on after. `switched` marks a harness switch;
    /// `created` the notice standing for a new bot's hidden kickoff turn ("Bot created").
    case notice(text: String?, error: String?, switched: HarnessSwitch? = nil, created: Bool? = nil)
    /// What pocketd told this chat about the sessions it delegated to.
    case delivery(ChildDelivery)
    /// A card asking the user to add a host.
    case hostLink(HostLink)
    case connectorRequest(ConnectorRequest)
    case file(SentFile)
    case ask(BotAsk)
    case handoff(BotHandoff)
    /// What a bot this one handed work to sent back; the item's `via` says which.
    case report(text: String)
    case unknown(kind: String)

    public var kind: String {
        switch self {
        case .user: "user"
        case .assistant: "assistant"
        case .thinking: "thinking"
        case .tool: "tool"
        case .tasks: "tasks"
        case .plan: "plan"
        case .compact: "compact"
        case .result: "result"
        case .notice: "notice"
        case .delivery: "delivery"
        case .hostLink: "host_link"
        case .connectorRequest: "connector_request"
        case .file: "file"
        case .ask: "ask"
        case .handoff: "handoff"
        case .report: "report"
        case .unknown(let kind): kind
        }
    }
}

/// A permission a bot asks its owner for, answered with `permission.resolve` while `answer` is nil.
public struct BotAsk: Codable, Hashable, Sendable {
    /// `n` of the `total` asks open in the chat.
    public struct Place: Codable, Hashable, Sendable {
        public var n: Int
        public var total: Int
        public init(n: Int, total: Int) {
            self.n = n
            self.total = total
        }
    }

    public var requestId: String
    public var toolName: String
    public var detail: ToolDetail
    /// once, always, denied, or gone when nobody answered in time.
    public var answer: String?
    public var of: Place?
    public init(requestId: String, toolName: String, detail: ToolDetail, answer: String? = nil, of: Place? = nil) {
        self.requestId = requestId
        self.toolName = toolName
        self.detail = detail
        self.answer = answer
        self.of = of
    }
}

/// Work a bot handed to bot `to`, stopped with `bot.worker.stop`. `state` is working, done, failed or stopped.
public struct BotHandoff: Codable, Hashable, Sendable {
    public var taskId: String
    public var to: String
    public var brief: String
    public var state: String
    /// Unix milliseconds.
    public var startedAt: Int
    public init(taskId: String, to: String, brief: String, state: String, startedAt: Int) {
        self.taskId = taskId
        self.to = to
        self.brief = brief
        self.state = state
        self.startedAt = startedAt
    }
}

/// One entry of an agent's timeline. `seq` orders items within an `epoch`.
public struct TimelineItem: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var seq: Int
    /// Unix milliseconds.
    public var ts: Int
    /// The tool call that spawned the sub-agent this item belongs to.
    public var parentToolUseId: String?
    /// Who wrote a user item pocketd sent itself: wake, question, context or handoff. Nil on the user's own.
    public var origin: String?
    public var handoff: HandoffChange?
    /// A hand-off's: the name of the bot that handed the work over.
    public var from: String?
    /// What the owner's message in a bot's chat replies to.
    public var replyTo: ReplyTo?
    /// The files the owner's message to a bot carries, read with `bot.attachment`.
    public var files: [File]?
    /// On a bot's result item: who stopped the turn.
    public var stopped: Stopped?
    /// The bot whose chat this item came from.
    public var via: Via?
    public var body: TimelineBody

    public init(
        id: String, seq: Int, ts: Int, parentToolUseId: String? = nil, origin: String? = nil, from: String? = nil, replyTo: ReplyTo? = nil,
        files: [File]? = nil, stopped: Stopped? = nil, via: Via? = nil, handoff: HandoffChange? = nil, body: TimelineBody
    ) {
        self.id = id
        self.seq = seq
        self.ts = ts
        self.parentToolUseId = parentToolUseId
        self.origin = origin
        self.from = from
        self.replyTo = replyTo
        self.files = files
        self.stopped = stopped
        self.via = via
        self.handoff = handoff
        self.body = body
    }

    /// The item a message replies to: item `itemId` of session `agentId`, quoted as `snippet`.
    public struct ReplyTo: Codable, Hashable, Sendable {
        public var agentId: String
        public var itemId: String
        public var snippet: String
        public init(agentId: String, itemId: String, snippet: String) {
            self.agentId = agentId
            self.itemId = itemId
            self.snippet = snippet
        }
    }

    /// `kind` is image or file; `width` and `height` are an image's, when its format tells them.
    public struct File: Codable, Hashable, Sendable {
        public var fileId: String
        public var name: String
        public var kind: String
        public var width: Int?
        public var height: Int?
        public init(fileId: String, name: String, kind: String, width: Int? = nil, height: Int? = nil) {
            self.fileId = fileId
            self.name = name
            self.kind = kind
            self.width = width
            self.height = height
        }
    }

    /// `by` is "owner" or a bot's id.
    public struct Stopped: Codable, Hashable, Sendable {
        public var by: String
        public init(by: String) { self.by = by }
    }

    /// `kind` is handoff, on the user item it started, or report, on what came back; `from` is the bot's id.
    public struct Via: Codable, Hashable, Sendable {
        public var kind: String
        public var from: String
        /// The hand-off's task.
        public var taskId: String?
        public var brief: String?
        public init(kind: String, from: String, taskId: String? = nil, brief: String? = nil) {
            self.kind = kind
            self.from = from
            self.taskId = taskId
            self.brief = brief
        }
    }

    enum Keys: String, CodingKey {
        case kind, id, seq, ts, parentToolUseId, origin, handoff, from, replyTo, files, stopped, text, call, items, trigger, ok, durationMs, error, usage
        case taskIds, childIds, titles, agents, outcome, question
        case environmentId, hint, reason
        case prs, name, botId, fileId, size
        case switched = "switch"
        case created
        case via
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        id = try c.decode(String.self, forKey: .id)
        seq = try c.decode(Int.self, forKey: .seq)
        ts = try c.decode(Int.self, forKey: .ts)
        parentToolUseId = try c.decodeIfPresent(String.self, forKey: .parentToolUseId)
        origin = try c.decodeIfPresent(String.self, forKey: .origin)
        from = try c.decodeIfPresent(String.self, forKey: .from)
        replyTo = try c.decodeIfPresent(ReplyTo.self, forKey: .replyTo)
        files = try c.decodeIfPresent([File].self, forKey: .files)
        stopped = try c.decodeIfPresent(Stopped.self, forKey: .stopped)
        via = try c.decodeIfPresent(Via.self, forKey: .via)
        let kind = try c.decode(String.self, forKey: .kind)
        let text = { try c.decode(String.self, forKey: .text) }
        switch kind {
        case "user":
            body = .user(text: try text())
            handoff = try c.decodeIfPresent(HandoffChange.self, forKey: .handoff)
        case "assistant": body = .assistant(text: try text())
        case "thinking": body = .thinking(text: try text())
        case "plan": body = .plan(text: try text())
        case "tool": body = .tool(try c.decode(ToolCall.self, forKey: .call))
        case "tasks": body = .tasks(try c.decode([TaskItem].self, forKey: .items))
        case "compact": body = .compact(trigger: try c.decode(String.self, forKey: .trigger))
        case "result":
            body = .result(
                ok: try c.decode(Bool.self, forKey: .ok),
                durationMs: try c.decode(Int.self, forKey: .durationMs),
                error: try c.decodeIfPresent(String.self, forKey: .error),
                usage: try c.decodeIfPresent(TurnUsage.self, forKey: .usage))
        case "notice":
            body = .notice(
                text: try c.decodeIfPresent(String.self, forKey: .text), error: try c.decodeIfPresent(String.self, forKey: .error),
                switched: try c.decodeIfPresent(HarnessSwitch.self, forKey: .switched),
                created: try c.decodeIfPresent(Bool.self, forKey: .created))
        case "delivery":
            body = .delivery(
                ChildDelivery(
                    taskIds: try c.decode([String].self, forKey: .taskIds),
                    childIds: try c.decode([String].self, forKey: .childIds),
                    titles: try c.decode([String].self, forKey: .titles),
                    agents: try c.decode([String].self, forKey: .agents),
                    outcome: try c.decode(ChildDelivery.Outcome.self, forKey: .outcome),
                    question: try c.decodeIfPresent(String.self, forKey: .question),
                    prs: try c.decodeIfPresent([ChildDelivery.TaskPR].self, forKey: .prs)))
        case "host_link":
            body = .hostLink(
                HostLink(
                    environmentId: try c.decodeIfPresent(String.self, forKey: .environmentId),
                    hint: try c.decodeIfPresent(String.self, forKey: .hint),
                    reason: try c.decodeIfPresent(String.self, forKey: .reason)))
        case "connector_request":
            body = .connectorRequest(ConnectorRequest(name: try c.decode(String.self, forKey: .name), reason: try c.decode(String.self, forKey: .reason)))
        case "file":
            body = .file(
                SentFile(
                    botId: try c.decode(String.self, forKey: .botId),
                    fileId: try c.decode(String.self, forKey: .fileId),
                    name: try c.decode(String.self, forKey: .name),
                    size: try c.decode(Int.self, forKey: .size)))
        case "ask": body = .ask(try BotAsk(from: decoder))
        case "handoff": body = .handoff(try BotHandoff(from: decoder))
        case "report": body = .report(text: try text())
        default: body = .unknown(kind: kind)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Keys.self)
        try c.encode(body.kind, forKey: .kind)
        try c.encode(id, forKey: .id)
        try c.encode(seq, forKey: .seq)
        try c.encode(ts, forKey: .ts)
        try c.encodeIfPresent(parentToolUseId, forKey: .parentToolUseId)
        try c.encodeIfPresent(origin, forKey: .origin)
        try c.encodeIfPresent(from, forKey: .from)
        try c.encodeIfPresent(replyTo, forKey: .replyTo)
        try c.encodeIfPresent(files, forKey: .files)
        try c.encodeIfPresent(stopped, forKey: .stopped)
        try c.encodeIfPresent(via, forKey: .via)
        switch body {
        case .user(let text):
            try c.encode(text, forKey: .text)
            try c.encodeIfPresent(handoff, forKey: .handoff)
        case .assistant(let text), .thinking(let text), .plan(let text), .report(let text):
            try c.encode(text, forKey: .text)
        case .tool(let call): try c.encode(call, forKey: .call)
        case .tasks(let items): try c.encode(items, forKey: .items)
        case .compact(let trigger): try c.encode(trigger, forKey: .trigger)
        case .result(let ok, let durationMs, let error, let usage):
            try c.encode(ok, forKey: .ok)
            try c.encode(durationMs, forKey: .durationMs)
            try c.encodeIfPresent(error, forKey: .error)
            try c.encodeIfPresent(usage, forKey: .usage)
        case .notice(let text, let error, let switched, let created):
            try c.encodeIfPresent(text, forKey: .text)
            try c.encodeIfPresent(error, forKey: .error)
            try c.encodeIfPresent(switched, forKey: .switched)
            try c.encodeIfPresent(created, forKey: .created)
        case .delivery(let d):
            try c.encode(d.taskIds, forKey: .taskIds)
            try c.encode(d.childIds, forKey: .childIds)
            try c.encode(d.titles, forKey: .titles)
            try c.encode(d.agents, forKey: .agents)
            try c.encode(d.outcome, forKey: .outcome)
            try c.encodeIfPresent(d.question, forKey: .question)
            try c.encodeIfPresent(d.prs, forKey: .prs)
        case .hostLink(let l):
            try c.encodeIfPresent(l.environmentId, forKey: .environmentId)
            try c.encodeIfPresent(l.hint, forKey: .hint)
            try c.encodeIfPresent(l.reason, forKey: .reason)
        case .connectorRequest(let r):
            try c.encode(r.name, forKey: .name)
            try c.encode(r.reason, forKey: .reason)
        case .file(let f):
            try c.encode(f.botId, forKey: .botId)
            try c.encode(f.fileId, forKey: .fileId)
            try c.encode(f.name, forKey: .name)
            try c.encode(f.size, forKey: .size)
        case .ask(let a): try a.encode(to: encoder)
        case .handoff(let h): try h.encode(to: encoder)
        case .unknown: break
        }
    }
}

public struct Decision: OpenString {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let allow: Self = "allow"
    public static let deny: Self = "deny"
}

/// An allow variant offered beside plain allow and deny.
public struct PermissionOption: Codable, Hashable, Sendable {
    public var id: String
    public var label: String

    public init(id: String, label: String) {
        self.id = id
        self.label = label
    }
}

public struct PermissionRequest: Codable, Hashable, Sendable, Identifiable {
    public var machine: MachineRequest?
    public var requestId: String
    public var agentId: String
    public var toolName: String
    public var detail: ToolDetail
    public var options: [PermissionOption]?
    /// Set when a deny can carry a message back to the agent.
    public var feedback: Bool?
    /// Set when a member's request shows on its chain root: `agentId` is the root's session, this the member that asked.
    public var fromAgentId: String?
    /// The bot name of the member that asked, beside `fromAgentId`.
    public var fromBot: String?

    public var id: String { requestId }

    public init(
        requestId: String, agentId: String, toolName: String, detail: ToolDetail, options: [PermissionOption]? = nil,
        feedback: Bool? = nil, fromAgentId: String? = nil, fromBot: String? = nil
    ) {
        self.requestId = requestId
        self.agentId = agentId
        self.toolName = toolName
        self.detail = detail
        self.options = options
        self.feedback = feedback
        self.fromAgentId = fromAgentId
        self.fromBot = fromBot
    }
}
