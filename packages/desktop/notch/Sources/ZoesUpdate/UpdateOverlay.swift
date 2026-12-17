import AppKit
import QuartzCore

@main
@MainActor
final class UpdateOverlay: NSObject {
    private let panel: NSPanel
    private let scene: OpaquePointer
    private let reduced: Bool
    private let status = NSTextField(labelWithString: "Updating Zoes")
    private let indicator = CAGradientLayer()
    private let mark = CAShapeLayer()
    private let mint = NSColor(red: 0.55, green: 0.91, blue: 0.8, alpha: 1).cgColor
    private var start: TimeInterval = 0
    private var ready = TimeInterval.infinity
    private var stopDrawing: (() -> Void)?
    private var handoff = Handoff()
    private var armed: Handoff.Phase?
    private let renderer = DispatchQueue(label: "render", qos: .userInteractive)
    private var rendering = false
    private var faded = false
    private var drawn = false

    static func main() {
        let args = Array(CommandLine.arguments.dropFirst())
        guard args.count == 6, let x = Double(args[2]), let y = Double(args[3]),
              let w = Double(args[4]), let h = Double(args[5]) else { return }
        NSApplication.shared.setActivationPolicy(.accessory)
        let overlay = UpdateOverlay(frame: CGRect(x: x, y: y, width: w, height: h), reduced: args[1] == "true")
        overlay.listen(version: args[0])
        overlay.armDeadline()
        overlay.apply(overlay.handoff.rendered())
        NSApp.run()
    }

    private init(frame: CGRect, reduced: Bool) {
        panel = NSPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        self.reduced = reduced
        let metal = CAMetalLayer()
        metal.isOpaque = false
        metal.contentsScale = panel.backingScaleFactor
        metal.cornerRadius = 12
        metal.masksToBounds = true
        let view = NSView(frame: CGRect(origin: .zero, size: frame.size))
        view.layer = metal
        view.wantsLayer = true
        panel.contentView = view
        guard let scene = scene_create(Unmanaged.passUnretained(metal).toOpaque(), Float(frame.width), Float(frame.height), Float(metal.contentsScale)) else { exit(0) }
        self.scene = scene
        super.init()
        addStatus(to: view)
        panel.level = .floating
        panel.collectionBehavior = [.fullScreenAuxiliary, .ignoresCycle]
        panel.hidesOnDeactivate = false
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] event in
            guard let self, event.window === self.panel else { return event }
            self.apply(self.handoff.end())
            return nil
        }
        // Non-opaque, so the new window under it isn't occluded and keeps drawing frames.
        panel.isOpaque = false
        panel.backgroundColor = .clear
    }

    private func addStatus(to view: NSView) {
        let badge = CAGradientLayer()
        badge.frame = CGRect(x: view.bounds.midX - 83, y: view.bounds.height * 0.67 - 21, width: 166, height: 42)
        badge.colors = [NSColor(red: 0.125, green: 0.122, blue: 0.165, alpha: 1).cgColor, NSColor(red: 0.21, green: 0.2, blue: 0.27, alpha: 1).cgColor]
        badge.cornerRadius = 21
        badge.borderWidth = 1
        badge.borderColor = NSColor.white.withAlphaComponent(0.1).cgColor
        badge.shadowOpacity = 0.3
        badge.shadowRadius = 10
        view.layer?.addSublayer(badge)
        status.font = .systemFont(ofSize: 14, weight: .medium)
        status.textColor = .white
        status.alignment = .center
        status.frame = CGRect(x: badge.frame.minX + 39, y: badge.frame.midY - 9, width: 113, height: 18)
        view.addSubview(status)
        indicator.frame = CGRect(x: 22, y: 13, width: 16, height: 16)
        indicator.type = .conic
        indicator.startPoint = CGPoint(x: 0.5, y: 0.5)
        indicator.endPoint = CGPoint(x: 1, y: 1)
        indicator.colors = [NSColor.clear.cgColor, NSColor(red: 0.66, green: 0.61, blue: 0.95, alpha: 1).cgColor,
                            mint]
        mark.frame = indicator.bounds
        mark.path = CGPath(ellipseIn: mark.bounds.insetBy(dx: 2, dy: 2), transform: nil)
        mark.strokeColor = NSColor.white.cgColor
        mark.fillColor = nil
        mark.lineWidth = 2
        mark.lineCap = .round
        indicator.mask = mark
        badge.addSublayer(indicator)
        if !reduced {
            let spin = CABasicAnimation(keyPath: "transform.rotation.z")
            spin.toValue = -2 * Double.pi
            spin.duration = 0.78
            spin.repeatCount = .infinity
            indicator.add(spin, forKey: "spin")
        }
    }

    @objc private func draw() {
        let time = CACurrentMediaTime() - start
        let sinceReady = time - ready
        let sweep = max(0, (sinceReady - 0.28) / 1.1)
        if sweep >= 1 {
            apply(handoff.end())
            return
        }
        render(time: reduced ? 0 : Float(time), sinceReady: Float(sinceReady), sweep: Float(sweep))
        guard sinceReady >= 0 else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if indicator.colors != nil {
            indicator.removeAllAnimations()
            let check = CGMutablePath()
            check.addLines(between: [CGPoint(x: 1, y: 8), CGPoint(x: 6, y: 3), CGPoint(x: 15, y: 14)])
            mark.path = check
            indicator.backgroundColor = mint
            indicator.colors = nil
            status.stringValue = "Zoes updated"
        }
        status.alphaValue = min(1, max(0, 1 - (sweep - 0.12) / 0.22))
        indicator.superlayer?.opacity = Float(status.alphaValue)
        CATransaction.commit()
    }

    // Off the main thread: waiting there for a drawable holds up AppKit's callbacks, the ready byte's included.
    private func render(time: Float, sinceReady: Float, sweep: Float) {
        guard !rendering else { return }
        rendering = true
        nonisolated(unsafe) let scene = scene
        renderer.async {
            let drawn = scene_draw(scene, time, sinceReady, sweep)
            DispatchQueue.main.async {
                self.rendering = false
                guard drawn else { return self.apply(self.handoff.end()) }
                if !self.drawn {
                    self.drawn = true
                    self.confirmCover()
                }
            }
        }
    }

    private func listen(version: String) {
        guard let id = Bundle.main.bundleIdentifier else { exit(0) }
        let name = Notification.Name("\(id).presented")
        DistributedNotificationCenter.default().addObserver(self, selector: #selector(presented), name: name, object: version,
                                                            suspensionBehavior: .deliverImmediately)
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(activated), name: NSWorkspace.didActivateApplicationNotification, object: nil)
        // A byte means the install was cancelled. EOF means the old process exited.
        Thread {
            var byte: UInt8 = 0
            let stayed = read(STDIN_FILENO, &byte, 1) == 1
            DispatchQueue.main.async { self.apply(stayed ? self.handoff.end() : self.handoff.oldQuit()) }
        }.start()
    }

    private func armDeadline() {
        let phase = handoff.phase
        guard phase != armed, let limit = Handoff.timeout(phase) else { return }
        armed = phase
        DispatchQueue.main.asyncAfter(deadline: .now() + limit) { self.apply(self.handoff.timedOut(phase)) }
    }

    private func apply(_ effect: Handoff.Effect) {
        defer { armDeadline() }
        switch effect {
        case .none:
            break
        case .show:
            panel.alphaValue = 0
            panel.orderFrontRegardless()
            start = CACurrentMediaTime()
            draw()
            if !reduced {
                if #available(macOS 14, *), let link = panel.contentView?.displayLink(target: self, selector: #selector(draw)) {
                    link.add(to: .main, forMode: .common)
                    stopDrawing = { link.invalidate() }
                } else {
                    let timer = Timer.scheduledTimer(timeInterval: 1.0 / 60, target: self, selector: #selector(draw), userInfo: nil, repeats: true)
                    stopDrawing = { timer.invalidate() }
                }
            }
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.2
                panel.animator().alphaValue = 1
            } completionHandler: {
                DispatchQueue.main.async {
                    self.faded = true
                    self.confirmCover()
                }
            }
        case .finish:
            if reduced {
                apply(handoff.end())
            } else {
                ready = max(1.45, CACurrentMediaTime() - start)
            }
        case .dismiss:
            stopDrawing?()
            guard panel.isVisible else { exit(0) }
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0.15
                panel.animator().alphaValue = 0
            } completionHandler: {
                exit(0)
            }
        case .settleSwitch:
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                guard !self.isZoes(NSWorkspace.shared.frontmostApplication) else { return }
                self.apply(self.handoff.otherAppActivated(settled: true))
            }
        }
    }

    /// Tells Zoes the cover is up, once it has faded in and drawn a frame.
    private func confirmCover() {
        guard faded, drawn, handoff.phase == .covering else { return }
        try? FileHandle.standardOutput.write(contentsOf: Data([1]))
    }

    @objc private func presented(_ notification: Notification) {
        apply(handoff.presented())
    }

    @objc private func activated(_ notification: Notification) {
        let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
        guard let app, !isZoes(app) else { return }
        apply(handoff.otherAppActivated())
    }

    private func isZoes(_ app: NSRunningApplication?) -> Bool {
        guard let app else { return false }
        if app.processIdentifier == getpid() { return true }
        return app.bundleIdentifier.map { "\($0).update" == Bundle.main.bundleIdentifier } ?? false
    }
}
