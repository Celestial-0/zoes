extension ClientMessage {
    public struct HandoffPreview: Codable, Hashable, Sendable {
        public var agentId: String
        public var provider: String
        public var model: String

        public init(agentId: String, provider: String, model: String) {
            self.agentId = agentId
            self.provider = provider
            self.model = model
        }
    }

    public struct Handoff: Codable, Hashable, Sendable {
        public var agentId: String
        public var provider: String
        public var model: String
        public var revision: String
        /// An empty string explicitly omits the proposed history.
        public var contextText: String
        public var text: String

        public init(agentId: String, provider: String, model: String, revision: String, contextText: String, text: String) {
            self.agentId = agentId
            self.provider = provider
            self.model = model
            self.revision = revision
            self.contextText = contextText
            self.text = text
        }
    }
}

public struct AgentHandoffPreview: Codable, Hashable, Sendable {
    public struct Preview: Codable, Hashable, Sendable {
        public var revision: String
        public var context: String
        public var account: String
        public var resume: Bool
        public var included: Int
        public var omitted: Int
        public var clipped: Int
        public var limit: Int
        public var redacted: Int
        public var excluded: Int
    }

    public var agentId: String
    public var preview: Preview
}

/// Only the provider change and its size accompany the user item, never the transferred history.
public struct HandoffChange: Codable, Hashable, Sendable {
    public var fromProvider: String
    public var toProvider: String
    public var from: String
    public var to: String
    public var edited: Bool?
    public var resume: Bool?
    public var bytes: Int
}
