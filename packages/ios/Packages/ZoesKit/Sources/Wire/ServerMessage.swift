/// Everything pocketd sends as a text frame, keyed by `type`. Payloads hold neither `type` nor the reply `id`;
/// `ServerFrame` carries the id.
public enum ServerMessage: Codable, Hashable, Sendable {
    case helloOk(HelloOk)
    case pairOk(PairOk)
    case pairOffer(PairOffer)
    case pairDone(PairDone)
    case agentList(AgentList)
    case agentUpdate(AgentUpdate)
    case agentDelivery(AgentDelivery)
    case agentCommands(AgentCommands)
    case skillsList(SkillsList)
    case agentMcp(AgentMcp)
    case agentBtw(AgentBtwAnswer)
    case agentSuggestion(AgentSuggestion)
    case agentHandoffPreview(AgentHandoffPreview)
    case agentRemoteControl(AgentRemoteLink)
    case agentStream(AgentStream)
    case agentTimeline(AgentTimeline)
    case permissionRequest(PermissionAsk)
    case permissionResolved(PermissionResolved)
    case ack
    case designAck(DesignAck)
    case agentCreating(AgentCreating)
    case agentProgress(LaunchProgress)
    case agentCreated(AgentCreated)
    case agentProviders(AgentProviders)
    case error(ServerError)
    case hostChanged(HostChanged)
    case worktreeNames(WorktreeNames)
    case namingFailed(NamingFailed)
    case localList(LocalList)
    case botList(BotList)
    case groupList(GroupList)
    case botFile(BotFile)
    case botSkills(BotSkills)
    case botMemory(BotMemory)
    case botActivity(BotActivity)
    case botTimeline(BotTimeline)
    case botAttachment(BotAttachment)
    case botAttachmentDone(BotAttachmentDone)
    case botLibrary(BotLibrary)
    case botsStopped(BotsStopped)
    case botProof(BotProof)
    case botTasks(BotTasks)
    case botTaskDetail(BotTaskDetail)
    case botTaskActivity(BotTaskActivity)
    case botTaskComments(BotTaskComments)
    case botTaskComment(BotTaskComment)
    case botTasksChanged(BotTasksChanged)
    case botNotice(BotNotice)
    case botMarks(BotMarks)
    case draftList(DraftList)
    case templateList(TemplateList)
    case automations(Automations)
    case board(Board)
    case projectList(ProjectList)
    case registryList(RegistryList)
    case sessionMoveList(SessionMoveList)
    case sessionMoveUpdate(SessionMoveUpdate)
    case machinePolicyList(MachinePolicyList)
    case hostLinksList(DirectLinkList)
    case hostLinksConfigured(DirectLinkConfigured)
    case machineTasksList(MachineTasksList)
    case taskRequest(TaskRequest)
    case terminalList(TerminalList)
    case terminalAttached(TerminalAttached)
    case terminalResized(TerminalResized)
    case terminalExited(TerminalExited)
    case terminalCreated(TerminalCreated)
    case portList(PortList)
    case portStopped(PortStopped)
    case simOpened(SimOpened)
    case worktreeProgress(LaunchProgress)
    case worktreeCreated(WorktreeCreated)
    case worktreeInspect(WorktreeInspect)
    case branchList(BranchList)
    case accountList(AccountList)
    case gitStatus(GitStatus)
    case gitChanged(GitChanged)
    case ghChanged(GhChanged)
    case gitDiff(GitDiff)
    case gitLog(GitLog)
    case gitCommit(CommitDetail)
    case gitCommitted(GitCommitted)
    case gitCompare(GitCompare)
    case ghStatus(GhStatus)
    case ghPr(GhPr)
    case ghPrs(GhPrs)
    case ghPrCreated(GhPrCreated)
    case fsList(FsList)
    case fsRead(FsRead)
    case fsSearch(FsSearch)
    case attachDone(AttachDone)
    case agentDelegations(AgentDelegations)
    case delegationUpdate(DelegationUpdate)
    case queueList(QueueList)
    case queueUpdate(QueueList)
    case checkpointList(CheckpointList)
    case checkpointUpdate(CheckpointUpdate)
    case checkpointPreview(RewindPreview)
    case checkpointRewind(CheckpointRewound)
    case hostList(HostList)
    case hostUpdate(HostUpdate)
    case hostProgress(HostProgress)
    case boatAccount(BoatAccount)
    case boatSignin(BoatSignin)
    case hostAgentLogin(HostAgentLoginLink)
    case hostAgentLoginDone(HostAgentLoginDone)
    case cloudStatus(CloudStatus)
    case cloudLogin(CloudPending)
    case cloudMachines(DaemonCloudMachines)
    case cloudDevices(CloudDevices)
    case designList(DesignList)
    case designGet(DesignGet)
    case designChanged(DesignChanged)
    case designReview(DesignReview)
    case designReviewCancel(DesignReviewCancel)
    case designActivity(DesignActivity)
    /// A message this build doesn't know, from a newer pocketd; ignored.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        switch try decoder.container(keyedBy: TypeKey.self).decode(String.self, forKey: .type) {
        case "hello.ok": self = .helloOk(try HelloOk(from: decoder))
        case "pair.ok": self = .pairOk(try PairOk(from: decoder))
        case "pair.offer": self = .pairOffer(try PairOffer(from: decoder))
        case "pair.done": self = .pairDone(try PairDone(from: decoder))
        case "agent.list": self = .agentList(try AgentList(from: decoder))
        case "agent.update": self = .agentUpdate(try AgentUpdate(from: decoder))
        case "agent.delivery": self = .agentDelivery(try AgentDelivery(from: decoder))
        case "agent.commands": self = .agentCommands(try AgentCommands(from: decoder))
        case "skills.list": self = .skillsList(try SkillsList(from: decoder))
        case "agent.mcp": self = .agentMcp(try AgentMcp(from: decoder))
        case "agent.btw": self = .agentBtw(try AgentBtwAnswer(from: decoder))
        case "agent.suggestion": self = .agentSuggestion(try AgentSuggestion(from: decoder))
        case "agent.handoff.preview": self = .agentHandoffPreview(try AgentHandoffPreview(from: decoder))
        case "agent.remote_control": self = .agentRemoteControl(try AgentRemoteLink(from: decoder))
        case "agent.stream": self = .agentStream(try AgentStream(from: decoder))
        case "agent.timeline": self = .agentTimeline(try AgentTimeline(from: decoder))
        case "permission.request": self = .permissionRequest(try PermissionAsk(from: decoder))
        case "permission.resolved": self = .permissionResolved(try PermissionResolved(from: decoder))
        case "ack":
            let ack = try DesignAck(from: decoder)
            self = ack.isEmpty ? .ack : .designAck(ack)
        case "agent.creating": self = .agentCreating(try AgentCreating(from: decoder))
        case "agent.progress": self = .agentProgress(try LaunchProgress(from: decoder))
        case "agent.created": self = .agentCreated(try AgentCreated(from: decoder))
        case "agent.providers": self = .agentProviders(try AgentProviders(from: decoder))
        case "error": self = .error(try ServerError(from: decoder))
        case "host.changed": self = .hostChanged(try HostChanged(from: decoder))
        case "worktree.names": self = .worktreeNames(try WorktreeNames(from: decoder))
        case "naming.failed": self = .namingFailed(try NamingFailed(from: decoder))
        case "local.list": self = .localList(try LocalList(from: decoder))
        case "bot.list": self = .botList(try BotList(from: decoder))
        case "group.list": self = .groupList(try GroupList(from: decoder))
        case "bot.file": self = .botFile(try BotFile(from: decoder))
        case "bot.skills": self = .botSkills(try BotSkills(from: decoder))
        case "bot.memory": self = .botMemory(try BotMemory(from: decoder))
        case "bot.activity": self = .botActivity(try BotActivity(from: decoder))
        case "bot.timeline": self = .botTimeline(try BotTimeline(from: decoder))
        case "bot.attachment": self = .botAttachment(try BotAttachment(from: decoder))
        case "bot.attachment.done": self = .botAttachmentDone(try BotAttachmentDone(from: decoder))
        case "bot.library": self = .botLibrary(try BotLibrary(from: decoder))
        case "bots.stopped": self = .botsStopped(try BotsStopped(from: decoder))
        case "bot.proof": self = .botProof(try BotProof(from: decoder))
        case "bot.tasks.list": self = .botTasks(try BotTasks(from: decoder))
        case "bot.task.detail": self = .botTaskDetail(try BotTaskDetail(from: decoder))
        case "bot.task.activity": self = .botTaskActivity(try BotTaskActivity(from: decoder))
        case "bot.task.comments": self = .botTaskComments(try BotTaskComments(from: decoder))
        case "bot.task.comment": self = .botTaskComment(try BotTaskComment(from: decoder))
        case "bot.tasks.changed": self = .botTasksChanged(try BotTasksChanged(from: decoder))
        case "bot.notice": self = .botNotice(try BotNotice(from: decoder))
        case "bot.marks": self = .botMarks(try BotMarks(from: decoder))
        case "draft.list": self = .draftList(try DraftList(from: decoder))
        case "template.list": self = .templateList(try TemplateList(from: decoder))
        case "automations": self = .automations(try Automations(from: decoder))
        case "board": self = .board(try Board(from: decoder))
        case "project.list": self = .projectList(try ProjectList(from: decoder))
        case "session.move.list": self = .sessionMoveList(try SessionMoveList(from: decoder))
        case "session.move.update": self = .sessionMoveUpdate(try SessionMoveUpdate(from: decoder))
        case "task.request": self = .taskRequest(try TaskRequest(from: decoder))
        case "host.links.list": self = .hostLinksList(try DirectLinkList(from: decoder))
        case "host.links.configured": self = .hostLinksConfigured(try DirectLinkConfigured(from: decoder))
        case "machine.tasks.list": self = .machineTasksList(try MachineTasksList(from: decoder))
        case "machine.policy.list": self = .machinePolicyList(try MachinePolicyList(from: decoder))
        case "registry.list": self = .registryList(try RegistryList(from: decoder))
        case "terminal.list": self = .terminalList(try TerminalList(from: decoder))
        case "terminal.attached": self = .terminalAttached(try TerminalAttached(from: decoder))
        case "terminal.resized": self = .terminalResized(try TerminalResized(from: decoder))
        case "terminal.exited": self = .terminalExited(try TerminalExited(from: decoder))
        case "terminal.created": self = .terminalCreated(try TerminalCreated(from: decoder))
        case "ports.list": self = .portList(try PortList(from: decoder))
        case "port.stopped": self = .portStopped(try PortStopped(from: decoder))
        case "sim.opened": self = .simOpened(try SimOpened(from: decoder))
        case "worktree.progress": self = .worktreeProgress(try LaunchProgress(from: decoder))
        case "worktree.created": self = .worktreeCreated(try WorktreeCreated(from: decoder))
        case "worktree.inspect": self = .worktreeInspect(try WorktreeInspect(from: decoder))
        case "branch.list": self = .branchList(try BranchList(from: decoder))
        case "account.list": self = .accountList(try AccountList(from: decoder))
        case "git.status": self = .gitStatus(try GitStatus(from: decoder))
        case "git.changed": self = .gitChanged(try GitChanged(from: decoder))
        case "gh.changed": self = .ghChanged(try GhChanged(from: decoder))
        case "git.diff": self = .gitDiff(try GitDiff(from: decoder))
        case "git.log": self = .gitLog(try GitLog(from: decoder))
        case "git.commit": self = .gitCommit(try CommitDetail(from: decoder))
        case "git.committed": self = .gitCommitted(try GitCommitted(from: decoder))
        case "git.compare": self = .gitCompare(try GitCompare(from: decoder))
        case "gh.status": self = .ghStatus(try GhStatus(from: decoder))
        case "gh.pr": self = .ghPr(try GhPr(from: decoder))
        case "gh.prs": self = .ghPrs(try GhPrs(from: decoder))
        case "gh.pr.created": self = .ghPrCreated(try GhPrCreated(from: decoder))
        case "fs.list": self = .fsList(try FsList(from: decoder))
        case "fs.read": self = .fsRead(try FsRead(from: decoder))
        case "fs.search": self = .fsSearch(try FsSearch(from: decoder))
        case "attach.done": self = .attachDone(try AttachDone(from: decoder))
        case "agent.delegations": self = .agentDelegations(try AgentDelegations(from: decoder))
        case "delegation.update": self = .delegationUpdate(try DelegationUpdate(from: decoder))
        case "queue.list": self = .queueList(try QueueList(from: decoder))
        case "queue.update": self = .queueUpdate(try QueueList(from: decoder))
        case "checkpoint.list": self = .checkpointList(try CheckpointList(from: decoder))
        case "checkpoint.update": self = .checkpointUpdate(try CheckpointUpdate(from: decoder))
        case "checkpoint.preview": self = .checkpointPreview(try RewindPreview(from: decoder))
        case "checkpoint.rewind": self = .checkpointRewind(try CheckpointRewound(from: decoder))
        case "host.list": self = .hostList(try HostList(from: decoder))
        case "host.update": self = .hostUpdate(try HostUpdate(from: decoder))
        case "host.progress": self = .hostProgress(try HostProgress(from: decoder))
        case "boat.account": self = .boatAccount(try BoatAccount(from: decoder))
        case "boat.signin": self = .boatSignin(try BoatSignin(from: decoder))
        case "host.agent_login": self = .hostAgentLogin(try HostAgentLoginLink(from: decoder))
        case "host.agent_login.done": self = .hostAgentLoginDone(try HostAgentLoginDone(from: decoder))
        case "cloud.status": self = .cloudStatus(try CloudStatus(from: decoder))
        case "cloud.login": self = .cloudLogin(try CloudPending(from: decoder))
        case "cloud.machines": self = .cloudMachines(try DaemonCloudMachines(from: decoder))
        case "cloud.devices": self = .cloudDevices(try CloudDevices(from: decoder))
        case "design.list": self = .designList(try DesignList(from: decoder))
        case "design.get": self = .designGet(try DesignGet(from: decoder))
        case "design.changed": self = .designChanged(try DesignChanged(from: decoder))
        case "design.review": self = .designReview(try DesignReview(from: decoder))
        case "design.reviewCancel": self = .designReviewCancel(try DesignReviewCancel(from: decoder))
        case "design.activity": self = .designActivity(try DesignActivity(from: decoder))
        case let type: self = .unknown(type)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TypeKey.self)
        try c.encode(type, forKey: .type)
        switch self {
        case .helloOk(let m): try m.encode(to: encoder)
        case .pairOk(let m): try m.encode(to: encoder)
        case .pairOffer(let m): try m.encode(to: encoder)
        case .pairDone(let m): try m.encode(to: encoder)
        case .agentList(let m): try m.encode(to: encoder)
        case .agentUpdate(let m): try m.encode(to: encoder)
        case .agentDelivery(let m): try m.encode(to: encoder)
        case .agentCommands(let m): try m.encode(to: encoder)
        case .skillsList(let m): try m.encode(to: encoder)
        case .agentMcp(let m): try m.encode(to: encoder)
        case .agentBtw(let m): try m.encode(to: encoder)
        case .agentSuggestion(let m): try m.encode(to: encoder)
        case .agentHandoffPreview(let m): try m.encode(to: encoder)
        case .agentRemoteControl(let m): try m.encode(to: encoder)
        case .agentStream(let m): try m.encode(to: encoder)
        case .agentTimeline(let m): try m.encode(to: encoder)
        case .permissionRequest(let m): try m.encode(to: encoder)
        case .permissionResolved(let m): try m.encode(to: encoder)
        case .ack: break
        case .designAck(let m): try m.encode(to: encoder)
        case .agentCreating(let m): try m.encode(to: encoder)
        case .agentProgress(let m): try m.encode(to: encoder)
        case .agentCreated(let m): try m.encode(to: encoder)
        case .agentProviders(let m): try m.encode(to: encoder)
        case .error(let m): try m.encode(to: encoder)
        case .hostChanged(let m): try m.encode(to: encoder)
        case .worktreeNames(let m): try m.encode(to: encoder)
        case .namingFailed(let m): try m.encode(to: encoder)
        case .localList(let m): try m.encode(to: encoder)
        case .botList(let m): try m.encode(to: encoder)
        case .groupList(let m): try m.encode(to: encoder)
        case .botFile(let m): try m.encode(to: encoder)
        case .botSkills(let m): try m.encode(to: encoder)
        case .botMemory(let m): try m.encode(to: encoder)
        case .botActivity(let m): try m.encode(to: encoder)
        case .botTimeline(let m): try m.encode(to: encoder)
        case .botAttachment(let m): try m.encode(to: encoder)
        case .botAttachmentDone(let m): try m.encode(to: encoder)
        case .botLibrary(let m): try m.encode(to: encoder)
        case .botsStopped(let m): try m.encode(to: encoder)
        case .botProof(let m): try m.encode(to: encoder)
        case .botTasks(let m): try m.encode(to: encoder)
        case .botTaskDetail(let m): try m.encode(to: encoder)
        case .botTaskActivity(let m): try m.encode(to: encoder)
        case .botTaskComments(let m): try m.encode(to: encoder)
        case .botTaskComment(let m): try m.encode(to: encoder)
        case .botTasksChanged(let m): try m.encode(to: encoder)
        case .botNotice(let m): try m.encode(to: encoder)
        case .botMarks(let m): try m.encode(to: encoder)
        case .draftList(let m): try m.encode(to: encoder)
        case .templateList(let m): try m.encode(to: encoder)
        case .automations(let m): try m.encode(to: encoder)
        case .board(let m): try m.encode(to: encoder)
        case .projectList(let m): try m.encode(to: encoder)
        case .sessionMoveList(let m): try m.encode(to: encoder)
        case .sessionMoveUpdate(let m): try m.encode(to: encoder)
        case .taskRequest(let m): try m.encode(to: encoder)
        case .hostLinksList(let m): try m.encode(to: encoder)
        case .hostLinksConfigured(let m): try m.encode(to: encoder)
        case .machineTasksList(let m): try m.encode(to: encoder)
        case .machinePolicyList(let m): try m.encode(to: encoder)
        case .registryList(let m): try m.encode(to: encoder)
        case .terminalList(let m): try m.encode(to: encoder)
        case .terminalAttached(let m): try m.encode(to: encoder)
        case .terminalResized(let m): try m.encode(to: encoder)
        case .terminalExited(let m): try m.encode(to: encoder)
        case .terminalCreated(let m): try m.encode(to: encoder)
        case .portList(let m): try m.encode(to: encoder)
        case .portStopped(let m): try m.encode(to: encoder)
        case .simOpened(let m): try m.encode(to: encoder)
        case .worktreeProgress(let m): try m.encode(to: encoder)
        case .worktreeCreated(let m): try m.encode(to: encoder)
        case .worktreeInspect(let m): try m.encode(to: encoder)
        case .branchList(let m): try m.encode(to: encoder)
        case .accountList(let m): try m.encode(to: encoder)
        case .gitStatus(let m): try m.encode(to: encoder)
        case .gitChanged(let m): try m.encode(to: encoder)
        case .ghChanged(let m): try m.encode(to: encoder)
        case .gitDiff(let m): try m.encode(to: encoder)
        case .gitLog(let m): try m.encode(to: encoder)
        case .gitCommit(let m): try m.encode(to: encoder)
        case .gitCommitted(let m): try m.encode(to: encoder)
        case .gitCompare(let m): try m.encode(to: encoder)
        case .ghStatus(let m): try m.encode(to: encoder)
        case .ghPr(let m): try m.encode(to: encoder)
        case .ghPrs(let m): try m.encode(to: encoder)
        case .ghPrCreated(let m): try m.encode(to: encoder)
        case .fsList(let m): try m.encode(to: encoder)
        case .fsRead(let m): try m.encode(to: encoder)
        case .fsSearch(let m): try m.encode(to: encoder)
        case .attachDone(let m): try m.encode(to: encoder)
        case .agentDelegations(let m): try m.encode(to: encoder)
        case .delegationUpdate(let m): try m.encode(to: encoder)
        case .queueList(let m), .queueUpdate(let m): try m.encode(to: encoder)
        case .checkpointList(let m): try m.encode(to: encoder)
        case .checkpointUpdate(let m): try m.encode(to: encoder)
        case .checkpointPreview(let m): try m.encode(to: encoder)
        case .checkpointRewind(let m): try m.encode(to: encoder)
        case .hostList(let m): try m.encode(to: encoder)
        case .hostUpdate(let m): try m.encode(to: encoder)
        case .hostProgress(let m): try m.encode(to: encoder)
        case .boatAccount(let m): try m.encode(to: encoder)
        case .boatSignin(let m): try m.encode(to: encoder)
        case .hostAgentLogin(let m): try m.encode(to: encoder)
        case .hostAgentLoginDone(let m): try m.encode(to: encoder)
        case .cloudStatus(let m): try m.encode(to: encoder)
        case .cloudLogin(let m): try m.encode(to: encoder)
        case .cloudMachines(let m): try m.encode(to: encoder)
        case .cloudDevices(let m): try m.encode(to: encoder)
        case .designList(let m): try m.encode(to: encoder)
        case .designGet(let m): try m.encode(to: encoder)
        case .designChanged(let m): try m.encode(to: encoder)
        case .designReview(let m): try m.encode(to: encoder)
        case .designReviewCancel(let m): try m.encode(to: encoder)
        case .designActivity(let m): try m.encode(to: encoder)
        case .unknown: break
        }
    }

    public var type: String {
        switch self {
        case .helloOk: "hello.ok"
        case .pairOk: "pair.ok"
        case .pairOffer: "pair.offer"
        case .pairDone: "pair.done"
        case .agentList: "agent.list"
        case .agentUpdate: "agent.update"
        case .agentDelivery: "agent.delivery"
        case .agentCommands: "agent.commands"
        case .skillsList: "skills.list"
        case .agentMcp: "agent.mcp"
        case .agentBtw: "agent.btw"
        case .agentSuggestion: "agent.suggestion"
        case .agentHandoffPreview: "agent.handoff.preview"
        case .agentRemoteControl: "agent.remote_control"
        case .agentStream: "agent.stream"
        case .agentTimeline: "agent.timeline"
        case .permissionRequest: "permission.request"
        case .permissionResolved: "permission.resolved"
        case .ack, .designAck: "ack"
        case .agentCreating: "agent.creating"
        case .agentProgress: "agent.progress"
        case .agentCreated: "agent.created"
        case .agentProviders: "agent.providers"
        case .error: "error"
        case .hostChanged: "host.changed"
        case .worktreeNames: "worktree.names"
        case .namingFailed: "naming.failed"
        case .localList: "local.list"
        case .botList: "bot.list"
        case .groupList: "group.list"
        case .botFile: "bot.file"
        case .botSkills: "bot.skills"
        case .botMemory: "bot.memory"
        case .botActivity: "bot.activity"
        case .botTimeline: "bot.timeline"
        case .botAttachment: "bot.attachment"
        case .botAttachmentDone: "bot.attachment.done"
        case .botLibrary: "bot.library"
        case .botsStopped: "bots.stopped"
        case .botProof: "bot.proof"
        case .botTasks: "bot.tasks.list"
        case .botTaskDetail: "bot.task.detail"
        case .botTaskActivity: "bot.task.activity"
        case .botTaskComments: "bot.task.comments"
        case .botTaskComment: "bot.task.comment"
        case .botTasksChanged: "bot.tasks.changed"
        case .botNotice: "bot.notice"
        case .botMarks: "bot.marks"
        case .draftList: "draft.list"
        case .templateList: "template.list"
        case .automations: "automations"
        case .board: "board"
        case .projectList: "project.list"
        case .sessionMoveList: "session.move.list"
        case .sessionMoveUpdate: "session.move.update"
        case .taskRequest: "task.request"
        case .hostLinksList: "host.links.list"
        case .hostLinksConfigured: "host.links.configured"
        case .machineTasksList: "machine.tasks.list"
        case .machinePolicyList: "machine.policy.list"
        case .registryList: "registry.list"
        case .terminalList: "terminal.list"
        case .terminalAttached: "terminal.attached"
        case .terminalResized: "terminal.resized"
        case .terminalExited: "terminal.exited"
        case .terminalCreated: "terminal.created"
        case .portList: "ports.list"
        case .portStopped: "port.stopped"
        case .simOpened: "sim.opened"
        case .worktreeProgress: "worktree.progress"
        case .worktreeCreated: "worktree.created"
        case .worktreeInspect: "worktree.inspect"
        case .branchList: "branch.list"
        case .accountList: "account.list"
        case .gitStatus: "git.status"
        case .gitChanged: "git.changed"
        case .ghChanged: "gh.changed"
        case .gitDiff: "git.diff"
        case .gitLog: "git.log"
        case .gitCommit: "git.commit"
        case .gitCommitted: "git.committed"
        case .gitCompare: "git.compare"
        case .ghStatus: "gh.status"
        case .ghPr: "gh.pr"
        case .ghPrs: "gh.prs"
        case .ghPrCreated: "gh.pr.created"
        case .fsList: "fs.list"
        case .fsRead: "fs.read"
        case .fsSearch: "fs.search"
        case .attachDone: "attach.done"
        case .agentDelegations: "agent.delegations"
        case .delegationUpdate: "delegation.update"
        case .queueList: "queue.list"
        case .queueUpdate: "queue.update"
        case .checkpointList: "checkpoint.list"
        case .checkpointUpdate: "checkpoint.update"
        case .checkpointPreview: "checkpoint.preview"
        case .checkpointRewind: "checkpoint.rewind"
        case .hostList: "host.list"
        case .hostUpdate: "host.update"
        case .hostProgress: "host.progress"
        case .boatAccount: "boat.account"
        case .boatSignin: "boat.signin"
        case .hostAgentLogin: "host.agent_login"
        case .hostAgentLoginDone: "host.agent_login.done"
        case .cloudStatus: "cloud.status"
        case .cloudLogin: "cloud.login"
        case .cloudMachines: "cloud.machines"
        case .cloudDevices: "cloud.devices"
        case .designList: "design.list"
        case .designGet: "design.get"
        case .designChanged: "design.changed"
        case .designReview: "design.review"
        case .designReviewCancel: "design.reviewCancel"
        case .designActivity: "design.activity"
        case .unknown(let type): type
        }
    }
}
