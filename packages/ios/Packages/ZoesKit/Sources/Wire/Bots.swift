import Foundation

/// A bot's rule for taking hand-offs: the bot `from` hands it work `about`, and wants an answer within `answerWithinHours`.
public struct BotWake: Codable, Hashable, Sendable {
    public var from: String
    public var about: String
    public var answerWithinHours: Int
    public var enabled: Bool

    public init(from: String, about: String, answerWithinHours: Int, enabled: Bool) {
        self.from = from
        self.about = about
        self.answerWithinHours = answerWithinHours
        self.enabled = enabled
    }
}

/// A bot: a named agent with its own soul, memory and mode. `project` is the project's path, nil for a bot of no
/// project. `access` is its mode (ask, edits, auto, full); `terminalId` its home chat; `avatar` an emoji, nil for its
/// initials; `firstRun` true until the turn answering the owner's first message ends. `kickoff` is where its hidden first
/// turn stands (starting, running, replied, start_failed, no_reply), nil for none; `kickoffError` why it failed.
public struct BotInfo: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var project: String?
    public var template: String?
    public var model: String?
    public var effort: String?
    /// The harness it runs on, a provider id; nil from a pocketd before harnesses, whose bots run on claude.
    public var agent: String?
    /// The harnesses its workers may run on.
    public var workers: [String]?
    public var access: String
    public var githubIdentity: String?
    public var paused: Bool?
    public var terminalId: String?
    public var avatar: String?
    public var firstRun: Bool?
    public var kickoff: String?
    public var kickoffError: String?
    public var createdAt: Int
    /// The bot's MCP servers by name, in order; never their config or secrets.
    public var connectors: [String]?
    /// Where a ticket the bot files lands: never, todo or queued. `openAtOnce` caps its open tickets.
    public var codeWork: String?
    public var openAtOnce: Int?
    /// The changes to a ticket it filed that don't wake it: merged, failed, closed.
    public var ticketQuiet: [String]?
    /// The ticket wake keeps a run that found nothing out of the Home chat.
    public var ticketOnlyFound: Bool?
    /// The owner lets it file tickets; off, its code work goes to its workers.
    public var tickets: Bool?
    /// The bots whose hand-offs it takes.
    public var botWakes: [BotWake]?
    /// The bot said something its owner hasn't read; the new messages divider goes above item `unreadItemId` of home
    /// chat `unreadAgentId`.
    public var unread: Bool?
    public var unreadAgentId: String?
    public var unreadItemId: String?
    /// The linked host it runs on; nil for this computer. `homeAgentId` is its Home chat there (`host/agent`) while
    /// one is open; `hostError` ("Couldn't reach <host>") says its work waits until the host is back or it moves here.
    public var host: String?
    public var homeAgentId: String?
    public var hostError: String?
    /// The projects it works in, by path, in order; `project` is the first, kept for older clients.
    public var projects: [String]?
    /// Pinned to the strip at the top; `pinnedAt` (unix ms) orders the strip, oldest first.
    public var pinned: Bool?
    public var pinnedAt: Int?
    /// What it is for: SOUL.md's first paragraph.
    public var job: String?
    /// How its new work starts: now or ask.
    public var newWork: String?
    /// pocketd reads its work for failures worth a next step: its activity's suggestions.
    public var reviews: Bool?
    /// The folders it keeps to, globs relative to the project; nil is anywhere.
    public var folders: [String]?
    /// The commands it runs without asking.
    public var allow: [String]?
    /// Its turns and workers under way; nil for none.
    public var running: Int?
    /// The line saying what it waits on its owner for; nil when nothing.
    public var needs: String?

    public init(
        id: String, name: String, project: String? = nil, template: String? = nil, model: String? = nil,
        effort: String? = nil, agent: String? = nil, workers: [String]? = nil, access: String,
        githubIdentity: String? = nil, paused: Bool? = nil, terminalId: String? = nil, avatar: String? = nil, firstRun: Bool? = nil,
        kickoff: String? = nil, kickoffError: String? = nil, createdAt: Int,
        connectors: [String]? = nil, codeWork: String? = nil, openAtOnce: Int? = nil,
        ticketQuiet: [String]? = nil, ticketOnlyFound: Bool? = nil, tickets: Bool? = nil,
        botWakes: [BotWake]? = nil, unread: Bool? = nil, unreadAgentId: String? = nil, unreadItemId: String? = nil,
        host: String? = nil, homeAgentId: String? = nil, hostError: String? = nil,
        projects: [String]? = nil, pinned: Bool? = nil, pinnedAt: Int? = nil, job: String? = nil, newWork: String? = nil,
        reviews: Bool? = nil, folders: [String]? = nil, allow: [String]? = nil, running: Int? = nil, needs: String? = nil
    ) {
        self.id = id
        self.name = name
        self.project = project
        self.template = template
        self.model = model
        self.effort = effort
        self.agent = agent
        self.workers = workers
        self.access = access
        self.githubIdentity = githubIdentity
        self.paused = paused
        self.terminalId = terminalId
        self.avatar = avatar
        self.firstRun = firstRun
        self.kickoff = kickoff
        self.kickoffError = kickoffError
        self.createdAt = createdAt
        self.connectors = connectors
        self.codeWork = codeWork
        self.openAtOnce = openAtOnce
        self.ticketQuiet = ticketQuiet
        self.ticketOnlyFound = ticketOnlyFound
        self.tickets = tickets
        self.botWakes = botWakes
        self.unread = unread
        self.unreadAgentId = unreadAgentId
        self.unreadItemId = unreadItemId
        self.host = host
        self.homeAgentId = homeAgentId
        self.hostError = hostError
        self.projects = projects
        self.pinned = pinned
        self.pinnedAt = pinnedAt
        self.job = job
        self.newWork = newWork
        self.reviews = reviews
        self.folders = folders
        self.allow = allow
        self.running = running
        self.needs = needs
    }
}

/// A group of bots working together. `members` are bot ids in order; `githubIdentity` is "" when it inherits.
public struct GroupInfo: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var project: String?
    public var template: String?
    public var githubIdentity: String
    public var members: [String]
    public var createdAt: Int

    public init(
        id: String, name: String, project: String? = nil, template: String? = nil, githubIdentity: String = "",
        members: [String] = [], createdAt: Int
    ) {
        self.id = id
        self.name = name
        self.project = project
        self.template = template
        self.githubIdentity = githubIdentity
        self.members = members
        self.createdAt = createdAt
    }
}

/// Every bot in order, sent whole on hello and on each change to a connection with `bots.v2`.
public struct BotList: Codable, Hashable, Sendable {
    public var bots: [BotInfo]
    public init(bots: [BotInfo]) { self.bots = bots }
}

/// Every group in order, sent whole on hello and on each change to a connection with `bots.v2`.
public struct GroupList: Codable, Hashable, Sendable {
    public var groups: [GroupInfo]
    public init(groups: [GroupInfo]) { self.groups = groups }
}

/// bot.update's change: a nil field stays as it is. `project` "" is no project, `model` "" the host default,
/// `githubIdentity` "" the group's; `allTools` puts `tools` back to every tool. `agent` switches its harness (its Home
/// chat ends and the next starts there; an unnamed model or effort goes back to the default); `workers` replaces the
/// harnesses its workers may run on, empty for its own only.
public struct BotPatch: Codable, Hashable, Sendable {
    public var name: String?
    public var project: String?
    public var model: String?
    public var effort: String?
    public var agent: String?
    public var workers: [String]?
    public var access: String?
    public var githubIdentity: String?
    public var avatar: String?
    public var paused: Bool?
    public var askers: [String]?
    public var tools: [String]?
    public var allTools: Bool?
    public var disallowedTools: [String]?
    public var codeWork: String?
    public var openAtOnce: Int?
    public var ticketQuiet: [String]?
    public var ticketOnlyFound: Bool?
    public var tickets: Bool?
    /// Replaces the whole list of hand-off rules.
    public var botWakes: [BotWake]?
    /// Moves it to a linked host by id, or back to this computer with ""; its next Home chat starts there.
    public var host: String?
    /// Replaces the projects it works in, by path; `project` becomes the first.
    public var projects: [String]?
    public var pinned: Bool?
    /// Rewrites only SOUL.md's first paragraph.
    public var job: String?
    public var newWork: String?
    public var reviews: Bool?
    /// Replace their lists.
    public var folders: [String]?
    public var allow: [String]?

    public init(
        name: String? = nil, project: String? = nil, model: String? = nil, effort: String? = nil,
        agent: String? = nil, workers: [String]? = nil, access: String? = nil, githubIdentity: String? = nil, avatar: String? = nil, paused: Bool? = nil, askers: [String]? = nil,
        tools: [String]? = nil, allTools: Bool? = nil, disallowedTools: [String]? = nil,
        codeWork: String? = nil, openAtOnce: Int? = nil, ticketQuiet: [String]? = nil, ticketOnlyFound: Bool? = nil,
        tickets: Bool? = nil, botWakes: [BotWake]? = nil, host: String? = nil,
        projects: [String]? = nil, pinned: Bool? = nil, job: String? = nil, newWork: String? = nil,
        reviews: Bool? = nil, folders: [String]? = nil, allow: [String]? = nil
    ) {
        self.projects = projects
        self.pinned = pinned
        self.job = job
        self.newWork = newWork
        self.reviews = reviews
        self.folders = folders
        self.allow = allow
        self.name = name
        self.project = project
        self.model = model
        self.effort = effort
        self.agent = agent
        self.workers = workers
        self.access = access
        self.githubIdentity = githubIdentity
        self.avatar = avatar
        self.paused = paused
        self.askers = askers
        self.tools = tools
        self.allTools = allTools
        self.disallowedTools = disallowedTools
        self.codeWork = codeWork
        self.openAtOnce = openAtOnce
        self.ticketQuiet = ticketQuiet
        self.ticketOnlyFound = ticketOnlyFound
        self.tickets = tickets
        self.botWakes = botWakes
        self.host = host
    }
}

/// group.update's change: `members` replaces the list in order; a bot in another group moves out of it.
public struct GroupPatch: Codable, Hashable, Sendable {
    public var name: String?
    public var members: [String]?
    public var githubIdentity: String?

    public init(name: String? = nil, members: [String]? = nil, githubIdentity: String? = nil) {
        self.name = name
        self.members = members
        self.githubIdentity = githubIdentity
    }
}

/// A skill a bot proposed: its folder name under `skills/` and its SKILL.md.
public struct SkillDraft: Codable, Hashable, Sendable {
    public var name: String
    public var body: String
    public init(name: String, body: String) {
        self.name = name
        self.body = body
    }
}

/// A bot a bot proposed; `connectors` are server names only, never secrets.
public struct BotDraft: Codable, Hashable, Sendable {
    public var name: String
    public var soul: String
    public var skills: [SkillDraft]
    public var connectors: [String]
    public init(name: String, soul: String = "", skills: [SkillDraft] = [], connectors: [String] = []) {
        self.name = name
        self.soul = soul
        self.skills = skills
        self.connectors = connectors
    }
}

/// A lesson a bot drew from the owner's correction: the fact to keep (only in `project` when set), the fact it
/// `replaces` and that fact's `previous` text, and the owner's words it came from.
public struct MemoryDraft: Codable, Hashable, Sendable {
    public var text: String
    public var project: String?
    public var replaces: String?
    public var previous: String?
    public var quote: String
    public init(text: String, project: String? = nil, replaces: String? = nil, previous: String? = nil, quote: String) {
        self.text = text
        self.project = project
        self.replaces = replaces
        self.previous = previous
        self.quote = quote
    }
}

/// A draft's content, exactly one of `bot`, `skill`, `memory`; draft.accept's `edits` replace it whole.
public struct DraftBody: Codable, Hashable, Sendable {
    public var bot: BotDraft?
    public var skill: SkillDraft?
    public var memory: MemoryDraft?
    public init(bot: BotDraft? = nil, skill: SkillDraft? = nil, memory: MemoryDraft? = nil) {
        self.bot = bot
        self.skill = skill
        self.memory = memory
    }
}

/// A draft as the owner sees it. `kind` is bot, skill or memory; `status` open, accepted, dismissed or expired;
/// `result` what accept made, nil while it is open.
public struct DraftInfo: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var kind: String
    public var proposerBotId: String
    public var status: String
    public var why: String?
    public var bot: BotDraft?
    public var skill: SkillDraft?
    public var memory: MemoryDraft?
    public var result: DraftResult?
    public var createdAt: Int
    public var expiresAt: Int

    public init(
        id: String, kind: String, proposerBotId: String, status: String, why: String? = nil, bot: BotDraft? = nil,
        skill: SkillDraft? = nil, memory: MemoryDraft? = nil, result: DraftResult? = nil, createdAt: Int, expiresAt: Int
    ) {
        self.id = id
        self.kind = kind
        self.proposerBotId = proposerBotId
        self.status = status
        self.why = why
        self.bot = bot
        self.skill = skill
        self.memory = memory
        self.result = result
        self.createdAt = createdAt
        self.expiresAt = expiresAt
    }
}

/// What draft.accept made: the new bot's id (for a skill, the bot that got it).
public struct DraftResult: Codable, Hashable, Sendable {
    public var botIds: [String]
    public init(botIds: [String]) {
        self.botIds = botIds
    }
}

/// Every draft the owner can still see, sent whole on hello and on each change to a connection with `bots.v2`.
public struct DraftList: Codable, Hashable, Sendable {
    public var drafts: [DraftInfo]
    public init(drafts: [DraftInfo]) { self.drafts = drafts }
}

/// A skill in a bot's `skills/`; `approved` is false for one never approved or changed since.
public struct SkillInfo: Codable, Hashable, Sendable {
    public var name: String
    public var sha: String
    public var approved: Bool
    public init(name: String, sha: String, approved: Bool) {
        self.name = name
        self.sha = sha
        self.approved = approved
    }
}

/// One bot's skills, pushed on hello and on each change.
public struct BotSkills: Codable, Hashable, Sendable {
    public var botId: String
    public var skills: [SkillInfo]
    public init(botId: String, skills: [SkillInfo]) {
        self.botId = botId
        self.skills = skills
    }
}

/// The answer to bot.file.read and to a bot.file.write that landed (the request id is the frame's); `revision` ""
/// is a file that does not exist yet.
public struct BotFile: Codable, Hashable, Sendable {
    public var botId: String
    public var path: String
    public var content: String
    public var revision: String
    public init(botId: String, path: String, content: String, revision: String) {
        self.botId = botId
        self.path = path
        self.content = content
        self.revision = revision
    }
}

/// Where a memory fact came from: `kind` is chat, run, ticket, bot (another bot) or owner; `label` names it.
public struct MemorySource: Codable, Hashable, Sendable {
    public var kind: String
    public var label: String
    public init(kind: String, label: String) {
        self.kind = kind
        self.label = label
    }
}

/// One fact of a bot's memory, a line of its MEMORY.md unless archived. `state` is new, kept or archived; `project`
/// the Project it holds in, nil for every Project.
public struct MemoryFact: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var text: String
    public var state: String
    public var source: MemorySource
    public var createdAt: Int64
    public var changedAt: Int64
    public var project: String?
    public init(
        id: String, text: String, state: String, source: MemorySource, createdAt: Int64, changedAt: Int64,
        project: String? = nil
    ) {
        self.id = id
        self.text = text
        self.state = state
        self.source = source
        self.createdAt = createdAt
        self.changedAt = changedAt
        self.project = project
    }
}

/// A fact a worker's brief quoted from its bot's memory.
public struct Recalled: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var text: String
    public var project: String?
    public var source: MemorySource
    public init(id: String, text: String, project: String? = nil, source: MemorySource) {
        self.id = id
        self.text = text
        self.project = project
        self.source = source
    }
}

/// Lines of a memory a tidy-up made one: the texts it took in and the text it made.
public struct MemoryMerge: Codable, Hashable, Sendable {
    public var from: [String]
    public var into: String
    public init(from: [String], into: String) {
        self.from = from
        self.into = into
    }
}

/// One change to a fact: `change` is added, kept, archived, edited or forgotten, `actor` bot or owner, `text` the
/// fact after it (before it, for a forget). `undoable` is true for the latest change to its fact.
/// The nightly tidy-up is one entry: `change` tidied, `actor` tidy, an empty `factId`, `text` what it did ("Tidied 12
/// lines: 3 merged, 9 moved to archive"), `merged` and `archived` which lines. `undoable` is true while each of them
/// is still the latest change to its fact, and Undo takes all of it back.
public struct MemoryEntry: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var factId: String
    public var change: String
    public var actor: String
    public var text: String
    public var at: Int64
    public var undoable: Bool
    public var merged: [MemoryMerge]?
    public var archived: [String]?
    public init(id: String, factId: String, change: String, actor: String, text: String, at: Int64, undoable: Bool,
                merged: [MemoryMerge]? = nil, archived: [String]? = nil) {
        self.id = id
        self.factId = factId
        self.change = change
        self.actor = actor
        self.text = text
        self.at = at
        self.undoable = undoable
        self.merged = merged
        self.archived = archived
    }
}

/// A bot's facts and its latest changes, newest first: the answer to bot.memory (with the frame's id) and a push after
/// a change.
public struct BotMemory: Codable, Hashable, Sendable {
    public var botId: String
    public var facts: [MemoryFact]
    public var history: [MemoryEntry]
    public init(botId: String, facts: [MemoryFact], history: [MemoryEntry]) {
        self.botId = botId
        self.facts = facts
        self.history = history
    }
}

/// One line of a bot's activity. `id` is "<kind>:<source id>", `kind` ticket, run, handoff or memory, `at` when it last
/// changed (unix ms). `state` is a ticket's Board state (todo, queued, live, closed, with `status` and `closedWhy`), a
/// run's (working, done, quiet, failed), a hand-off's (sent, answered, noanswer) or a memory change. A run says what woke
/// it in `trigger` (schedule, webhook, manual, ticket), the wake to run again in `automationId`, its session in
/// `agentId` and when it ended in `endedAt`. `undo` is the memory history entry bot.memory.undo takes.
public struct ActivityEntry: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var kind: String
    public var at: Int64
    public var title: String
    public var state: String
    public var detail: String?
    public var ticketId: String?
    public var number: Int64?
    public var status: String?
    public var closedWhy: String?
    public var trigger: String?
    public var automationId: String?
    public var agentId: String?
    public var endedAt: Int64?
    public var undo: String?
    /// "now", "next" or "done" on a work item: a run, a hand-off or a worker.
    public var bucket: String?
    /// A worker's pull request.
    public var pr: PRRef?
    /// The facts a worker's brief quoted.
    public var recalled: [Recalled]?
    public init(
        id: String, kind: String, at: Int64, title: String, state: String, detail: String? = nil, ticketId: String? = nil,
        number: Int64? = nil, status: String? = nil, closedWhy: String? = nil, trigger: String? = nil, automationId: String? = nil,
        agentId: String? = nil, endedAt: Int64? = nil, undo: String? = nil, bucket: String? = nil, pr: PRRef? = nil,
        recalled: [Recalled]? = nil
    ) {
        self.id = id
        self.kind = kind
        self.at = at
        self.title = title
        self.state = state
        self.detail = detail
        self.ticketId = ticketId
        self.number = number
        self.status = status
        self.closedWhy = closedWhy
        self.trigger = trigger
        self.automationId = automationId
        self.agentId = agentId
        self.endedAt = endedAt
        self.undo = undo
        self.bucket = bucket
        self.pr = pr
        self.recalled = recalled
    }
}

/// A next step a review of a bot's work found: a failure nobody has taken up. `id` names its evidence ("worker:<task>",
/// "run:<run>", "ticket:<ticket>/<session>"), so new evidence is a new suggestion; bot.suggestion.dismiss takes it. `at`
/// is when it failed (unix ms). `why` says what failed; `agentId` is the session it failed in, `taskId` the worker whose
/// log shows it, `ticketId` its ticket.
public struct Suggestion: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var at: Int64
    public var title: String
    public var why: String?
    public var agentId: String?
    public var taskId: String?
    public var ticketId: String?
    public init(id: String, at: Int64, title: String, why: String? = nil, agentId: String? = nil, taskId: String? = nil, ticketId: String? = nil) {
        self.id = id
        self.at = at
        self.title = title
        self.why = why
        self.agentId = agentId
        self.taskId = taskId
        self.ticketId = ticketId
    }
}

/// A bot's activity, newest first (at most 200), and its suggestions, newest first: the answer to bot.activity (with
/// the frame's id) and a push after a change.
public struct BotActivity: Codable, Hashable, Sendable {
    public var botId: String
    public var entries: [ActivityEntry]
    public var suggestions: [Suggestion]?
    public init(botId: String, entries: [ActivityEntry], suggestions: [Suggestion]? = nil) {
        self.botId = botId
        self.entries = entries
        self.suggestions = suggestions
    }
}

/// One of a bot's home chats in a bot.timeline page: a "New chat" break goes where it starts. Item ids and seqs are
/// its own.
public struct BotChat: Codable, Hashable, Sendable {
    public var agentId: String
    public var startedAt: Int
    public var items: [TimelineItem]
    public init(agentId: String, startedAt: Int, items: [TimelineItem]) {
        self.agentId = agentId
        self.startedAt = startedAt
        self.items = items
    }
}

/// A page of a bot's chat across its home chats, oldest first.
/// The owner's marks on one item of a bot's chat: its reactions, in the order they were added, and whether it is pinned.
public struct ItemMarks: Codable, Hashable, Sendable {
    public var agentId: String
    public var itemId: String
    public var reactions: [String]
    public var pinned: Bool
    public init(agentId: String, itemId: String, reactions: [String] = [], pinned: Bool = false) {
        self.agentId = agentId
        self.itemId = itemId
        self.reactions = reactions
        self.pinned = pinned
    }
}

/// Every mark on a bot's chat, sent on `bot.open` and after each change.
public struct BotMarks: Codable, Hashable, Sendable {
    public var botId: String
    public var marks: [ItemMarks]
    public init(botId: String, marks: [ItemMarks]) {
        self.botId = botId
        self.marks = marks
    }
}

/// The answer to `bot.attachment`.
public struct BotAttachment: Codable, Hashable, Sendable {
    public var botId: String
    public var fileId: String
    public var name: String
    public var data: Data
    public init(botId: String, fileId: String, name: String, data: Data) {
        self.botId = botId
        self.fileId = fileId
        self.name = name
        self.data = data
    }
}

/// The answer to `bot.attachment.put`'s last chunk.
public struct BotAttachmentDone: Codable, Hashable, Sendable {
    public var botId: String
    public var fileId: String
    public init(botId: String, fileId: String) {
        self.botId = botId
        self.fileId = fileId
    }
}

/// Something a bot's chat holds, from item `itemId` of home chat `agentId`. `kind` is image, link, file or pin.
public struct LibraryEntry: Codable, Hashable, Sendable, Identifiable {
    public var id: Int
    public var kind: String
    public var title: String
    public var url: String?
    public var fileId: String?
    public var at: Int
    public var agentId: String
    public var itemId: String
    public init(id: Int, kind: String, title: String, url: String? = nil, fileId: String? = nil, at: Int, agentId: String, itemId: String) {
        self.id = id
        self.kind = kind
        self.title = title
        self.url = url
        self.fileId = fileId
        self.at = at
        self.agentId = agentId
        self.itemId = itemId
    }
}

/// The answer to `bot.library`.
public struct BotLibrary: Codable, Hashable, Sendable {
    public var botId: String
    public var entries: [LibraryEntry]
    public var hasMore: Bool
    public init(botId: String, entries: [LibraryEntry], hasMore: Bool) {
        self.botId = botId
        self.entries = entries
        self.hasMore = hasMore
    }
}

/// The answer to `bot.stop` and `bots.stop`: the turns and workers stopped, and the queued workers cancelled.
public struct BotsStopped: Codable, Hashable, Sendable {
    public var turns: Int
    public var workers: Int
    public var queued: Int
    public init(turns: Int, workers: Int, queued: Int) {
        self.turns = turns
        self.workers = workers
        self.queued = queued
    }
}

/// The answer to `bot.proof`; `tree` is where `gh.pr.merge` merges it. With a `problem` only `pr` is known, if that.
public struct BotProof: Codable, Hashable, Sendable {
    public struct PR: Codable, Hashable, Sendable {
        public var repo: String
        public var number: Int
        public var title: String
        public var url: String
        public var base: String
        public var head: String
        public init(repo: String, number: Int, title: String, url: String, base: String, head: String) {
            self.repo = repo
            self.number = number
            self.title = title
            self.url = url
            self.base = base
            self.head = head
        }
    }

    /// `kind` is skipped-test, with `text`, or outside-folders, with `paths`.
    public struct Flag: Codable, Hashable, Sendable {
        public var kind: String
        public var text: String?
        public var paths: [String]?
        public init(kind: String, text: String? = nil, paths: [String]? = nil) {
            self.kind = kind
            self.text = text
            self.paths = paths
        }
    }

    public var botId: String
    public var taskId: String
    public var tree: String?
    /// missing, signedOut, noRemote, noPR or failed.
    public var problem: String?
    public var pr: PR?
    public var checks: Checks?
    public var mergeable: String?
    /// Commits its base has and it hasn't.
    public var behind: Int
    public var diff: WorkDiff?
    public var flags: [Flag]
    public init(
        botId: String, taskId: String, tree: String? = nil, problem: String? = nil, pr: PR? = nil, checks: Checks? = nil, mergeable: String? = nil,
        behind: Int = 0, diff: WorkDiff? = nil, flags: [Flag] = []
    ) {
        self.botId = botId
        self.taskId = taskId
        self.tree = tree
        self.problem = problem
        self.pr = pr
        self.checks = checks
        self.mergeable = mergeable
        self.behind = behind
        self.diff = diff
        self.flags = flags
    }
}

/// What pocketd did for a bot beside the answer its owner gave, as saving a command it may run.
public struct BotNotice: Codable, Hashable, Sendable {
    public var botId: String
    public var text: String
    public init(botId: String, text: String) {
        self.botId = botId
        self.text = text
    }
}

public struct BotTimeline: Codable, Hashable, Sendable {
    public var botId: String
    public var chats: [BotChat]
    public var hasOlder: Bool
    public init(botId: String, chats: [BotChat], hasOlder: Bool) {
        self.botId = botId
        self.chats = chats
        self.hasOlder = hasOlder
    }
}

/// A member a template creates: its key, the bot's name and model, and the names of the skills it comes with.
public struct TemplateMemberInfo: Codable, Hashable, Sendable {
    public var key: String
    public var name: String
    public var model: String?
    public var skills: [String]
    public init(key: String, name: String, model: String? = nil, skills: [String] = []) {
        self.key = key
        self.name = name
        self.model = model
        self.skills = skills
    }
}

/// A template as the gallery shows it; `source` is builtin or user, `connectors` the MCP servers its members come
/// with (by name), `automations` how many automations it defines.
public struct TemplateInfo: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var source: String
    public var description: String?
    public var githubIdentity: String
    public var members: [TemplateMemberInfo]
    public var connectors: [String]
    public var automations: Int
    public init(
        id: String, name: String, source: String, description: String? = nil, githubIdentity: String,
        members: [TemplateMemberInfo] = [], connectors: [String] = [], automations: Int = 0
    ) {
        self.id = id
        self.name = name
        self.source = source
        self.description = description
        self.githubIdentity = githubIdentity
        self.members = members
        self.connectors = connectors
        self.automations = automations
    }
}

/// Every template, built-ins first: the answer to template.list (with the frame's id) and a push after a change.
public struct TemplateList: Codable, Hashable, Sendable {
    public var templates: [TemplateInfo]
    public init(templates: [TemplateInfo]) { self.templates = templates }
}

extension ClientMessage {
    /// `githubIdentity` "" inherits the group's; "owner" needs `ackOwnLogin`.
    public struct BotCreate: Codable, Hashable, Sendable {
        public var name: String
        public var hostId: String?
        public var project: String?
        public var template: String?
        public var job: String?
        public var avatar: String?
        public var githubIdentity: String?
        public var ackOwnLogin: Bool?
        /// The automation the bot is made from: it becomes the bot's wake.
        public var automationId: String?
        /// The harness it runs on, a provider id (Claude Code when nil), and those its workers may run on.
        public var agent: String?
        public var workers: [String]?
        /// The projects it works in, by path, in order; `project` is ignored when set.
        public var projects: [String]?
        public init(
            name: String, hostId: String? = nil, project: String? = nil, template: String? = nil, job: String? = nil,
            avatar: String? = nil, githubIdentity: String? = nil, ackOwnLogin: Bool? = nil, automationId: String? = nil,
            agent: String? = nil, workers: [String]? = nil, projects: [String]? = nil
        ) {
            self.projects = projects
            self.name = name
            self.hostId = hostId
            self.project = project
            self.template = template
            self.job = job
            self.avatar = avatar
            self.githubIdentity = githubIdentity
            self.ackOwnLogin = ackOwnLogin
            self.automationId = automationId
            self.agent = agent
            self.workers = workers
        }
    }

    public struct BotUpdate: Codable, Hashable, Sendable {
        public var botId: String
        public var patch: BotPatch
        public var ackOwnLogin: Bool?
        public init(botId: String, patch: BotPatch, ackOwnLogin: Bool? = nil) {
            self.botId = botId
            self.patch = patch
            self.ackOwnLogin = ackOwnLogin
        }
    }

    public struct BotRef: Codable, Hashable, Sendable {
        public var botId: String
        public init(botId: String) { self.botId = botId }
    }

    /// The owner read the bot's chat up to item `seq` of home chat `agentId`.
    /// `bot.attachment`: reads a file a `file` card names.
    public struct BotAttachmentRead: Codable, Hashable, Sendable {
        public var botId: String
        public var fileId: String
        public init(botId: String, fileId: String) {
            self.botId = botId
            self.fileId = fileId
        }
    }

    public struct BotRead: Codable, Hashable, Sendable {
        public var botId: String
        public var agentId: String
        public var seq: Int
        /// Mark as unread: moves the mark back to just before the bot's latest message.
        public var unread: Bool?
        public init(botId: String, agentId: String, seq: Int, unread: Bool? = nil) {
            self.botId = botId
            self.agentId = agentId
            self.seq = seq
            self.unread = unread
        }
    }

    /// `bot.react`: toggles the owner's reaction on an item of one of the bot's home chats.
    public struct BotReact: Codable, Hashable, Sendable {
        public var botId: String
        public var agentId: String
        public var itemId: String
        public var emoji: String
        public init(botId: String, agentId: String, itemId: String, emoji: String) {
            self.botId = botId
            self.agentId = agentId
            self.itemId = itemId
            self.emoji = emoji
        }
    }

    public struct BotPin: Codable, Hashable, Sendable {
        public var botId: String
        public var agentId: String
        public var itemId: String
        public var pinned: Bool
        public init(botId: String, agentId: String, itemId: String, pinned: Bool) {
            self.botId = botId
            self.agentId = agentId
            self.itemId = itemId
            self.pinned = pinned
        }
    }

    /// `filter` is all, images, links or files; `order` newest or oldest; `before` the id of the last entry already here.
    public struct BotLibraryPage: Codable, Hashable, Sendable {
        public var botId: String
        public var filter: String
        public var order: String
        public var query: String?
        public var before: Int?
        public init(botId: String, filter: String = "all", order: String = "newest", query: String? = nil, before: Int? = nil) {
            self.botId = botId
            self.filter = filter
            self.order = order
            self.query = query
            self.before = before
        }
    }

    /// One chunk, at most 512 KB, of a file for the bot under an id this client picks.
    public struct BotAttachmentPut: Codable, Hashable, Sendable {
        public var botId: String
        public var fileId: String
        public var name: String
        public var index: Int
        public var data: Data
        public var last: Bool
        public init(botId: String, fileId: String, name: String, index: Int, data: Data, last: Bool) {
            self.botId = botId
            self.fileId = fileId
            self.name = name
            self.index = index
            self.data = data
            self.last = last
        }
    }

    /// The newest page, or with `agentId` and `beforeSeq` the page before that item.
    public struct BotTimelinePage: Codable, Hashable, Sendable {
        public var botId: String
        public var agentId: String?
        public var beforeSeq: Int?
        public var limit: Int?
        public init(botId: String, agentId: String? = nil, beforeSeq: Int? = nil, limit: Int? = nil) {
            self.botId = botId
            self.agentId = agentId
            self.beforeSeq = beforeSeq
            self.limit = limit
        }
    }

    public struct BotFileRef: Codable, Hashable, Sendable {
        public var botId: String
        public var path: String
        public init(botId: String, path: String) {
            self.botId = botId
            self.path = path
        }
    }

    /// `baseRevision` is the revision the edit started from, "" for a new file; a mismatch is `stale_file`.
    public struct BotFileWrite: Codable, Hashable, Sendable {
        public var botId: String
        public var path: String
        public var content: String
        public var baseRevision: String
        public init(botId: String, path: String, content: String, baseRevision: String) {
            self.botId = botId
            self.path = path
            self.content = content
            self.baseRevision = baseRevision
        }
    }

    /// The owner's change to a fact: exactly one of `state` (kept or archived), `text` or `forget` true.
    public struct MemorySet: Codable, Hashable, Sendable {
        public var botId: String
        public var factId: String
        public var state: String?
        public var text: String?
        public var forget: Bool?
        /// The Project the fact holds in; "" for every Project.
        public var project: String?
        public init(
            botId: String, factId: String, state: String? = nil, text: String? = nil, forget: Bool? = nil,
            project: String? = nil
        ) {
            self.botId = botId
            self.factId = factId
            self.state = state
            self.text = text
            self.forget = forget
            self.project = project
        }
    }

    /// Suggests a lesson from the owner's words, which waits as a memory draft for the owner to accept.
    public struct MemorySuggest: Codable, Hashable, Sendable {
        public var botId: String
        public var text: String
        public var quote: String
        public var project: String?
        public init(botId: String, text: String, quote: String, project: String? = nil) {
            self.botId = botId
            self.text = text
            self.quote = quote
            self.project = project
        }
    }

    /// Hides a suggestion; its id names its evidence, so new evidence comes as a new one.
    public struct SuggestionDismiss: Codable, Hashable, Sendable {
        public var botId: String
        public var suggestionId: String
        public init(botId: String, suggestionId: String) {
            self.botId = botId
            self.suggestionId = suggestionId
        }
    }

    /// Takes back a change, which must be the latest to its fact.
    public struct MemoryUndo: Codable, Hashable, Sendable {
        public var botId: String
        public var entryId: String
        public init(botId: String, entryId: String) {
            self.botId = botId
            self.entryId = entryId
        }
    }

    /// Hands a To do or Queued ticket to a bot, which is told in its Home chat and may start it.
    public struct TicketHand: Codable, Hashable, Sendable {
        public var botId: String
        public var ticketId: String
        public init(botId: String, ticketId: String) {
            self.botId = botId
            self.ticketId = ticketId
        }
    }

    public struct BotThread: Codable, Hashable, Sendable {
        public var botId: String
        public var agentId: String
        public var taskId: String
        public var title: String
        public var text: String
        public var project: String?
    }

    /// One of a bot's workers or hand-offs.
    public struct WorkerRef: Codable, Hashable, Sendable {
        public var botId: String
        public var taskId: String
        public init(botId: String, taskId: String) {
            self.botId = botId
            self.taskId = taskId
        }
    }

    /// A goal of one of the owner's bots.
    public struct GoalRef: Codable, Hashable, Sendable {
        public var botId: String
        public var goalId: String
        public init(botId: String, goalId: String) {
            self.botId = botId
            self.goalId = goalId
        }
    }

    public struct SkillApprove: Codable, Hashable, Sendable {
        public var botId: String
        public var name: String
        public var sha: String
        public init(botId: String, name: String, sha: String) {
            self.botId = botId
            self.name = name
            self.sha = sha
        }
    }

    /// `config` is one MCP server entry with `{{secret:KEY}}` where a secret goes; `secrets` are those values by KEY.
    public struct ConnectorSet: Codable, Hashable, Sendable {
        public var botId: String
        public var name: String
        public var config: JSONValue
        public var secrets: [String: String]?
        public init(botId: String, name: String, config: JSONValue, secrets: [String: String]? = nil) {
            self.botId = botId
            self.name = name
            self.config = config
            self.secrets = secrets
        }
    }

    public struct ConnectorRef: Codable, Hashable, Sendable {
        public var botId: String
        public var name: String
        public init(botId: String, name: String) {
            self.botId = botId
            self.name = name
        }
    }

    public struct SkillRef: Codable, Hashable, Sendable {
        public var botId: String
        public var name: String
        public init(botId: String, name: String) {
            self.botId = botId
            self.name = name
        }
    }

    /// From a template, `omit` lists the member keys not to create; otherwise `members` are bot ids in order.
    public struct GroupCreate: Codable, Hashable, Sendable {
        public var name: String
        public var template: String?
        public var omit: [String]?
        public var project: String?
        public var members: [String]?
        public var githubIdentity: String
        public var ackOwnLogin: Bool?
        public init(
            name: String, template: String? = nil, omit: [String]? = nil, project: String? = nil,
            members: [String]? = nil, githubIdentity: String, ackOwnLogin: Bool? = nil
        ) {
            self.name = name
            self.template = template
            self.omit = omit
            self.project = project
            self.members = members
            self.githubIdentity = githubIdentity
            self.ackOwnLogin = ackOwnLogin
        }
    }

    public struct GroupUpdate: Codable, Hashable, Sendable {
        public var groupId: String
        public var patch: GroupPatch
        public var ackOwnLogin: Bool?
        public init(groupId: String, patch: GroupPatch, ackOwnLogin: Bool? = nil) {
            self.groupId = groupId
            self.patch = patch
            self.ackOwnLogin = ackOwnLogin
        }
    }

    /// Puts a bot in a group, or in none when `groupId` is nil.
    public struct GroupMove: Codable, Hashable, Sendable {
        public var botId: String
        public var groupId: String?
        public init(botId: String, groupId: String? = nil) {
            self.botId = botId
            self.groupId = groupId
        }
    }

    public struct GroupRef: Codable, Hashable, Sendable {
        public var groupId: String
        public init(groupId: String) { self.groupId = groupId }
    }

    /// `edits` nil accepts the draft as it stands.
    public struct DraftAccept: Codable, Hashable, Sendable {
        public var draftId: String
        public var edits: DraftBody?
        public init(draftId: String, edits: DraftBody? = nil) {
            self.draftId = draftId
            self.edits = edits
        }
    }

    public struct DraftRef: Codable, Hashable, Sendable {
        public var draftId: String
        public init(draftId: String) { self.draftId = draftId }
    }

    public struct TemplateSave: Codable, Hashable, Sendable {
        public var groupId: String
        public var name: String
        public init(groupId: String, name: String) {
            self.groupId = groupId
            self.name = name
        }
    }

    public struct TemplateRef: Codable, Hashable, Sendable {
        public var templateId: String
        public init(templateId: String) { self.templateId = templateId }
    }
}
