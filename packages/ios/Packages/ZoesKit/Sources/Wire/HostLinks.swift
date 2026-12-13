public struct DirectLink: Codable, Hashable, Sendable {
    public var id: String
    public var sourceId: String
    public var targetId: String
    public var enabled: Bool
    public var lastUsed: Int64
}

public struct DirectLinkList: Codable, Hashable, Sendable {
    public var links: [DirectLink]
}

public struct DirectDestination: Codable, Hashable, Sendable {
    public var address: String
    public var port: Int
    public var user: String
    public var hostKey: String
}

public struct DirectLinkConfig: Codable, Hashable, Sendable {
    public var action: String
    public var id: String
    public var sourceId: String
    public var targetId: String
    public var sourceName: String?
    public var targetName: String?
    public var publicKey: String?
    public var destination: DirectDestination?
    public var policy: MachinePolicy?
}

public struct DirectLinkConfigure: Codable, Hashable, Sendable {
    public var config: DirectLinkConfig
}

public struct DirectLinkSet: Codable, Hashable, Sendable {
    public var sourceId: String
    public var targetId: String
    public var enabled: Bool
}

public struct DirectLinkConfigured: Codable, Hashable, Sendable {
    public var publicKey: String?
}
