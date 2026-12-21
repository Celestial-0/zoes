public struct MoveHeld: Codable, Hashable, Sendable {
    public var id: String
    public var text: String
}

public struct SessionMove: Codable, Hashable, Sendable {
    public var requestId: String
    public var agentId: String
    public var machineId: String
    public var machineName: String
    public var sourceMachine: String
    public var sourceName: String
    public var sourcePath: String
    public var provider: String
    public var state: String
    public var step: String
    public var commits: Int
    public var files: Int
    public var bytes: Int64
    public var newAgentId: String?
    public var newPath: String?
    public var reason: String?
    public var detail: String?
    public var movedAt: Int64?
    public var summaryOnly: Bool
    public var canDelete: Bool
    public var oldDeleted: Bool
    public var needsConfirm: Bool
    public var held: [MoveHeld]
    public var askedBy: String
    public var allowedBy: String
}

public struct SessionMoveList: Codable, Hashable, Sendable { public var moves: [SessionMove] }
public struct SessionMoveUpdate: Codable, Hashable, Sendable { public var move: SessionMove }
public struct SessionMoveStart: Codable, Hashable, Sendable {
    public var requestId: String
    public var agentId: String
    public var machineId: String
    public var now: Bool
    public var files: [String]?
    public var worktree: String?
    public var into: String?
    public var copy: Bool?
}
public struct SessionMoveID: Codable, Hashable, Sendable { public var requestId: String }
public struct SessionMoveDelete: Codable, Hashable, Sendable {
    public var requestId: String
    public var force: Bool
}
