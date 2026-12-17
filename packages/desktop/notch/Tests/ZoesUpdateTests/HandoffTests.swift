@testable import ZoesUpdate
import XCTest

final class HandoffTests: XCTestCase {
    func covering() -> Handoff {
        var handoff = Handoff()
        XCTAssertEqual(handoff.rendered(), .show)
        return handoff
    }

    func relaunching() -> Handoff {
        var handoff = covering()
        XCTAssertEqual(handoff.oldQuit(), .none)
        return handoff
    }

    func testTheCoverFinishesOnlyWhenTheNewVersionHasPresented() {
        var handoff = relaunching()
        XCTAssertEqual(handoff.phase, .relaunching)
        XCTAssertEqual(handoff.presented(), .finish)
        XCTAssertEqual(handoff.end(), .dismiss)
        XCTAssertEqual(handoff.phase, .gone)
    }

    func testAPresentedSignalBeforeTheCoverShowsIsIgnored() {
        var handoff = Handoff()
        XCTAssertEqual(handoff.presented(), .none)
        XCTAssertEqual(handoff.phase, .loading)
    }

    func testTheOldAppStayingDismissesTheCover() {
        var handoff = covering()
        XCTAssertEqual(handoff.end(), .dismiss)
        XCTAssertEqual(handoff.presented(), .none)
    }

    func testTheOldAppQuittingBeforeTheCoverRendersDismissesIt() {
        var handoff = Handoff()
        XCTAssertEqual(handoff.oldQuit(), .dismiss)
    }

    func testEachPhaseTimesOutAndALateDeadlineForAnEarlierPhaseDoesNothing() {
        for phase in [Handoff.Phase.loading, .covering, .relaunching, .finishing] {
            XCTAssertNotNil(Handoff.timeout(phase))
        }
        XCTAssertNil(Handoff.timeout(.gone))
        var handoff = relaunching()
        XCTAssertEqual(handoff.timedOut(.covering), .none)
        XCTAssertEqual(handoff.timedOut(.relaunching), .dismiss)
    }

    func testTheNewVersionNeverPresentingEndsAtTheRelaunchDeadline() {
        var handoff = relaunching()
        XCTAssertEqual(handoff.timedOut(.relaunching), .dismiss)
        XCTAssertEqual(handoff.presented(), .none)
    }

    func testSwitchingAppsWhileTheOldAppRunsDismissesOnceSettled() {
        var handoff = covering()
        XCTAssertEqual(handoff.otherAppActivated(), .settleSwitch)
        XCTAssertEqual(handoff.otherAppActivated(settled: true), .dismiss)
    }

    func testTheAppMacOSActivatesAsTheOldAppQuitsKeepsTheCover() {
        var handoff = covering()
        XCTAssertEqual(handoff.otherAppActivated(), .settleSwitch)
        XCTAssertEqual(handoff.oldQuit(), .none)
        XCTAssertEqual(handoff.otherAppActivated(settled: true), .none)
        XCTAssertEqual(handoff.presented(), .finish)
    }

    func testOnlyTheFirstActivationAfterTheOldAppQuitsIsForgiven() {
        var handoff = relaunching()
        XCTAssertEqual(handoff.otherAppActivated(), .none)
        XCTAssertEqual(handoff.otherAppActivated(), .dismiss)
    }

    func testEndingTwiceDismissesOnce() {
        var handoff = covering()
        XCTAssertEqual(handoff.end(), .dismiss)
        XCTAssertEqual(handoff.end(), .none)
        XCTAssertEqual(handoff.otherAppActivated(), .none)
    }
}
