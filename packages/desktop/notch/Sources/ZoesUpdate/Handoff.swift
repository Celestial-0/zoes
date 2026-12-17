import Foundation

struct Handoff {
    enum Phase: Equatable { case loading, covering, relaunching, finishing, gone }
    enum Effect: Equatable { case none, show, finish, dismiss, settleSwitch }

    private(set) var phase = Phase.loading
    /// macOS brings another app forward when the old one quits; that one isn't the user leaving.
    private var systemActivation = true

    static func timeout(_ phase: Phase) -> TimeInterval? {
        switch phase {
        case .loading: 3
        case .covering: 10
        case .relaunching: 12
        case .finishing: 4
        case .gone: nil
        }
    }

    mutating func rendered() -> Effect {
        phase == .loading ? go(.covering, .show) : .none
    }

    mutating func oldQuit() -> Effect {
        switch phase {
        case .covering: go(.relaunching, .none)
        case .loading: end()
        default: .none
        }
    }

    mutating func presented() -> Effect {
        phase == .covering || phase == .relaunching ? go(.finishing, .finish) : .none
    }

    mutating func end() -> Effect {
        phase == .gone ? .none : go(.gone, .dismiss)
    }

    mutating func timedOut(_ phase: Phase) -> Effect {
        phase == self.phase ? end() : .none
    }

    mutating func otherAppActivated(settled: Bool = false) -> Effect {
        switch phase {
        case .loading, .covering: return settled ? end() : .settleSwitch
        case .relaunching, .finishing:
            if !systemActivation { return end() }
            systemActivation = false
            return .none
        case .gone: return .none
        }
    }

    private mutating func go(_ next: Phase, _ effect: Effect) -> Effect {
        phase = next
        return effect
    }
}
