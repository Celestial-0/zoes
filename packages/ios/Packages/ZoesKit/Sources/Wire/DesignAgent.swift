import Foundation

/// A CSS viewport a page is laid out in before it is captured.
public struct DesignViewport: Codable, Hashable, Sendable {
    public var name: String
    public var width: Int
    public var height: Int
    public init(name: String, width: Int, height: Int) {
        self.name = name
        self.width = width
        self.height = height
    }
}

/// An element's bounds in CSS pixels, relative to the page's top left.
public struct DesignBox: Codable, Hashable, Sendable {
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double
    public init(x: Double, y: Double, width: Double, height: Double) {
        self.x = x
        self.y = y
        self.width = width
        self.height = height
    }
}

/// What a selector matched in one capture. `box` is set only for a unique match.
public struct DesignTargetMeasure: Codable, Hashable, Sendable {
    public var selector: String
    public var matches: Int
    public var box: DesignBox?
    public init(selector: String, matches: Int, box: DesignBox? = nil) {
        self.selector = selector
        self.matches = matches
        self.box = box
    }
}

/// One viewport's PNG: a file on the computer the desktop runs on, not bytes on the socket.
public struct DesignCapture: Codable, Hashable, Sendable {
    public var viewport: DesignViewport
    public var path: String
    public var pixelWidth: Int
    public var pixelHeight: Int
    public var targets: [DesignTargetMeasure]?
    public init(viewport: DesignViewport, path: String, pixelWidth: Int, pixelHeight: Int, targets: [DesignTargetMeasure]? = nil) {
        self.viewport = viewport
        self.path = path
        self.pixelWidth = pixelWidth
        self.pixelHeight = pixelHeight
        self.targets = targets
    }
}

/// Asks the desktop presenting a design to capture a revision in each viewport and measure the targets.
public struct DesignReview: Codable, Hashable, Sendable {
    public var agentId: String
    public var designId: String
    public var contentRev: Int
    public var viewports: [DesignViewport]
    public var targets: [String]?
    /// Unix milliseconds.
    public var deadline: Int
    public init(agentId: String, designId: String, contentRev: Int, viewports: [DesignViewport], targets: [String]? = nil, deadline: Int) {
        self.agentId = agentId
        self.designId = designId
        self.contentRev = contentRev
        self.viewports = viewports
        self.targets = targets
        self.deadline = deadline
    }
}

/// Drops the review the frame's id names; it has no answer.
public struct DesignReviewCancel: Codable, Hashable, Sendable {
    public init() {}
}

public struct DesignTarget: Codable, Hashable, Sendable {
    public var selector: String
    public init(selector: String) { self.selector = selector }
}

/// What an agent is doing to a design right now. Transient: never replayed. `seq` grows within an operation.
public struct DesignActivity: Codable, Hashable, Sendable {
    public var hostId: String
    public var designId: String
    public var contentRev: Int
    public var agentId: String
    public var operationId: String
    public var seq: Int
    /// `inspect`, `edit`, `saved`, `done`, `failed` or `cancelled`; the last three end the operation.
    public var phase: String
    public var target: DesignTarget?
    public init(
        hostId: String, designId: String, contentRev: Int, agentId: String, operationId: String, seq: Int, phase: String,
        target: DesignTarget? = nil
    ) {
        self.hostId = hostId
        self.designId = designId
        self.contentRev = contentRev
        self.agentId = agentId
        self.operationId = operationId
        self.seq = seq
        self.phase = phase
        self.target = target
    }
}

extension ClientMessage {
    /// Binds an agent's chat to a design; the ack carries `designId` and `contentRev`.
    public struct DesignBind: Codable, Hashable, Sendable {
        public var designId: String
        public var agentId: String
        public init(designId: String, agentId: String) {
            self.designId = designId
            self.agentId = agentId
        }
    }

    /// Answers `design.review`. `contentRev` is the revision looked at: the one asked for when `ok`, the one held when `stale`.
    public struct DesignReviewResult: Codable, Hashable, Sendable {
        public enum Status: String, Codable, Hashable, Sendable {
            case ok, unavailable, stale
        }

        public var status: Status
        public var designId: String
        public var contentRev: Int
        /// Explains `unavailable`.
        public var reason: String?
        public var captures: [DesignCapture]?
        public init(status: Status, designId: String, contentRev: Int, reason: String? = nil, captures: [DesignCapture]? = nil) {
            self.status = status
            self.designId = designId
            self.contentRev = contentRev
            self.reason = reason
            self.captures = captures
        }
    }
}
