import DesignSystem
import Domain
import MarkdownView
import Stores
import SwiftUI

/// A sub-agent of an agent's chat, on its own screen.
@MainActor
public struct SubAgentView: View {
    let host: HostModel
    let agentId: String
    let callId: String
    let open: (Route) -> Void
    @State private var store: ChatStore
    @State private var linkedPage: ChatPageLink?
    @Environment(\.openURL) private var openURL

    /// `open` takes the screens it links to: the sub-agents it spawned, and the files it names.
    public init(host: HostModel, agentId: String, callId: String, open: @escaping (Route) -> Void = { _ in }) {
        self.host = host
        self.agentId = agentId
        self.callId = callId
        self.open = open
        _store = State(initialValue: host.chat(agentId))
    }

    private var mac: String { host.hello?.serverId ?? host.id }

    public var body: some View {
        SubAgentScreen(store: store, callId: callId, openAgent: { open(.subAgent(mac: mac, agentId: agentId, callId: $0)) }, openLink: { link in
            switch link {
            case .file(let path, let line):
                guard let cwd = store.summary?.cwd else { return }
                #if os(iOS)
                    if let page = ChatPageLink(path: path, line: line, tree: cwd) {
                        linkedPage = page
                        return
                    }
                #endif
                open(.file(mac: mac, tree: cwd, path: FileText.linked(path, from: "", tree: cwd) ?? path, line: line, chat: agentId))
            case .web(let url):
                openURL(url)
            }
        }) {
            store.reveal(callId)
            // The chat is on the stack under its sub-agents, so this goes back to it.
            open(.chat(mac: mac, agentId: agentId))
        }
        #if os(iOS)
            .fullScreenCover(item: $linkedPage) { page in
                LinkedPageScreen(page: page, files: host.files, agentId: agentId)
            }
        #endif
    }
}
