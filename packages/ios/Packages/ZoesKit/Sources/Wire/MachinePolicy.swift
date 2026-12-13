public struct MachinePolicy: Codable, Hashable, Sendable {
    public var machineId: String
    public var agentsFromOthers: String
    public var highestAccess: String
}

public struct MachinePolicyList: Codable, Hashable, Sendable {
    public var policies: [MachinePolicy]
}

public struct MachineRequest: Codable, Hashable, Sendable {
    public var machineId: String
    public var machineName: String
    public var action: String
    public var title: String
    public var projectId: String
    public var projectName: String
    public var access: String
    public var worktree: Bool
    public var bytes: Int?
    public var files: Int?
}

public struct MachinePolicySet: Codable, Hashable, Sendable {
    public var policy: MachinePolicy
}

public struct MachineTasks: Codable, Hashable, Sendable {
    public var machineId: String
    public var limit: Int
    public var throughMac: Bool
}
public struct MachineTasksList: Codable, Hashable, Sendable {
    public var items: [MachineTasks]
}
public struct MachineTasksSet: Codable, Hashable, Sendable {
    public var settings: MachineTasks
}

public struct TaskRequest: Codable, Hashable, Sendable {
    public var requestId: String
    public var caller: String
    public var projectId: String?
    public var machineId: String
    public var agent: String
    public var model: String?
    public var effort: String?
    public var title: String
    public var brief: String
}

public struct TaskResult: Codable, Hashable, Sendable {
    public var access: String?
    public var type: String
    public var requestId: String
    public var machineId: String
    public var machineName: String
    public var summary: String
    public var branch: String?
    public var error: String?
}

public struct TaskReply: Codable, Hashable, Sendable {
    public var result: TaskResult
}

public struct TaskBridge: Codable, Hashable, Sendable {
    public var enabled: Bool
}
