import AttachUI
import ChatModel
import DesignSystem
import Domain
import MarkdownView
import Stores
import SwiftUI
import Wire

@MainActor
struct ComposerView: View {
    /// The coordinate space the chat screen names, which the suggest list measures its room in.
    static let space = "chat-screen"

    @Bindable var store: ChatStore
    let machine: String
    /// The chat screen's height, which caps the input's rows.
    let height: CGFloat
    /// Bumped by each tap on the transcript, which closes the suggest list.
    let outsideTaps: Int
    /// Shows a call in the transcript.
    let show: (String) -> Void
    @Binding var mapOpen: Bool
    @Binding var overlay: ChatOverlay?
    let openLink: (MarkdownLink) -> Void
    /// The field holding the keyboard; the chat screen lets it go on a tap or swipe down the transcript.
    var focus: FocusState<ChatField?>.Binding
    @Environment(\.openURL) private var openURL
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var keyboard = HardwareKeyboard.attached
    /// The draft the suggest list was closed on; it opens again once the draft changes.
    @State private var closedOn: String?
    /// How far the box's top is from the screen's: the room the suggest list opens into.
    @State private var room = SuggestList.maxHeight
    /// The draft's height laid out in full, and that of the most rows the input shows.
    @State private var draftHeight: CGFloat = 0
    @State private var fullHeight: CGFloat = 0
    @State private var editing = false
    @State private var attachSource: AttachSource?
    @State private var accountOpen = false
    @State private var confirmingFull = false
    #if os(iOS)
        @State private var selection: TextSelection?
    #endif
    /// Where `PromptEditor` has the caret, in UTF-8 bytes.
    @State private var caret: Int?

    private var caps: Capabilities { store.capabilities }

    /// Where the caret is in the draft, in UTF-8 bytes; the end where the platform can't say.
    private var cursor: Int {
        let text = store.draft.text
        if #available(iOS 26, macOS 26, *) {
            return focus.wrappedValue == .composer ? min(caret ?? text.utf8.count, text.utf8.count) : text.utf8.count
        }
        #if os(iOS)
            // An unfocused field still reports a selection (after its first character, on appear), but has no caret.
            if focus.wrappedValue == .composer, case .selection(let range)? = selection?.indices, range.upperBound <= text.endIndex,
                let upper = range.upperBound.samePosition(in: text.utf8)
            {
                return text.utf8.distance(from: text.utf8.startIndex, to: upper)
            }
        #endif
        return text.utf8.count
    }

    var body: some View {
        let _ = BodyCount.hit("ComposerView")
        VStack(spacing: Space.s) {
            if let btw = store.btw {
                BtwCard(question: btw.question, answer: btw.answer, error: btw.error) { store.closeBtw() }
            }
            VStack(spacing: 0) {
                trays
                switch store.mode {
                case .prompt:
                    box
                case .permission(let answerable):
                    if let ask = store.ask {
                        PermissionCard(
                            ask: ask, who: AgentName.who(store.provider), feedback: store.feedback, answerable: answerable, sent: store.answering == ask.requestId,
                            online: store.online, focus: focus, allow: { store.allow() }, deny: { store.deny($0) }
                        )
                        .id(ask.requestId)
                    }
                case .question(let answerable):
                    if let wizard = store.wizard {
                        QuestionWizard(
                            wizard: wizard, answerable: answerable, online: store.online, who: AgentName.who(store.provider), change: { store.wizard($0) },
                            skip: { store.skipQuestions() }, openLink: openLink, focus: focus)
                    }
                case .viewOnly:
                    Text(Composer.viewOnly(mac: machine)).font(ChatFont.small).foregroundStyle(Palette.text2.color).multilineTextAlignment(.center)
                        .padding(.horizontal, Space.l)
                        .frame(maxWidth: .infinity, minHeight: 52)
                        .composerCard()
                case .closed:
                    closedNote
                }
            }
            footer
        }
        .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: store.mode)
        .padding(.horizontal, Space.l)
        .padding(.bottom, Space.s)
        .frame(maxWidth: 760)
        .frame(maxWidth: .infinity)
        .onChange(of: store.authUrl) { _, url in
            guard let url, let link = URL(string: url) else { return }
            openURL(link)
            store.openedAuthUrl()
        }
        .onChange(of: outsideTaps) { _, _ in closedOn = store.draft.text }
        .onReceive(HardwareKeyboard.changes) { keyboard = HardwareKeyboard.attached }
        // Here, not on the box, which goes away while the agent asks something.
        .sheet(isPresented: $editing) { ComposerEditor(text: $store.draft.text, attach: attach) }
        .onChange(of: store.settingsMenu) { _, menu in
            // `/model` and `/effort` open the pill's picker.
            guard menu != nil else { return }
            store.settingsMenu = nil
            overlay = .model
        }
        .attachPickers($attachSource, attach: attach, unreadable: { store.attachUnreadable() })
        .confirmsFullAccess($confirmingFull, who: AgentName.who(store.provider)) { store.settings(access: "full") }
    }

    @ViewBuilder
    private var trays: some View {
        let tasks = store.background
        let showsTasks = overlay == .background && !tasks.isEmpty
        let queue = QueueSlot(store: store, canSteer: store.busy && caps.sendWhileWorking && store.online)
        if showsTasks || queue.shows {
            VStack(spacing: Space.s) {
                if queue.shows { queue }
                if showsTasks {
                    BackgroundTray(
                        tasks: tasks, stops: Background.stops(chatOnly: store.summary?.chatOnly ?? false, interrupt: caps.interrupt, busy: store.busy, tasks),
                        stop: { store.stopBackground() }, show: show, close: { overlay = nil })
                }
            }
            .tray()
        }
    }

    private var closedNote: some View {
        VStack(spacing: 0) {
            Text("This session was closed").font(ChatFont.small.weight(.semibold)).foregroundStyle(Palette.text2.color)
            GoBack()
        }
        .frame(maxWidth: .infinity)
        .padding(.top, Space.s)
        .composerCard()
    }

    // MARK: Box

    private var box: some View {
        VStack(alignment: .leading, spacing: 0) {
            chips
            if !store.draft.images.isEmpty {
                AttachmentStrip(images: store.draft.images, locked: store.armed, detach: { store.detach($0) }, retry: { store.retryUpload($0) })
                    .padding([.horizontal, .top], Space.m)
            }
            input
                .lineLimit(1...Composer.rows(height: Double(height)))
                .font(ChatFont.bubble)
                .textFieldStyle(.plain)
                .focused(focus, equals: .composer)
                .disabled(store.armed)
                .background(overflowProbe)
                #if os(iOS)
                    .pastesImages(attach)
                #endif
                .padding(.trailing, overflows ? 24 : 0)
                .onChange(of: store.draft.text) { _, _ in
                    store.drafted(cursor: cursor)
                    store.suggest.selected = shownRows?.lead ?? 0
                }
                // Skills can arrive after an exact command was typed and push it down; keep it the one Return runs.
                .onChange(of: shownRows?.lead) { _, lead in store.suggest.selected = lead ?? 0 }
                .onKeyPress(.return, phases: .down) { press in
                    guard !press.modifiers.contains(.shift) else { return .ignored }
                    if let rows = shownRows, rows.count > 0 {
                        pick(store.suggest.selected)
                    } else {
                        store.send(queue: press.modifiers.contains(.command))
                    }
                    return .handled
                }
                .onKeyPress(.escape) {
                    guard store.draft.isEmpty, store.action == .stop else { return .ignored }
                    store.stop()
                    return .handled
                }
                .onKeyPress(keys: [.upArrow, .downArrow]) { press in
                    guard let rows = shownRows, rows.count > 0 else { return .ignored }
                    store.suggest.step(down: press.key == .downArrow, total: rows.count)
                    return .handled
                }
                .overlay(alignment: .topTrailing) {
                    if overflows { expandButton }
                }
                .padding(EdgeInsets(top: 13, leading: 16, bottom: 6, trailing: 16))
                .frame(minHeight: 42, alignment: .top)
                // Else the chat's stack shares a short screen with the transcript, and the editor spills over the bar.
                .fixedSize(horizontal: false, vertical: true)
            bar.padding(EdgeInsets(top: 4, leading: 8, bottom: 8, trailing: 8))
        }
        .composerCard()
        .background {
            GeometryReader { g in
                let top = g.frame(in: .named(Self.space)).minY
                Color.clear.onAppear { room = top - 6 }.onChange(of: top) { _, top in room = top - 6 }
            }
        }
        .overlay(alignment: .top) {
            if let rows = shownRows {
                let height = max(min(room, SuggestList.maxHeight), SuggestList.rowHeight)
                SuggestList(
                    rows: rows, selected: store.suggest.selected, provider: store.provider,
                    signsIn: { store.suggest.signsIn(store.agentId, $0) },
                    acting: { name in store.suggest.acting[store.agentId].flatMap { $0.server == name ? $0.action : nil } },
                    pick: { pick($0) }, height: height
                )
                // Opens upward over the transcript, its bottom just over the box.
                .frame(height: height, alignment: .bottom)
                .offset(y: -height - Space.s)
            }
        }
        .overlay(alignment: .topLeading) { leadingMenu.above() }
        .overlay(alignment: .topTrailing) { trailingMenu.above() }
    }

    @ViewBuilder
    private var chips: some View {
        let goal = store.summary?.goal.flatMap { g in GoalPill.label(g.status).map { (g, $0) } }
        let tasks = store.background.count
        if goal != nil || tasks > 0 {
            HStack(spacing: 6) {
                if let (g, words) = goal {
                    Button { toggle(.goal) } label: {
                        HStack(spacing: 5) {
                            Icon.target.image(size: 13).font(.system(size: 11, weight: .medium))
                            Text(words).accentShimmer(g.status == "active")
                        }
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Palette.accent.color)
                        .padding(.horizontal, 10)
                        .frame(height: 26)
                        .background(Palette.accentBackground.color, in: Capsule(style: .circular))
                        .overlay { if overlay == .goal { Capsule(style: .circular).strokeBorder(Palette.accent.color, lineWidth: Border.width) } }
                        .hitPad(9)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(words)
                }
                if tasks > 0 {
                    let open = overlay == .background
                    Button { toggle(.background) } label: {
                        HStack(spacing: 5) {
                            Icon.layers.image(size: 13).font(.system(size: 11, weight: .medium))
                            Text("\(tasks) in background")
                        }
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle((open ? Palette.textInverse : Palette.text).color)
                        .padding(.horizontal, 10)
                        .frame(height: 26)
                        .background((open ? Palette.text : Palette.fill).color, in: Capsule())
                        .hitPad(9)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 10)
            .padding(.top, 10)
        }
    }

    @ViewBuilder
    private var leadingMenu: some View {
        switch overlay {
        case .attach?:
            ChatMenu(items: AttachSource.available.map { s in
                ChatMenuItem(title: s.title, icon: s.icon) {
                    overlay = nil
                    attachSource = s
                }
            } + (account.map { _, current in
                [ChatMenuItem(title: "Account", hint: "\(current.name) · \(Int(AccountPanel.peak(current)))% used", icon: .gauge) {
                    overlay = nil
                    accountOpen = true
                }]
            } ?? []))
            .menuTransition(.bottomLeading, reduce: reduceMotion)
        case .goal?:
            if let goal = store.summary?.goal { goalMenu(goal).menuTransition(.bottomLeading, reduce: reduceMotion) }
        case .model?:
            if let agent = store.summary { modelPicker(agent).padding(.leading, 40).menuTransition(.bottomLeading, reduce: reduceMotion) }
        case .access?:
            if let access = store.summary?.access {
                AccessMenu(choices: AccessPill.choices(launching: false), picked: access) { pickAccess($0, from: access) }
                    .frame(width: 290)
                    .padding(.leading, 40)
                    .menuTransition(.bottomLeading, reduce: reduceMotion)
            }
        default:
            EmptyView()
        }
    }

    @ViewBuilder
    private var trailingMenu: some View {
        if overlay == .send {
            ChatMenu(items: [
                ChatMenuItem(title: "Steer", hint: "Send into this turn", icon: .arrowUp) {
                    overlay = nil
                    store.press()
                },
                ChatMenuItem(title: "Queue", hint: "Queue for after this turn", icon: .queue) {
                    overlay = nil
                    store.send(queue: true)
                },
            ], width: 258)
            .menuTransition(.bottomTrailing, reduce: reduceMotion)
        }
    }

    private func goalMenu(_ goal: Goal) -> some View {
        let active = goal.status == "active"
        var items: [ChatMenuItem] = []
        if store.adapter.pausesGoal {
            items.append(ChatMenuItem(title: active ? "Pause" : "Resume", icon: active ? nil : .play) { sendGoal(active ? "pause" : "resume") })
        }
        items.append(ChatMenuItem(title: "Clear the goal", icon: .trash, destructive: true) { sendGoal("clear") })
        return ChatMenu(items: items, width: 298) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Goal").font(.system(size: 13, weight: .medium)).foregroundStyle(Palette.text2.color)
                Text(goal.objective).font(.system(size: 14)).foregroundStyle(Palette.text.color).fixedSize(horizontal: false, vertical: true)
                if let spent = Self.spent(goal) {
                    Text(spent).font(.system(size: 12, weight: .medium, design: .monospaced)).foregroundStyle(Palette.text2.color)
                }
            }
            .padding(EdgeInsets(top: 12, leading: 14, bottom: 12, trailing: 14))
        }
        .overlay(alignment: .bottomTrailing) {
            // The pause glyph SF Symbols draws heavier than the design's two bars.
            if store.adapter.pausesGoal && active {
                HStack(spacing: 3) { ForEach(0..<2, id: \.self) { _ in Capsule().fill(Palette.text2.color).frame(width: 1.5, height: 10) } }
                    .padding(.trailing, 18).padding(.bottom, RowHeight.single + 17).allowsHitTesting(false)
            }
        }
    }

    private static func spent(_ goal: Goal) -> String? {
        guard (goal.tokenBudget ?? 0) == 0 else { return GoalPill.spent(goal) }
        return goal.tokensUsed.flatMap { $0 > 0 ? AgentMap.tokens($0) : nil }
    }

    private func sendGoal(_ action: String) {
        overlay = nil
        store.goal(action)
    }

    private func modelPicker(_ agent: AgentSummary) -> some View {
        let efforts = efforts
        let aliases = ModelPill.aliases(agent.provider)
        return PopoverCard(width: 300) {
            ModelEffortPicker(
                provider: agent.provider, effortTitle: AgentName.effort(agent.provider), levels: efforts.map(ModelPill.effortLabel),
                level: efforts.firstIndex { $0 == agent.effort } ?? 0, unsetFirst: false,
                models: aliases.map { ModelEffortPicker.Model(id: $0, name: modelName($0)) }, model: aliases.first { ModelPill.runs(agent, $0) },
                pickLevel: { store.settings(effort: efforts[$0]) }, pickModel: { store.settings(model: $0) })
        }
    }

    private func pickAccess(_ value: String, from access: String) {
        overlay = nil
        if AccessPill.confirms(value, from: access) {
            Haptics.warning()
            confirmingFull = true
        } else {
            store.settings(access: value)
        }
    }

    private func toggle(_ o: ChatOverlay) {
        Haptics.tap()
        overlay = overlay == o ? nil : o
    }

    private func attach(_ data: Data, _ name: String, _ thumbnail: Data?) {
        store.attach(data, name: name, thumbnail: thumbnail)
    }

    private var overflows: Bool { draftHeight > fullHeight + 1 }

    private var overflowProbe: some View {
        ZStack(alignment: .topLeading) {
            // A trailing newline counts as a line only with something after it.
            draftProbe
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { draftHeight = $0 }
            Text(Array(repeating: "A", count: Composer.rows(height: Double(height))).joined(separator: "\n"))
                .fixedSize(horizontal: false, vertical: true)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { fullHeight = $0 }
        }
        .font(ChatFont.bubble)
        .modifier(EditorLines())
        .hidden()
    }

    /// The draft as the editor draws it: chips are mono, and wrap sooner than plain text.
    private var draftProbe: Text {
        if #available(iOS 26, macOS 26, *) { return Text(PromptEditor.styled(AttributedString(store.draft.text + " "))) }
        return Text(store.draft.text + " ")
    }

    private var expandButton: some View {
        Button {
            #if os(iOS)
                // The editor rewrites the draft, which leaves these indices pointing nowhere.
                selection = nil
            #endif
            focus.wrappedValue = nil
            editing = true
        } label: {
            Image.named("fullscreen", size: 16).foregroundStyle(Palette.text3.color).hitTarget()
        }
        .buttonStyle(.plain)
        .disabled(store.armed)
        .offset(x: 8, y: -8)
        .accessibilityLabel("Expand composer")
    }

    @ViewBuilder
    private var input: some View {
        let placeholder = Composer.placeholder(working: store.busy, stopping: store.stopping, canQueue: caps.sendWhileWorking)
        if #available(iOS 26, macOS 26, *) {
            PromptEditor(text: $store.draft.text, caret: $caret)
                .frame(height: max(min(draftHeight, fullHeight), 1) + 2 * PromptEditor.inset)
                .padding(.vertical, -PromptEditor.inset)
                .clipped()
                .overlay(alignment: .topLeading) {
                    if store.draft.text.isEmpty {
                        Text(placeholder).foregroundStyle(Palette.text3.color).padding(.leading, PromptEditor.lead).allowsHitTesting(false)
                    }
                }
        } else {
            #if os(iOS)
                TextField(placeholder, text: $store.draft.text, selection: $selection, axis: .vertical)
            #else
                TextField(placeholder, text: $store.draft.text, axis: .vertical)
            #endif
        }
    }

    /// The suggest list's rows, unless it was closed on this draft.
    private var shownRows: SuggestRows? {
        guard closedOn != store.draft.text, let rows = store.suggestions(cursor: cursor) else { return nil }
        if case .servers = rows { return rows }
        return rows.count > 0 ? rows : nil
    }

    private func pick(_ ix: Int) {
        guard let at = store.pick(ix, cursor: cursor) else { return }
        caret = at
        #if os(iOS)
            let text = store.draft.text
            selection = TextSelection(insertionPoint: text.utf8.index(text.utf8.startIndex, offsetBy: min(at, text.utf8.count)))
        #endif
    }

    private var bar: some View {
        HStack(spacing: 6) {
            Button { toggle(.attach) } label: {
                Icon.plus.image(size: 16).font(.system(size: 15, weight: .regular)).foregroundStyle(Palette.text2.color)
                    .frame(width: 32, height: 32)
                    .overlay(Circle().strokeBorder(Palette.line.color, lineWidth: Border.width))
                    .hitPad()
            }
            .buttonStyle(.plain)
            .disabled(store.armed)
            .accessibilityLabel("Attach or switch account")
            .popover(isPresented: $accountOpen, arrowEdge: .bottom) {
                if let (agent, current) = account {
                    AccountPanel(accounts: providerAccounts(agent), current: current, provider: agent.provider, machine: machine,
                                 switchTo: { store.switchAccount($0) }, close: { accountOpen = false })
                }
            }
            ViewThatFits(in: .horizontal) {
                settings(.all)
                settings(.noEffort)
                settings(.noModelName)
                ScrollView(.horizontal) { settings(.noWords) }
                    .scrollIndicators(.never)
                    .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: Space.xs) {
                SendButton(
                    action: store.action, empty: store.draft.isEmpty, allowed: caps.allows(store.action), enabled: store.online, armed: store.armed,
                    choosing: overlay == .send, choose: store.action == .steer && !store.draft.isEmpty ? { toggle(.send) } : nil
                ) {
                    if store.action == .stop { Haptics.warning() }
                    store.press()
                }
                .keyboardShortcut(.return, modifiers: .command)
                if Composer.stopBesideSteer(store.action, interrupt: caps.interrupt) { GhostStop(enabled: store.online) { store.stop() } }
            }
        }
    }

    private func settings(_ fit: PillFit) -> some View {
        HStack(spacing: 6) {
            if let agent = store.summary {
                let editable = store.hasCap(Caps.settings)
                let (model, effort) = ModelPill.label(agent)
                Button { toggle(.model) } label: {
                    DesignSystem.ModelPill(
                        provider: agent.provider, model: fit <= .noEffort ? model : nil, effort: fit == .all ? effort : nil,
                        state: !editable ? .readOnly : overlay == .model ? .open : .closed)
                }
                .buttonStyle(.plain)
                .disabled(!editable)
                if let access = agent.access, !access.isEmpty {
                    let editable = store.setsAccess
                    Button { toggle(.access) } label: {
                        ComposerPill(
                            fit <= .noModelName ? AccessPill.label(access) : nil, icon: AccessMenu.icon(access),
                            state: !editable ? .readOnly : overlay == .access ? .open : .closed)
                    }
                    .buttonStyle(.plain)
                    .disabled(!editable)
                    .accessibilityLabel("Access: \(AccessPill.label(access))")
                }
            }
            agentsChip(fit)
        }
    }

    @ViewBuilder
    private func agentsChip(_ fit: PillFit) -> some View {
        let map = store.agents
        let (live, label) = AgentMap.chipLabel(map)
        let full = live ? "\(label) running" : label
        if !map.isEmpty && (live || mapOpen) {
            Button {
                Haptics.tap()
                mapOpen = true
            } label: {
                HStack(spacing: 6) {
                    StatusGlyph(live ? .working : .done, size: 11)
                    Text(fit <= .noEffort ? full : fit == .noModelName ? label : AgentMap.chipCount(map))
                }
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(Palette.text.color)
                .padding(.horizontal, 10)
                .frame(height: 32)
                .background(Palette.fill.color, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(full)
        }
    }

    // MARK: Footer

    @ViewBuilder
    private var footer: some View {
        if let notice = store.notice {
            Text(notice).foregroundStyle(Palette.amber.color).lineLimit(2)
                .font(.system(size: 12))
                .frame(maxWidth: .infinity, alignment: .trailing)
                .padding(.horizontal, Space.xs)
        }
    }

    /// The agent and the account it runs on, for a chat agent on a Mac with several accounts for its provider.
    private var account: (AgentSummary, Account)? {
        store.summary.flatMap { $0.chatOnly == true ? currentAccount($0) : nil }
    }

    private func providerAccounts(_ agent: AgentSummary) -> [Account] {
        store.accounts.filter { $0.provider == agent.provider }
    }

    /// The account the agent runs on, when the Mac has several to switch between.
    private func currentAccount(_ agent: AgentSummary) -> (AgentSummary, Account)? {
        let all = providerAccounts(agent)
        guard all.count > 1, let current = all.first(where: { $0.id == agent.account }) ?? all.first(where: { $0.isDefault == true }) ?? all.first else { return nil }
        return (agent, current)
    }

    private var efforts: [String] { store.info?.efforts ?? [] }
}

enum PillFit: Comparable {
    case all, noEffort, noModelName, noWords
}

/// Its own view: `dismiss` changes as the chat is pushed, and the composer would redraw with it.
@MainActor
private struct GoBack: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Button { dismiss() } label: { Text("Go Back").hitTarget() }
            .buttonStyle(.plain).font(ChatFont.small).foregroundStyle(Palette.accent.color)
    }
}

/// The queue tray; its own view, so only it reads the session that every stream frame changes.
@MainActor
private struct QueueSlot: View {
    let store: ChatStore
    let canSteer: Bool

    var shows: Bool { store.queueing }

    var body: some View {
        let session = store.session
        let queued = Queue.waiting(session.outgoing.list)
        if !queued.isEmpty {
            QueueTray(
                sends: queued, paused: session.outgoing.paused(session.transcript), canSteer: canSteer,
                resume: { store.resume() }, steer: { store.steerQueued($0) }, edit: { store.editQueued($0) }, remove: { store.removeQueued($0) })
        }
    }
}

extension View {
    func composerCard() -> some View {
        let shape = RoundedRectangle(cornerRadius: Radius.composer, style: .continuous)
        return background(Palette.surface.color, in: shape)
            .overlay(shape.strokeBorder(Palette.line.color, lineWidth: Border.width))
            .floatingShadow()
    }

    fileprivate func above() -> some View {
        alignmentGuide(.top) { $0[.bottom] + Space.s }
    }

    func menuTransition(_ anchor: UnitPoint, reduce: Bool) -> some View {
        transition(reduce ? .opacity : .scale(scale: 0.92, anchor: anchor).combined(with: .opacity))
    }
}

/// The probe measures lines as tall as `PromptEditor` draws them.
private struct EditorLines: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 26, macOS 26, *) {
            // The text view's margins narrow its lines, so it wraps sooner than a `Text` as wide.
            content.lineHeight(.exact(points: BubbleBody.lineHeight)).padding(.horizontal, PromptEditor.lead)
        } else {
            content
        }
    }
}
