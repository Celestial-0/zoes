/// Everything the phone sends, keyed by `type`. Payloads hold neither `type` nor `id`; `ClientFrame` carries the id.
public enum ClientMessage: Codable, Hashable, Sendable {
    case hello(ClientMessage.Hello)
    case pair(ClientMessage.Pair)
    case agentList
    case pairBegin
    case agentPrompt(ClientMessage.AgentText)
    case agentHandoffPreview(ClientMessage.HandoffPreview)
    case agentHandoff(ClientMessage.Handoff)
    case agentInterrupt(ClientMessage.AgentRef)
    case agentSendNow(ClientMessage.AgentRef)
    case agentCompact(ClientMessage.AgentRef)
    case agentClose(ClientMessage.AgentRef)
    case agentRetitle(ClientMessage.AgentRef)
    case agentCommands(ClientMessage.AgentRef)
    case skillsList(ClientMessage.SkillsList)
    case agentMcp(ClientMessage.AgentMcp)
    case agentBtw(ClientMessage.AgentText)
    case agentSuggest(ClientMessage.AgentRef)
    case agentRemoteControl(ClientMessage.AgentRemoteControl)
    case agentSettings(ClientMessage.AgentSettings)
    case agentPin(ClientMessage.AgentPin)
    case agentRename(ClientMessage.AgentRename)
    case agentView(ClientMessage.AgentView)
    case agentSeen(ClientMessage.AgentIds)
    case agentTimeline(ClientMessage.AgentTimeline)
    case permissionResolve(ClientMessage.PermissionResolve)
    case sessionMove(SessionMoveStart)
    case sessionMoveList
    case sessionMoveNow(SessionMoveID)
    case sessionMoveCancel(SessionMoveID)
    case sessionMoveRetry(SessionMoveID)
    case sessionMoveDelete(SessionMoveDelete)
    case machinePolicyList
    case machinePolicySet(MachinePolicySet)
    case taskBridge(TaskBridge)
    case taskResult(TaskReply)
    case hostLinksList
    case hostLinksSet(DirectLinkSet)
    case hostLinksConfigure(DirectLinkConfigure)
    case machineTasksList
    case machineTasksSet(MachineTasksSet)
    case projectList
    case agentCreate(ClientMessage.AgentCreate)
    case agentProviders(ClientMessage.AgentProviders = .init())
    case configSet(ClientMessage.ConfigSet)
    case worktreeRename(ClientMessage.WorktreeRename)
    case localCreate(ClientMessage.LocalCreate)
    case localRename(ClientMessage.LocalRename)
    case localDelete(ClientMessage.LocalRef)
    case automationSave(ClientMessage.AutomationSave)
    case automationEnable(ClientMessage.AutomationEnable)
    case automationDelete(ClientMessage.AutomationRef)
    case automationRun(ClientMessage.AutomationRef)
    case boardSave(ClientMessage.BoardSave)
    case boardDelete(ClientMessage.TicketRef)
    case boardStart(ClientMessage.TicketRef)
    case boardClose(ClientMessage.TicketRef)
    case boardReopen(ClientMessage.TicketRef)
    case boardMove(ClientMessage.BoardMove)
    case boardLimit(ClientMessage.BoardLimit)
    case terminalList
    case terminalAttach(ClientMessage.TerminalRef)
    case terminalDetach(ClientMessage.TerminalRef)
    case terminalInput(ClientMessage.TerminalInput)
    case terminalResize(ClientMessage.TerminalResize)
    case terminalCreate(ClientMessage.TerminalCreate)
    case terminalClose(ClientMessage.TerminalRef)
    case portsList
    case portStop(ClientMessage.PortStop)
    case simOpen
    case worktreeCreate(ClientMessage.WorktreeCreate)
    case projectAdd(ClientMessage.ProjectAdd)
    case projectRemove(ClientMessage.ProjectPath)
    case projectSet(ClientMessage.ProjectSet)
    case worktreeTrack(ClientMessage.WorktreeTrack)
    case settingsShared(ClientMessage.SettingsShared)
    case worktreeDelete(ClientMessage.WorktreeDelete)
    case worktreeInspect(ClientMessage.ProjectPath)
    case branchList(ClientMessage.TreeRef)
    case accountList(ClientMessage.AccountList)
    case agentAccount(ClientMessage.AgentAccount)
    case gitStatus(ClientMessage.GitStatus)
    case gitWatch(ClientMessage.GitWatch)
    case gitDiff(ClientMessage.GitDiff)
    case gitLog(ClientMessage.GitLog)
    case gitCommit(ClientMessage.GitCommit)
    case gitStage(ClientMessage.GitStage)
    case gitDiscard(ClientMessage.GitDiscard)
    case gitCommitCreate(ClientMessage.GitCommitCreate)
    case gitPush(ClientMessage.GitPush)
    case gitPull(ClientMessage.TreeRef)
    case gitCompare(ClientMessage.GitCompare)
    case ghStatus(ClientMessage.GhStatus)
    case ghPr(ClientMessage.TreeRef)
    case ghPrs(ClientMessage.GhPrs)
    case ghPrCreate(ClientMessage.GhPrCreate)
    case ghPrMerge(ClientMessage.GhPrMerge)
    case ghPrReady(ClientMessage.GhPrReady)
    case ghThreadReply(ClientMessage.GhThreadReply)
    case ghThreadResolve(ClientMessage.GhThreadResolve)
    case fsList(ClientMessage.FsList)
    case fsRead(ClientMessage.FsRead)
    case fsSearch(ClientMessage.FsSearch)
    case attachPut(ClientMessage.AttachPut)
    case pushRegister(ClientMessage.PushRegister)
    case pushActivity(ClientMessage.PushActivity)
    case pushPrefs(ClientMessage.PushPrefsUpdate)
    case pushUnregister
    case pushTest
    case cloudToken(ClientMessage.CloudToken)
    case agentDelegations(ClientMessage.AgentRef)
    case queueList(ClientMessage.AgentRef)
    case queueCancel(ClientMessage.QueueEntryRef)
    case queueSendNow(ClientMessage.QueueEntryRef)
    case queueEdit(ClientMessage.QueueEdit)
    case queueReorder(ClientMessage.QueueReorder)
    case checkpointList(ClientMessage.AgentRef)
    case checkpointPreview(ClientMessage.CheckpointItem)
    case checkpointRewind(ClientMessage.CheckpointRewind)
    case hostList
    case hostAdd(ClientMessage.HostAdd)
    case hostEdit(ClientMessage.HostEdit)
    case hostRemove(ClientMessage.HostRemove)
    case hostRetry(ClientMessage.HostRef)
    case hostInstall(ClientMessage.HostInstall)
    case hostSignIn(ClientMessage.HostSignIn)
    case botCreate(ClientMessage.BotCreate)
    case botUpdate(ClientMessage.BotUpdate)
    case botDelete(ClientMessage.BotRef)
    case botOpen(ClientMessage.BotRef)
    case botKickoffRetry(ClientMessage.BotRef)
    case botFileRead(ClientMessage.BotFileRef)
    case botFileWrite(ClientMessage.BotFileWrite)
    case botSkillApprove(ClientMessage.SkillApprove)
    case botSkillReject(ClientMessage.SkillRef)
    case groupCreate(ClientMessage.GroupCreate)
    case groupUpdate(ClientMessage.GroupUpdate)
    case groupDelete(ClientMessage.GroupRef)
    case groupMove(ClientMessage.GroupMove)
    case draftAccept(ClientMessage.DraftAccept)
    case draftDismiss(ClientMessage.DraftRef)
    case templateList
    case templateSave(ClientMessage.TemplateSave)
    case templateDelete(ClientMessage.TemplateRef)
    case botConnectorSet(ClientMessage.ConnectorSet)
    case botConnectorDelete(ClientMessage.ConnectorRef)
    case botMemory(ClientMessage.BotRef)
    case botMemorySet(ClientMessage.MemorySet)
    case botMemorySuggest(ClientMessage.MemorySuggest)
    case botMemoryUndo(ClientMessage.MemoryUndo)
    case botActivity(ClientMessage.BotRef)
    case botSuggestionDismiss(ClientMessage.SuggestionDismiss)
    case botTimeline(ClientMessage.BotTimelinePage)
    case botRead(ClientMessage.BotRead)
    case botAttachment(ClientMessage.BotAttachmentRead)
    case botReact(ClientMessage.BotReact)
    case botPin(ClientMessage.BotPin)
    case botLibrary(ClientMessage.BotLibraryPage)
    case botAttachmentPut(ClientMessage.BotAttachmentPut)
    case botStop(ClientMessage.BotRef)
    case botsStop
    case botThread(ClientMessage.BotThread)
    case botWorkerStop(ClientMessage.WorkerRef)
    case botProof(ClientMessage.WorkerRef)
    case botTasksList(ClientMessage.BotTasksList)
    case botTaskDetail(ClientMessage.WorkerRef)
    case botTaskActivity(ClientMessage.TaskPage)
    case botTaskComments(ClientMessage.TaskPage)
    case botTaskComment(ClientMessage.BotTaskComment)
    case botGoalClose(ClientMessage.GoalRef)
    case botTicketHand(ClientMessage.TicketHand)
    case hostWake(ClientMessage.HostRef)
    case hostSleep(ClientMessage.HostRef)
    case boatStatus
    case boatSignin
    case boatSigninCancel
    case boatDisconnect
    case boatCreate(ClientMessage.BoatCreate)
    case hostAgentLogin(ClientMessage.HostAgentLogin)
    case hostAgentLoginCancel(ClientMessage.HostRef)
    case cloudStatus
    case cloudLogin(ClientMessage.CloudLogin)
    case cloudCancel
    case cloudLogout
    case cloudMachines
    case cloudRoute(ClientMessage.CloudRouteSet)
    case cloudDeleteAccount
    case cloudDevices
    case cloudRevoke(ClientMessage.CloudRevoke)
    case designList(ClientMessage.DesignList)
    case designGet(ClientMessage.DesignRef)
    case designImport(ClientMessage.DesignImport)
    case designSave(ClientMessage.DesignSave)
    case designFolderCreate(ClientMessage.DesignFolderCreate)
    case designFolderRename(ClientMessage.DesignFolderRename)
    case designFolderDelete(ClientMessage.DesignFolderDelete)
    case designMove(ClientMessage.DesignMove)
    case designBind(ClientMessage.DesignBind)
    case designReviewResult(ClientMessage.DesignReviewResult)

    public init(from decoder: any Decoder) throws {
        switch try decoder.container(keyedBy: TypeKey.self).decode(String.self, forKey: .type) {
        case "hello": self = .hello(try ClientMessage.Hello(from: decoder))
        case "pair": self = .pair(try ClientMessage.Pair(from: decoder))
        case "agent.list": self = .agentList
        case "pair.begin": self = .pairBegin
        case "agent.prompt": self = .agentPrompt(try ClientMessage.AgentText(from: decoder))
        case "agent.handoff.preview": self = .agentHandoffPreview(try ClientMessage.HandoffPreview(from: decoder))
        case "agent.handoff": self = .agentHandoff(try ClientMessage.Handoff(from: decoder))
        case "agent.interrupt": self = .agentInterrupt(try ClientMessage.AgentRef(from: decoder))
        case "agent.send_now": self = .agentSendNow(try ClientMessage.AgentRef(from: decoder))
        case "agent.compact": self = .agentCompact(try ClientMessage.AgentRef(from: decoder))
        case "agent.close": self = .agentClose(try ClientMessage.AgentRef(from: decoder))
        case "agent.retitle": self = .agentRetitle(try ClientMessage.AgentRef(from: decoder))
        case "agent.commands": self = .agentCommands(try ClientMessage.AgentRef(from: decoder))
        case "skills.list": self = .skillsList(try ClientMessage.SkillsList(from: decoder))
        case "agent.mcp": self = .agentMcp(try ClientMessage.AgentMcp(from: decoder))
        case "agent.btw": self = .agentBtw(try ClientMessage.AgentText(from: decoder))
        case "agent.suggest": self = .agentSuggest(try ClientMessage.AgentRef(from: decoder))
        case "agent.remote_control": self = .agentRemoteControl(try ClientMessage.AgentRemoteControl(from: decoder))
        case "agent.settings": self = .agentSettings(try ClientMessage.AgentSettings(from: decoder))
        case "agent.pin": self = .agentPin(try ClientMessage.AgentPin(from: decoder))
        case "agent.rename": self = .agentRename(try ClientMessage.AgentRename(from: decoder))
        case "agent.view": self = .agentView(try ClientMessage.AgentView(from: decoder))
        case "agent.seen": self = .agentSeen(try ClientMessage.AgentIds(from: decoder))
        case "agent.timeline": self = .agentTimeline(try ClientMessage.AgentTimeline(from: decoder))
        case "permission.resolve": self = .permissionResolve(try ClientMessage.PermissionResolve(from: decoder))
        case "session.move": self = .sessionMove(try SessionMoveStart(from: decoder))
        case "session.move.list": self = .sessionMoveList
        case "session.move.now": self = .sessionMoveNow(try SessionMoveID(from: decoder))
        case "session.move.cancel": self = .sessionMoveCancel(try SessionMoveID(from: decoder))
        case "session.move.retry": self = .sessionMoveRetry(try SessionMoveID(from: decoder))
        case "session.move.delete": self = .sessionMoveDelete(try SessionMoveDelete(from: decoder))
        case "task.bridge": self = .taskBridge(try TaskBridge(from: decoder))
        case "task.result": self = .taskResult(try TaskReply(from: decoder))
        case "host.links.list": self = .hostLinksList
        case "host.links.set": self = .hostLinksSet(try DirectLinkSet(from: decoder))
        case "host.links.configure": self = .hostLinksConfigure(try DirectLinkConfigure(from: decoder))
        case "machine.tasks.list": self = .machineTasksList
    case "machine.tasks.set": self = .machineTasksSet(try MachineTasksSet(from: decoder))
        case "machine.policy.list": self = .machinePolicyList
        case "machine.policy.set": self = .machinePolicySet(try MachinePolicySet(from: decoder))
        case "project.list": self = .projectList
        case "agent.create": self = .agentCreate(try ClientMessage.AgentCreate(from: decoder))
        case "agent.providers": self = .agentProviders(try ClientMessage.AgentProviders(from: decoder))
        case "config.set": self = .configSet(try ClientMessage.ConfigSet(from: decoder))
        case "worktree.rename": self = .worktreeRename(try ClientMessage.WorktreeRename(from: decoder))
        case "local.create": self = .localCreate(try ClientMessage.LocalCreate(from: decoder))
        case "local.rename": self = .localRename(try ClientMessage.LocalRename(from: decoder))
        case "local.delete": self = .localDelete(try ClientMessage.LocalRef(from: decoder))
        case "automation.save": self = .automationSave(try ClientMessage.AutomationSave(from: decoder))
        case "automation.enable": self = .automationEnable(try ClientMessage.AutomationEnable(from: decoder))
        case "automation.delete": self = .automationDelete(try ClientMessage.AutomationRef(from: decoder))
        case "automation.run": self = .automationRun(try ClientMessage.AutomationRef(from: decoder))
        case "board.save": self = .boardSave(try ClientMessage.BoardSave(from: decoder))
        case "board.delete": self = .boardDelete(try ClientMessage.TicketRef(from: decoder))
        case "board.start": self = .boardStart(try ClientMessage.TicketRef(from: decoder))
        case "board.close": self = .boardClose(try ClientMessage.TicketRef(from: decoder))
        case "board.reopen": self = .boardReopen(try ClientMessage.TicketRef(from: decoder))
        case "board.move": self = .boardMove(try ClientMessage.BoardMove(from: decoder))
        case "board.limit": self = .boardLimit(try ClientMessage.BoardLimit(from: decoder))
        case "terminal.list": self = .terminalList
        case "terminal.attach": self = .terminalAttach(try ClientMessage.TerminalRef(from: decoder))
        case "terminal.detach": self = .terminalDetach(try ClientMessage.TerminalRef(from: decoder))
        case "terminal.input": self = .terminalInput(try ClientMessage.TerminalInput(from: decoder))
        case "terminal.resize": self = .terminalResize(try ClientMessage.TerminalResize(from: decoder))
        case "terminal.create": self = .terminalCreate(try ClientMessage.TerminalCreate(from: decoder))
        case "terminal.close": self = .terminalClose(try ClientMessage.TerminalRef(from: decoder))
        case "ports.list": self = .portsList
        case "port.stop": self = .portStop(try ClientMessage.PortStop(from: decoder))
        case "sim.open": self = .simOpen
        case "worktree.create": self = .worktreeCreate(try ClientMessage.WorktreeCreate(from: decoder))
        case "project.add": self = .projectAdd(try ClientMessage.ProjectAdd(from: decoder))
        case "project.remove": self = .projectRemove(try ClientMessage.ProjectPath(from: decoder))
        case "project.set": self = .projectSet(try ClientMessage.ProjectSet(from: decoder))
        case "worktree.track": self = .worktreeTrack(try ClientMessage.WorktreeTrack(from: decoder))
        case "settings.shared": self = .settingsShared(try ClientMessage.SettingsShared(from: decoder))
        case "worktree.delete": self = .worktreeDelete(try ClientMessage.WorktreeDelete(from: decoder))
        case "worktree.inspect": self = .worktreeInspect(try ClientMessage.ProjectPath(from: decoder))
        case "branch.list": self = .branchList(try ClientMessage.TreeRef(from: decoder))
        case "account.list": self = .accountList(try ClientMessage.AccountList(from: decoder))
        case "agent.account": self = .agentAccount(try ClientMessage.AgentAccount(from: decoder))
        case "git.status": self = .gitStatus(try ClientMessage.GitStatus(from: decoder))
        case "git.watch": self = .gitWatch(try ClientMessage.GitWatch(from: decoder))
        case "git.diff": self = .gitDiff(try ClientMessage.GitDiff(from: decoder))
        case "git.log": self = .gitLog(try ClientMessage.GitLog(from: decoder))
        case "git.commit": self = .gitCommit(try ClientMessage.GitCommit(from: decoder))
        case "git.stage": self = .gitStage(try ClientMessage.GitStage(from: decoder))
        case "git.discard": self = .gitDiscard(try ClientMessage.GitDiscard(from: decoder))
        case "git.commit.create": self = .gitCommitCreate(try ClientMessage.GitCommitCreate(from: decoder))
        case "git.push": self = .gitPush(try ClientMessage.GitPush(from: decoder))
        case "git.pull": self = .gitPull(try ClientMessage.TreeRef(from: decoder))
        case "git.compare": self = .gitCompare(try ClientMessage.GitCompare(from: decoder))
        case "gh.status": self = .ghStatus(try ClientMessage.GhStatus(from: decoder))
        case "gh.pr": self = .ghPr(try ClientMessage.TreeRef(from: decoder))
        case "gh.prs": self = .ghPrs(try ClientMessage.GhPrs(from: decoder))
        case "gh.pr.create": self = .ghPrCreate(try ClientMessage.GhPrCreate(from: decoder))
        case "gh.pr.merge": self = .ghPrMerge(try ClientMessage.GhPrMerge(from: decoder))
        case "gh.pr.ready": self = .ghPrReady(try ClientMessage.GhPrReady(from: decoder))
        case "gh.thread.reply": self = .ghThreadReply(try ClientMessage.GhThreadReply(from: decoder))
        case "gh.thread.resolve": self = .ghThreadResolve(try ClientMessage.GhThreadResolve(from: decoder))
        case "fs.list": self = .fsList(try ClientMessage.FsList(from: decoder))
        case "fs.read": self = .fsRead(try ClientMessage.FsRead(from: decoder))
        case "fs.search": self = .fsSearch(try ClientMessage.FsSearch(from: decoder))
        case "attach.put": self = .attachPut(try ClientMessage.AttachPut(from: decoder))
        case "push.register": self = .pushRegister(try ClientMessage.PushRegister(from: decoder))
        case "push.activity": self = .pushActivity(try ClientMessage.PushActivity(from: decoder))
        case "push.prefs": self = .pushPrefs(try ClientMessage.PushPrefsUpdate(from: decoder))
        case "push.unregister": self = .pushUnregister
        case "push.test": self = .pushTest
        case "cloud.token": self = .cloudToken(try ClientMessage.CloudToken(from: decoder))
        case "agent.delegations": self = .agentDelegations(try ClientMessage.AgentRef(from: decoder))
        case "queue.list": self = .queueList(try ClientMessage.AgentRef(from: decoder))
        case "queue.cancel": self = .queueCancel(try ClientMessage.QueueEntryRef(from: decoder))
        case "queue.send_now": self = .queueSendNow(try ClientMessage.QueueEntryRef(from: decoder))
        case "queue.edit": self = .queueEdit(try ClientMessage.QueueEdit(from: decoder))
        case "queue.reorder": self = .queueReorder(try ClientMessage.QueueReorder(from: decoder))
        case "checkpoint.list": self = .checkpointList(try ClientMessage.AgentRef(from: decoder))
        case "checkpoint.preview": self = .checkpointPreview(try ClientMessage.CheckpointItem(from: decoder))
        case "checkpoint.rewind": self = .checkpointRewind(try ClientMessage.CheckpointRewind(from: decoder))
        case "host.list": self = .hostList
        case "host.add": self = .hostAdd(try ClientMessage.HostAdd(from: decoder))
        case "host.edit": self = .hostEdit(try ClientMessage.HostEdit(from: decoder))
        case "host.remove": self = .hostRemove(try ClientMessage.HostRemove(from: decoder))
        case "host.retry": self = .hostRetry(try ClientMessage.HostRef(from: decoder))
        case "host.install": self = .hostInstall(try ClientMessage.HostInstall(from: decoder))
        case "host.sign_in": self = .hostSignIn(try ClientMessage.HostSignIn(from: decoder))
        case "bot.create": self = .botCreate(try ClientMessage.BotCreate(from: decoder))
        case "bot.update": self = .botUpdate(try ClientMessage.BotUpdate(from: decoder))
        case "bot.delete": self = .botDelete(try ClientMessage.BotRef(from: decoder))
        case "bot.open": self = .botOpen(try ClientMessage.BotRef(from: decoder))
        case "bot.kickoff.retry": self = .botKickoffRetry(try ClientMessage.BotRef(from: decoder))
        case "bot.file.read": self = .botFileRead(try ClientMessage.BotFileRef(from: decoder))
        case "bot.file.write": self = .botFileWrite(try ClientMessage.BotFileWrite(from: decoder))
        case "bot.skill.approve": self = .botSkillApprove(try ClientMessage.SkillApprove(from: decoder))
        case "bot.skill.reject": self = .botSkillReject(try ClientMessage.SkillRef(from: decoder))
        case "group.create": self = .groupCreate(try ClientMessage.GroupCreate(from: decoder))
        case "group.update": self = .groupUpdate(try ClientMessage.GroupUpdate(from: decoder))
        case "group.delete": self = .groupDelete(try ClientMessage.GroupRef(from: decoder))
        case "group.move": self = .groupMove(try ClientMessage.GroupMove(from: decoder))
        case "draft.accept": self = .draftAccept(try ClientMessage.DraftAccept(from: decoder))
        case "draft.dismiss": self = .draftDismiss(try ClientMessage.DraftRef(from: decoder))
        case "template.list": self = .templateList
        case "template.save": self = .templateSave(try ClientMessage.TemplateSave(from: decoder))
        case "template.delete": self = .templateDelete(try ClientMessage.TemplateRef(from: decoder))
        case "bot.connector.set": self = .botConnectorSet(try ClientMessage.ConnectorSet(from: decoder))
        case "bot.connector.delete": self = .botConnectorDelete(try ClientMessage.ConnectorRef(from: decoder))
        case "bot.memory": self = .botMemory(try ClientMessage.BotRef(from: decoder))
        case "bot.memory.set": self = .botMemorySet(try ClientMessage.MemorySet(from: decoder))
        case "bot.memory.suggest": self = .botMemorySuggest(try ClientMessage.MemorySuggest(from: decoder))
        case "bot.memory.undo": self = .botMemoryUndo(try ClientMessage.MemoryUndo(from: decoder))
        case "bot.activity": self = .botActivity(try ClientMessage.BotRef(from: decoder))
        case "bot.suggestion.dismiss": self = .botSuggestionDismiss(try ClientMessage.SuggestionDismiss(from: decoder))
        case "bot.timeline": self = .botTimeline(try ClientMessage.BotTimelinePage(from: decoder))
        case "bot.read": self = .botRead(try ClientMessage.BotRead(from: decoder))
        case "bot.attachment": self = .botAttachment(try ClientMessage.BotAttachmentRead(from: decoder))
        case "bot.react": self = .botReact(try ClientMessage.BotReact(from: decoder))
        case "bot.pin": self = .botPin(try ClientMessage.BotPin(from: decoder))
        case "bot.library": self = .botLibrary(try ClientMessage.BotLibraryPage(from: decoder))
        case "bot.attachment.put": self = .botAttachmentPut(try ClientMessage.BotAttachmentPut(from: decoder))
        case "bot.stop": self = .botStop(try ClientMessage.BotRef(from: decoder))
        case "bots.stop": self = .botsStop
        case "bot.thread": self = .botThread(try ClientMessage.BotThread(from: decoder))
        case "bot.worker.stop": self = .botWorkerStop(try ClientMessage.WorkerRef(from: decoder))
        case "bot.proof": self = .botProof(try ClientMessage.WorkerRef(from: decoder))
        case "bot.tasks.list": self = .botTasksList(try ClientMessage.BotTasksList(from: decoder))
        case "bot.task.detail": self = .botTaskDetail(try ClientMessage.WorkerRef(from: decoder))
        case "bot.task.activity": self = .botTaskActivity(try ClientMessage.TaskPage(from: decoder))
        case "bot.task.comments": self = .botTaskComments(try ClientMessage.TaskPage(from: decoder))
        case "bot.task.comment": self = .botTaskComment(try ClientMessage.BotTaskComment(from: decoder))
        case "bot.goal.close": self = .botGoalClose(try ClientMessage.GoalRef(from: decoder))
        case "bot.ticket.hand": self = .botTicketHand(try ClientMessage.TicketHand(from: decoder))
        case "host.wake": self = .hostWake(try ClientMessage.HostRef(from: decoder))
        case "host.sleep": self = .hostSleep(try ClientMessage.HostRef(from: decoder))
        case "boat.status": self = .boatStatus
        case "boat.signin": self = .boatSignin
        case "boat.signin.cancel": self = .boatSigninCancel
        case "boat.disconnect": self = .boatDisconnect
        case "boat.create": self = .boatCreate(try ClientMessage.BoatCreate(from: decoder))
        case "host.agent_login": self = .hostAgentLogin(try ClientMessage.HostAgentLogin(from: decoder))
        case "host.agent_login.cancel": self = .hostAgentLoginCancel(try ClientMessage.HostRef(from: decoder))
        case "cloud.status": self = .cloudStatus
        case "cloud.login": self = .cloudLogin(try ClientMessage.CloudLogin(from: decoder))
        case "cloud.cancel": self = .cloudCancel
        case "cloud.logout": self = .cloudLogout
        case "cloud.machines": self = .cloudMachines
        case "cloud.route": self = .cloudRoute(try ClientMessage.CloudRouteSet(from: decoder))
        case "cloud.deleteAccount": self = .cloudDeleteAccount
        case "cloud.devices": self = .cloudDevices
        case "cloud.revoke": self = .cloudRevoke(try ClientMessage.CloudRevoke(from: decoder))
        case "design.list": self = .designList(try ClientMessage.DesignList(from: decoder))
        case "design.get": self = .designGet(try ClientMessage.DesignRef(from: decoder))
        case "design.import": self = .designImport(try ClientMessage.DesignImport(from: decoder))
        case "design.save": self = .designSave(try ClientMessage.DesignSave(from: decoder))
        case "design.folder.create": self = .designFolderCreate(try ClientMessage.DesignFolderCreate(from: decoder))
        case "design.folder.rename": self = .designFolderRename(try ClientMessage.DesignFolderRename(from: decoder))
        case "design.folder.delete": self = .designFolderDelete(try ClientMessage.DesignFolderDelete(from: decoder))
        case "design.move": self = .designMove(try ClientMessage.DesignMove(from: decoder))
        case "design.bind": self = .designBind(try ClientMessage.DesignBind(from: decoder))
        case "design.reviewResult": self = .designReviewResult(try ClientMessage.DesignReviewResult(from: decoder))
        case let type: throw malformed(decoder, "unknown message type \(type)")
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TypeKey.self)
        try c.encode(type, forKey: .type)
        switch self {
        case .hello(let m): try m.encode(to: encoder)
        case .pair(let m): try m.encode(to: encoder)
        case .agentList: break
        case .pairBegin: break
        case .agentPrompt(let m): try m.encode(to: encoder)
        case .agentHandoffPreview(let m): try m.encode(to: encoder)
        case .agentHandoff(let m): try m.encode(to: encoder)
        case .agentInterrupt(let m): try m.encode(to: encoder)
        case .agentSendNow(let m): try m.encode(to: encoder)
        case .agentCompact(let m): try m.encode(to: encoder)
        case .agentClose(let m): try m.encode(to: encoder)
        case .agentRetitle(let m): try m.encode(to: encoder)
        case .agentCommands(let m): try m.encode(to: encoder)
        case .skillsList(let m): try m.encode(to: encoder)
        case .agentMcp(let m): try m.encode(to: encoder)
        case .agentBtw(let m): try m.encode(to: encoder)
        case .agentSuggest(let m): try m.encode(to: encoder)
        case .agentRemoteControl(let m): try m.encode(to: encoder)
        case .agentSettings(let m): try m.encode(to: encoder)
        case .agentPin(let m): try m.encode(to: encoder)
        case .agentRename(let m): try m.encode(to: encoder)
        case .agentView(let m): try m.encode(to: encoder)
        case .agentSeen(let m): try m.encode(to: encoder)
        case .agentTimeline(let m): try m.encode(to: encoder)
        case .permissionResolve(let m): try m.encode(to: encoder)
        case .sessionMove(let m): try m.encode(to: encoder)
        case .sessionMoveList: break
        case .sessionMoveNow(let m): try m.encode(to: encoder)
        case .sessionMoveCancel(let m): try m.encode(to: encoder)
        case .sessionMoveRetry(let m): try m.encode(to: encoder)
        case .sessionMoveDelete(let m): try m.encode(to: encoder)
        case .hostLinksList: break
        case .hostLinksSet(let m): try m.encode(to: encoder)
        case .hostLinksConfigure(let m): try m.encode(to: encoder)
        case .machineTasksList, .machinePolicyList: break
        case .taskBridge(let m): try m.encode(to: encoder)
        case .taskResult(let m): try m.encode(to: encoder)
        case .machineTasksSet(let m): try m.encode(to: encoder)
        case .machinePolicySet(let m): try m.encode(to: encoder)
        case .projectList: break
        case .agentCreate(let m): try m.encode(to: encoder)
        case .agentProviders(let m): try m.encode(to: encoder)
        case .configSet(let m): try m.encode(to: encoder)
        case .worktreeRename(let m): try m.encode(to: encoder)
        case .localCreate(let m): try m.encode(to: encoder)
        case .localRename(let m): try m.encode(to: encoder)
        case .localDelete(let m): try m.encode(to: encoder)
        case .automationSave(let m): try m.encode(to: encoder)
        case .automationEnable(let m): try m.encode(to: encoder)
        case .automationDelete(let m): try m.encode(to: encoder)
        case .automationRun(let m): try m.encode(to: encoder)
        case .boardSave(let m): try m.encode(to: encoder)
        case .boardDelete(let m): try m.encode(to: encoder)
        case .boardStart(let m): try m.encode(to: encoder)
        case .boardClose(let m): try m.encode(to: encoder)
        case .boardReopen(let m): try m.encode(to: encoder)
        case .boardMove(let m): try m.encode(to: encoder)
        case .boardLimit(let m): try m.encode(to: encoder)
        case .terminalList: break
        case .portsList, .simOpen: break
        case .portStop(let m): try m.encode(to: encoder)
        case .terminalAttach(let m): try m.encode(to: encoder)
        case .terminalDetach(let m): try m.encode(to: encoder)
        case .terminalInput(let m): try m.encode(to: encoder)
        case .terminalResize(let m): try m.encode(to: encoder)
        case .terminalCreate(let m): try m.encode(to: encoder)
        case .terminalClose(let m): try m.encode(to: encoder)
        case .worktreeCreate(let m): try m.encode(to: encoder)
        case .projectAdd(let m): try m.encode(to: encoder)
        case .projectRemove(let m): try m.encode(to: encoder)
        case .projectSet(let m): try m.encode(to: encoder)
        case .worktreeTrack(let m): try m.encode(to: encoder)
        case .settingsShared(let m): try m.encode(to: encoder)
        case .worktreeDelete(let m): try m.encode(to: encoder)
        case .worktreeInspect(let m): try m.encode(to: encoder)
        case .branchList(let m): try m.encode(to: encoder)
        case .accountList(let m): try m.encode(to: encoder)
        case .agentAccount(let m): try m.encode(to: encoder)
        case .gitStatus(let m): try m.encode(to: encoder)
        case .gitWatch(let m): try m.encode(to: encoder)
        case .gitDiff(let m): try m.encode(to: encoder)
        case .gitLog(let m): try m.encode(to: encoder)
        case .gitCommit(let m): try m.encode(to: encoder)
        case .gitStage(let m): try m.encode(to: encoder)
        case .gitDiscard(let m): try m.encode(to: encoder)
        case .gitCommitCreate(let m): try m.encode(to: encoder)
        case .gitPush(let m): try m.encode(to: encoder)
        case .gitPull(let m): try m.encode(to: encoder)
        case .gitCompare(let m): try m.encode(to: encoder)
        case .ghStatus(let m): try m.encode(to: encoder)
        case .ghPr(let m): try m.encode(to: encoder)
        case .ghPrs(let m): try m.encode(to: encoder)
        case .ghPrCreate(let m): try m.encode(to: encoder)
        case .ghPrMerge(let m): try m.encode(to: encoder)
        case .ghPrReady(let m): try m.encode(to: encoder)
        case .ghThreadReply(let m): try m.encode(to: encoder)
        case .ghThreadResolve(let m): try m.encode(to: encoder)
        case .fsList(let m): try m.encode(to: encoder)
        case .fsRead(let m): try m.encode(to: encoder)
        case .fsSearch(let m): try m.encode(to: encoder)
        case .attachPut(let m): try m.encode(to: encoder)
        case .pushRegister(let m): try m.encode(to: encoder)
        case .pushActivity(let m): try m.encode(to: encoder)
        case .pushPrefs(let m): try m.encode(to: encoder)
        case .pushUnregister: break
        case .pushTest: break
        case .cloudToken(let m): try m.encode(to: encoder)
        case .agentDelegations(let m), .queueList(let m), .checkpointList(let m): try m.encode(to: encoder)
        case .queueCancel(let m), .queueSendNow(let m): try m.encode(to: encoder)
        case .queueEdit(let m): try m.encode(to: encoder)
        case .queueReorder(let m): try m.encode(to: encoder)
        case .checkpointPreview(let m): try m.encode(to: encoder)
        case .checkpointRewind(let m): try m.encode(to: encoder)
        case .hostList: break
        case .hostAdd(let m): try m.encode(to: encoder)
        case .hostEdit(let m): try m.encode(to: encoder)
        case .hostRemove(let m): try m.encode(to: encoder)
        case .hostRetry(let m): try m.encode(to: encoder)
        case .hostInstall(let m): try m.encode(to: encoder)
        case .hostSignIn(let m): try m.encode(to: encoder)
        case .botCreate(let m): try m.encode(to: encoder)
        case .botUpdate(let m): try m.encode(to: encoder)
        case .botDelete(let m), .botOpen(let m), .botKickoffRetry(let m): try m.encode(to: encoder)
        case .botFileRead(let m): try m.encode(to: encoder)
        case .botFileWrite(let m): try m.encode(to: encoder)
        case .botSkillApprove(let m): try m.encode(to: encoder)
        case .botSkillReject(let m): try m.encode(to: encoder)
        case .groupCreate(let m): try m.encode(to: encoder)
        case .groupUpdate(let m): try m.encode(to: encoder)
        case .groupMove(let m): try m.encode(to: encoder)
        case .groupDelete(let m): try m.encode(to: encoder)
        case .draftAccept(let m): try m.encode(to: encoder)
        case .draftDismiss(let m): try m.encode(to: encoder)
        case .templateList: break
        case .templateSave(let m): try m.encode(to: encoder)
        case .templateDelete(let m): try m.encode(to: encoder)
        case .botConnectorSet(let m): try m.encode(to: encoder)
        case .botConnectorDelete(let m): try m.encode(to: encoder)
        case .botMemory(let m): try m.encode(to: encoder)
        case .botMemorySet(let m): try m.encode(to: encoder)
        case .botMemorySuggest(let m): try m.encode(to: encoder)
        case .botMemoryUndo(let m): try m.encode(to: encoder)
        case .botActivity(let m): try m.encode(to: encoder)
        case .botSuggestionDismiss(let m): try m.encode(to: encoder)
        case .botTimeline(let m): try m.encode(to: encoder)
        case .botRead(let m): try m.encode(to: encoder)
        case .botAttachment(let m): try m.encode(to: encoder)
        case .botReact(let m): try m.encode(to: encoder)
        case .botPin(let m): try m.encode(to: encoder)
        case .botLibrary(let m): try m.encode(to: encoder)
        case .botAttachmentPut(let m): try m.encode(to: encoder)
        case .botStop(let m): try m.encode(to: encoder)
        case .botsStop: break
        case .botThread(let m): try m.encode(to: encoder)
        case .botWorkerStop(let m), .botProof(let m), .botTaskDetail(let m): try m.encode(to: encoder)
        case .botTasksList(let m): try m.encode(to: encoder)
        case .botTaskActivity(let m), .botTaskComments(let m): try m.encode(to: encoder)
        case .botTaskComment(let m): try m.encode(to: encoder)
        case .botGoalClose(let m): try m.encode(to: encoder)
        case .botTicketHand(let m): try m.encode(to: encoder)
        case .hostWake(let m), .hostSleep(let m): try m.encode(to: encoder)
        case .boatStatus, .boatSignin, .boatSigninCancel, .boatDisconnect: break
        case .boatCreate(let m): try m.encode(to: encoder)
        case .hostAgentLogin(let m): try m.encode(to: encoder)
        case .hostAgentLoginCancel(let m): try m.encode(to: encoder)
        case .cloudLogin(let m): try m.encode(to: encoder)
        case .cloudRoute(let m): try m.encode(to: encoder)
        case .cloudRevoke(let m): try m.encode(to: encoder)
        case .designList(let m): try m.encode(to: encoder)
        case .designGet(let m): try m.encode(to: encoder)
        case .designImport(let m): try m.encode(to: encoder)
        case .designSave(let m): try m.encode(to: encoder)
        case .designFolderCreate(let m): try m.encode(to: encoder)
        case .designFolderRename(let m): try m.encode(to: encoder)
        case .designFolderDelete(let m): try m.encode(to: encoder)
        case .designMove(let m): try m.encode(to: encoder)
        case .designBind(let m): try m.encode(to: encoder)
        case .designReviewResult(let m): try m.encode(to: encoder)
        case .cloudStatus, .cloudCancel, .cloudLogout, .cloudMachines, .cloudDeleteAccount, .cloudDevices: break
        }
    }

    public var type: String {
        switch self {
        case .hello: "hello"
        case .pair: "pair"
        case .agentList: "agent.list"
        case .pairBegin: "pair.begin"
        case .agentPrompt: "agent.prompt"
        case .agentHandoffPreview: "agent.handoff.preview"
        case .agentHandoff: "agent.handoff"
        case .agentInterrupt: "agent.interrupt"
        case .agentSendNow: "agent.send_now"
        case .agentCompact: "agent.compact"
        case .agentClose: "agent.close"
        case .agentRetitle: "agent.retitle"
        case .agentCommands: "agent.commands"
        case .skillsList: "skills.list"
        case .agentMcp: "agent.mcp"
        case .agentBtw: "agent.btw"
        case .agentSuggest: "agent.suggest"
        case .agentRemoteControl: "agent.remote_control"
        case .agentSettings: "agent.settings"
        case .agentPin: "agent.pin"
        case .agentRename: "agent.rename"
        case .agentView: "agent.view"
        case .agentSeen: "agent.seen"
        case .agentTimeline: "agent.timeline"
        case .permissionResolve: "permission.resolve"
        case .sessionMove: "session.move"
        case .sessionMoveList: "session.move.list"
        case .sessionMoveNow: "session.move.now"
        case .sessionMoveCancel: "session.move.cancel"
        case .sessionMoveRetry: "session.move.retry"
        case .sessionMoveDelete: "session.move.delete"
        case .taskBridge: "task.bridge"
        case .taskResult: "task.result"
        case .hostLinksList: "host.links.list"
        case .hostLinksSet: "host.links.set"
        case .hostLinksConfigure: "host.links.configure"
        case .machineTasksList: "machine.tasks.list"
    case .machineTasksSet: "machine.tasks.set"
        case .machinePolicyList: "machine.policy.list"
        case .machinePolicySet: "machine.policy.set"
        case .projectList: "project.list"
        case .agentCreate: "agent.create"
        case .agentProviders: "agent.providers"
        case .configSet: "config.set"
        case .worktreeRename: "worktree.rename"
        case .localCreate: "local.create"
        case .localRename: "local.rename"
        case .localDelete: "local.delete"
        case .automationSave: "automation.save"
        case .automationEnable: "automation.enable"
        case .automationDelete: "automation.delete"
        case .automationRun: "automation.run"
        case .boardSave: "board.save"
        case .boardDelete: "board.delete"
        case .boardStart: "board.start"
        case .boardClose: "board.close"
        case .boardReopen: "board.reopen"
        case .boardMove: "board.move"
        case .boardLimit: "board.limit"
        case .terminalList: "terminal.list"
        case .terminalAttach: "terminal.attach"
        case .terminalDetach: "terminal.detach"
        case .terminalInput: "terminal.input"
        case .terminalResize: "terminal.resize"
        case .terminalCreate: "terminal.create"
        case .terminalClose: "terminal.close"
        case .portsList: "ports.list"
        case .portStop: "port.stop"
        case .simOpen: "sim.open"
        case .worktreeCreate: "worktree.create"
        case .projectAdd: "project.add"
        case .projectRemove: "project.remove"
        case .projectSet: "project.set"
        case .worktreeTrack: "worktree.track"
        case .settingsShared: "settings.shared"
        case .worktreeDelete: "worktree.delete"
        case .worktreeInspect: "worktree.inspect"
        case .branchList: "branch.list"
        case .accountList: "account.list"
        case .agentAccount: "agent.account"
        case .gitStatus: "git.status"
        case .gitWatch: "git.watch"
        case .gitDiff: "git.diff"
        case .gitLog: "git.log"
        case .gitCommit: "git.commit"
        case .gitStage: "git.stage"
        case .gitDiscard: "git.discard"
        case .gitCommitCreate: "git.commit.create"
        case .gitPush: "git.push"
        case .gitPull: "git.pull"
        case .gitCompare: "git.compare"
        case .ghStatus: "gh.status"
        case .ghPr: "gh.pr"
        case .ghPrs: "gh.prs"
        case .ghPrCreate: "gh.pr.create"
        case .ghPrMerge: "gh.pr.merge"
        case .ghPrReady: "gh.pr.ready"
        case .ghThreadReply: "gh.thread.reply"
        case .ghThreadResolve: "gh.thread.resolve"
        case .fsList: "fs.list"
        case .fsRead: "fs.read"
        case .fsSearch: "fs.search"
        case .attachPut: "attach.put"
        case .pushRegister: "push.register"
        case .pushActivity: "push.activity"
        case .pushPrefs: "push.prefs"
        case .pushUnregister: "push.unregister"
        case .pushTest: "push.test"
        case .cloudToken: "cloud.token"
        case .agentDelegations: "agent.delegations"
        case .queueList: "queue.list"
        case .queueCancel: "queue.cancel"
        case .queueSendNow: "queue.send_now"
        case .queueEdit: "queue.edit"
        case .queueReorder: "queue.reorder"
        case .checkpointList: "checkpoint.list"
        case .checkpointPreview: "checkpoint.preview"
        case .checkpointRewind: "checkpoint.rewind"
        case .hostList: "host.list"
        case .hostAdd: "host.add"
        case .hostEdit: "host.edit"
        case .hostRemove: "host.remove"
        case .hostRetry: "host.retry"
        case .hostInstall: "host.install"
        case .hostSignIn: "host.sign_in"
        case .botCreate: "bot.create"
        case .botUpdate: "bot.update"
        case .botDelete: "bot.delete"
        case .botOpen: "bot.open"
        case .botKickoffRetry: "bot.kickoff.retry"
        case .botFileRead: "bot.file.read"
        case .botFileWrite: "bot.file.write"
        case .botSkillApprove: "bot.skill.approve"
        case .botSkillReject: "bot.skill.reject"
        case .groupCreate: "group.create"
        case .groupUpdate: "group.update"
        case .groupDelete: "group.delete"
        case .groupMove: "group.move"
        case .draftAccept: "draft.accept"
        case .draftDismiss: "draft.dismiss"
        case .templateList: "template.list"
        case .templateSave: "template.save"
        case .templateDelete: "template.delete"
        case .botConnectorSet: "bot.connector.set"
        case .botConnectorDelete: "bot.connector.delete"
        case .botMemory: "bot.memory"
        case .botMemorySet: "bot.memory.set"
        case .botMemorySuggest: "bot.memory.suggest"
        case .botMemoryUndo: "bot.memory.undo"
        case .botActivity: "bot.activity"
        case .botSuggestionDismiss: "bot.suggestion.dismiss"
        case .botTimeline: "bot.timeline"
        case .botRead: "bot.read"
        case .botAttachment: "bot.attachment"
        case .botReact: "bot.react"
        case .botPin: "bot.pin"
        case .botLibrary: "bot.library"
        case .botAttachmentPut: "bot.attachment.put"
        case .botStop: "bot.stop"
        case .botsStop: "bots.stop"
        case .botThread: "bot.thread"
        case .botWorkerStop: "bot.worker.stop"
        case .botProof: "bot.proof"
        case .botTasksList: "bot.tasks.list"
        case .botTaskDetail: "bot.task.detail"
        case .botTaskActivity: "bot.task.activity"
        case .botTaskComments: "bot.task.comments"
        case .botTaskComment: "bot.task.comment"
        case .botGoalClose: "bot.goal.close"
        case .botTicketHand: "bot.ticket.hand"
        case .hostWake: "host.wake"
        case .hostSleep: "host.sleep"
        case .boatStatus: "boat.status"
        case .boatSignin: "boat.signin"
        case .boatSigninCancel: "boat.signin.cancel"
        case .boatDisconnect: "boat.disconnect"
        case .boatCreate: "boat.create"
        case .hostAgentLogin: "host.agent_login"
        case .hostAgentLoginCancel: "host.agent_login.cancel"
        case .cloudStatus: "cloud.status"
        case .cloudLogin: "cloud.login"
        case .cloudCancel: "cloud.cancel"
        case .cloudLogout: "cloud.logout"
        case .cloudMachines: "cloud.machines"
        case .cloudRoute: "cloud.route"
        case .cloudDeleteAccount: "cloud.deleteAccount"
        case .cloudDevices: "cloud.devices"
        case .cloudRevoke: "cloud.revoke"
        case .designList: "design.list"
        case .designGet: "design.get"
        case .designImport: "design.import"
        case .designSave: "design.save"
        case .designFolderCreate: "design.folder.create"
        case .designFolderRename: "design.folder.rename"
        case .designFolderDelete: "design.folder.delete"
        case .designMove: "design.move"
        case .designBind: "design.bind"
        case .designReviewResult: "design.reviewResult"
        }
    }
}
