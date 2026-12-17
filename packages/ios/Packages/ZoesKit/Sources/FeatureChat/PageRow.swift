import ChatModel
import CodeView
import DesignSystem
import Domain
import Stores
import SwiftUI
#if os(iOS)
    import WebKit
#endif

/// Reads the text of a page `html_render` kept in a file, by its absolute path; nil when it can't be read.
private struct PageTextKey: EnvironmentKey {
    static let defaultValue: (@MainActor @Sendable (String) async -> String?)? = nil
}

extension EnvironmentValues {
    var pageText: (@MainActor @Sendable (String) async -> String?)? {
        get { self[PageTextKey.self] }
        set { self[PageTextKey.self] = newValue }
    }
}

/// The heights pages last reported, by call, so a row the list made again comes back at its size.
@MainActor
enum PageHeights {
    static var known: [String: CGFloat] = [:]
    static let start: CGFloat = 320
    static let min: CGFloat = 80
    static let max: CGFloat = 600

    /// A reported height, kept within bounds and to whole points.
    static func clamp(_ reported: CGFloat) -> CGFloat {
        Swift.min(Swift.max(reported, min), max).rounded()
    }
}

/// A page `html_render` showed, live in the reply: its title over it, and the page drawn at its own height. It takes no
/// touches, so the chat scrolls over it; a tap opens it full screen.
@MainActor
struct PageRow: View {
    let page: PageContent
    @Environment(\.pageText) private var pageText
    @Namespace private var zoom
    @State private var loaded: String?
    @State private var readRevision: String?
    @State private var failed = false
    @State private var open = false

    private var html: String? { page.html.isEmpty ? loaded : page.html }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            header
            frame
        }
        .contentShape(Rectangle())
        .onTapGesture { if html != nil { open = true } }
        // Read again once the chat can: its folder comes after the rows when it opens.
        .task(id: "\(page.path)|\(page.revision)|\(pageText != nil)") {
            guard page.html.isEmpty, loaded == nil || readRevision != page.revision, !page.path.isEmpty, let pageText else { return }
            // A failed read after an edit keeps the page last read rather than blanking it, and is tried again next time.
            let page = page
            let built = await PageText.load(page.path, read: pageText)
            // A read the row has moved past must not land over a newer one.
            guard !Task.isCancelled else { return }
            // A page missing one of its files shows as it is only until a whole one is read; it stays due a read.
            if let built, built.complete || loaded == nil {
                loaded = built.html
                if built.complete { readRevision = page.revision }
            }
            failed = loaded == nil
        }
        #if os(iOS)
            .fullScreenCover(isPresented: $open) {
                PageScreen(title: page.title, name: FileText.baseName(page.path), html: html ?? "") { open = false }
                    .navigationTransition(.zoom(sourceID: page.id, in: zoom))
            }
        #endif
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: "globe").font(.system(size: 12)).foregroundStyle(Palette.text3.color)
            Text(page.title).foregroundStyle(Palette.text2.color).lineLimit(1)
            if !page.path.isEmpty, FileText.baseName(page.path) != page.title {
                Text(FileText.baseName(page.path)).font(ChatFont.monoSmall).foregroundStyle(Palette.text3.color).lineLimit(1).truncationMode(.middle)
            }
        }
        .font(ChatFont.small)
    }

    @ViewBuilder
    private var frame: some View {
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        if failed {
            Label("This page can't be read from here", systemImage: "exclamationmark.triangle")
                .font(ChatFont.caption)
                .foregroundStyle(Palette.text3.color)
                .padding(.horizontal, 10)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(Palette.fill.color, in: shape)
        } else if !page.inline {
            Label("Tap to preview", systemImage: "eye")
                .font(ChatFont.caption)
                .foregroundStyle(Palette.text3.color)
                .padding(.horizontal, 10)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(Palette.fill.color, in: shape)
                #if os(iOS)
                    .matchedTransitionSource(id: page.id, in: zoom)
                #endif
        } else {
            InlinePage(id: page.id, html: html)
                .background(Color.white, in: shape)
                .clipShape(shape)
                #if os(iOS)
                    .matchedTransitionSource(id: page.id, in: zoom)
                #endif
        }
    }
}

/// The page at the height it last reported, white until it loads.
@MainActor
private struct InlinePage: View {
    let id: String
    let html: String?
    @State private var height: CGFloat

    init(id: String, html: String?) {
        self.id = id
        self.html = html
        _height = State(initialValue: PageHeights.known[id] ?? PageHeights.start)
    }

    var body: some View {
        Group {
            #if os(iOS)
                if let html {
                    PageWeb(html: html, interactive: false) { reported in
                        let h = PageHeights.clamp(reported)
                        PageHeights.known[id] = h
                        if h != height { height = h }
                    }
                } else {
                    Color.clear
                }
            #else
                Color.clear
            #endif
        }
        .frame(maxWidth: .infinity)
        .frame(height: height)
    }
}

/// A chat file link without a source line can show a page even when a shell command wrote it.
struct ChatPageLink: Identifiable {
    let tree: String
    let path: String
    var id: String { path }

    init?(path: String, line: Int?, tree: String) {
        guard line == nil, isHTML(path), !path.hasSuffix("/") else { return nil }
        self.tree = tree
        if let relative = FileText.linked(path, from: "", tree: tree) {
            self.path = relative
        } else {
            // Only the host can authorize an absolute page outside the project for this chat.
            guard path.hasPrefix("/"), !path.hasPrefix("//") else { return nil }
            self.path = path
        }
    }
}

#if os(iOS)
    /// Open on tap and keep Close available while the host reads the file.
    struct LinkedPageScreen: View {
        let page: ChatPageLink
        let files: FilesStore
        let agentId: String
        @Environment(\.dismiss) private var dismiss
        @State private var html: String?
        @State private var failed = false

        var body: some View {
            let name = FileText.baseName(page.path)
            if let html {
                PageScreen(title: name, name: name, html: html) { dismiss() }
            } else {
                NavigationStack {
                    Group {
                        if failed {
                            ContentUnavailableView("This page can't be read from here", systemImage: "exclamationmark.triangle")
                        } else {
                            ProgressView()
                        }
                    }
                    .navigationTitle(name)
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
                }
                .task(id: page.id) {
                    let loaded = await PageText.load(page.path) { path in
                        await files.pageText(tree: page.tree, path: path, agentId: agentId, max: PageText.max)
                    }
                    guard !Task.isCancelled else { return }
                    html = loaded?.html
                    failed = loaded == nil
                }
            }
        }
    }

    /// The page full screen, scrolling and taking touches, or its source; links open in Safari, and Share sends the page as
    /// a file.
    @MainActor
    private struct PageScreen: View {
        let title: String
        /// The file the page was kept in; empty when it was never kept.
        let name: String
        let html: String
        let close: () -> Void
        @State private var source = false
        @State private var file: URL?

        var body: some View {
            VStack(spacing: 0) {
                HStack(spacing: 12) {
                    Button(action: close) { Image(systemName: "xmark").font(.system(size: 15, weight: .semibold)) }
                        .accessibilityLabel("Close")
                    Text(name.isEmpty ? title : name).font(.headline).lineLimit(1).truncationMode(.middle).frame(maxWidth: .infinity)
                    if let file {
                        ShareLink(item: file, preview: SharePreview(title)) { Image(systemName: "square.and.arrow.up").font(.system(size: 15, weight: .semibold)) }
                    } else {
                        Image(systemName: "square.and.arrow.up").font(.system(size: 15, weight: .semibold)).hidden()
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                Picker("Show", selection: $source) {
                    Text("Preview").tag(false)
                    Text("Source").tag(true)
                }
                .pickerStyle(.segmented)
                .fixedSize()
                .padding(.bottom, 10)
                // The page stays loaded under its source, so going back finds it as it was left.
                ZStack {
                    PageWeb(html: html, interactive: true) { _ in }
                        .opacity(source ? 0 : 1)
                        .allowsHitTesting(!source)
                    if source {
                        CodeTextView(text: html, language: "html", wrap: true).background(Color.white)
                    }
                }
            }
            .background(Color.white.ignoresSafeArea())
            // The page is drawn on white whatever the app's appearance, so its bar is too.
            .environment(\.colorScheme, .light)
            .task(id: html) {
                PageFile.remove(file)
                file = PageFile.write(html, named: name.isEmpty ? title : name)
            }
            .onDisappear {
                PageFile.remove(file)
                file = nil
            }
        }
    }

    /// A WKWebView showing `html` and reporting its body's height. Off the network's cookies: each page gets a store of
    /// its own that goes with it.
    private struct PageWeb: UIViewRepresentable {
        let html: String
        let interactive: Bool
        let resized: (CGFloat) -> Void

        func makeCoordinator() -> Coordinator { Coordinator() }

        func makeUIView(context: Context) -> WKWebView {
            let config = WKWebViewConfiguration()
            config.websiteDataStore = .nonPersistent()
            let scripts = config.userContentController
            scripts.addUserScript(WKUserScript(source: PageScript.viewport, injectionTime: .atDocumentStart, forMainFrameOnly: true))
            scripts.addUserScript(WKUserScript(source: PageScript.height, injectionTime: .atDocumentStart, forMainFrameOnly: true))
            if !interactive {
                scripts.addUserScript(WKUserScript(source: PageScript.still, injectionTime: .atDocumentStart, forMainFrameOnly: true))
            }
            scripts.add(WeakHandler(context.coordinator), name: "height")
            let view = WKWebView(frame: .zero, configuration: config)
            view.navigationDelegate = context.coordinator
            view.isOpaque = false
            view.backgroundColor = .clear
            view.scrollView.isScrollEnabled = interactive
            view.isUserInteractionEnabled = interactive
            context.coordinator.resized = resized
            context.coordinator.shown = html
            view.loadHTMLString(html, baseURL: nil)
            return view
        }

        func updateUIView(_ view: WKWebView, context: Context) {
            context.coordinator.resized = resized
            guard context.coordinator.shown != html else { return }
            context.coordinator.shown = html
            view.loadHTMLString(html, baseURL: nil)
        }

        static func dismantleUIView(_ view: WKWebView, coordinator: Coordinator) {
            view.configuration.userContentController.removeScriptMessageHandler(forName: "height")
        }

        @MainActor
        final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
            var resized: (CGFloat) -> Void = { _ in }
            var shown = ""

            func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
                if let h = message.body as? Double, h.isFinite, h >= 0 { resized(CGFloat(h)) }
            }

            /// Only the page itself loads in its frame: a link opens in Safari, and a script sending it elsewhere is stopped.
            func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
                guard action.targetFrame?.isMainFrame ?? true, let url = action.request.url, url.absoluteString != "about:blank" else { return .allow }
                if action.navigationType == .linkActivated { await UIApplication.shared.open(url) }
                return .cancel
            }
        }

        /// Holds the coordinator weakly: the content controller keeps its handlers, which would keep the view alive.
        @MainActor
        final class WeakHandler: NSObject, WKScriptMessageHandler {
            weak var target: Coordinator?
            init(_ target: Coordinator) { self.target = target }

            func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
                target?.userContentController(controller, didReceive: message)
            }
        }
    }
#endif

/// The scripts a page runs in the chat.
enum PageScript {
    /// Reports the body's height, margins included, each time it changes. Not `scrollHeight`, which never drops below
    /// the viewport's height. A body that grew just as much as the viewport did is sized by it (`100vh`), and reporting
    /// that would grow its frame, the viewport and the body again without end.
    static let height = """
        (() => {
            let last = -1, viewport = innerHeight;
            const post = () => {
                const body = document.body;
                if (!body) return;
                const style = getComputedStyle(body);
                const height = Math.ceil(body.getBoundingClientRect().height + parseFloat(style.marginTop) + parseFloat(style.marginBottom));
                const tracks = last >= 0 && height - last === innerHeight - viewport && height >= innerHeight;
                if (height !== last && !tracks) {
                    last = height;
                    viewport = innerHeight;
                    webkit.messageHandlers.height.postMessage(height);
                }
            };
            addEventListener('DOMContentLoaded', () => {
                post();
                new ResizeObserver(post).observe(document.body);
            });
            addEventListener('load', post);
        })();
        """

    /// Lays a page out at the phone's width, not a desktop's 980 points scaled down, from before its first layout: one
    /// measured at 980 first reports a height its frame then can't drop back from. A page's own viewport comes later
    /// and wins.
    static let viewport = """
        const meta = document.createElement('meta');
        meta.name = 'viewport';
        meta.content = 'width=device-width, initial-scale=1';
        document.documentElement.appendChild(meta);
        """

    /// Hides the scrollbar of a page taller than its frame in the reply, which can't be scrolled there.
    static let still = "document.documentElement.style.overflow = 'hidden';"
}

/// Cards and links use the same read limit and include the same local assets.
enum PageText {
    static let max = 2 << 20

    @MainActor
    static func load(_ path: String, read: @MainActor @Sendable (String) async -> String?) async -> (html: String, complete: Bool)? {
        guard let html = await read(path), !Task.isCancelled else { return nil }
        return await PageAssets.inlined(html, at: path, read: read)
    }
}

/// A page written out to share as a file.
enum PageFile {
    /// `name` made safe for a file name and ending in .html; "page.html" when nothing of it is left.
    static func fileName(_ name: String) -> String {
        let kept = name.map { "/\\:*?\"<>|".contains($0) || $0.isNewline ? "-" : $0 }
        let base = String(kept).trimmingCharacters(in: .whitespaces)
        if base.isEmpty || base.allSatisfy({ $0 == "-" || $0 == "." }) { return "page.html" }
        return isHTMLName(base) ? base : base + ".html"
    }

    /// Writes `html` to a folder of its own under the temporary directory, so two pages with one name don't meet.
    static func write(_ html: String, named name: String) -> URL? {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("pages/\(UUID().uuidString)", isDirectory: true)
        let url = folder.appendingPathComponent(fileName(name))
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try html.write(to: url, atomically: true, encoding: .utf8)
            return url
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
    }

    /// Removes a page `write` made, with its folder, once nothing will share it.
    static func remove(_ url: URL?) {
        guard let folder = url?.deletingLastPathComponent() else { return }
        try? FileManager.default.removeItem(at: folder)
    }

    private static func isHTMLName(_ name: String) -> Bool {
        let lower = name.lowercased()
        return lower.hasSuffix(".html") || lower.hasSuffix(".htm")
    }
}
