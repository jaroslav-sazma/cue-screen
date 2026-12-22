import Testing

struct GestureTapPolicyTests {
    @Test func theTapRunsOnlyWithTheSettingThePermissionAndAFullScreenKeyWindow() {
        func wants(_ enabled: Bool, _ trusted: Bool, _ fullScreen: Bool) -> Bool {
            GestureTapPolicy.wantsTap(
                enabled: enabled, trusted: trusted, keyWindowInFullScreen: fullScreen)
        }
        #expect(wants(true, true, true))
        #expect(!wants(false, true, true))
        #expect(!wants(true, false, true))
        #expect(!wants(true, true, false))
    }

    @Test func theSettingsNameTheFirstProblem() {
        func problem(
            enabled: Bool = true, trusted: Bool = true, denied: Bool = false, failed: Bool = false,
            granted: Bool = false
        ) -> GestureTapProblem? {
            GestureTapPolicy.problem(
                enabled: enabled, trusted: trusted, inputMonitoringDenied: denied, failed: failed,
                grantedWhileRunning: granted)
        }
        #expect(problem() == nil)
        #expect(problem(enabled: false, trusted: false, denied: true, failed: true) == nil)
        #expect(problem(trusted: false, denied: true, failed: true) == .notTrusted)
        #expect(problem(denied: true, failed: true) == .inputMonitoringDenied)
        #expect(problem(failed: true) == .failed)
        #expect(problem(granted: true) == nil, "the tap was created after the permission came")
        #expect(problem(enabled: false, failed: true, granted: true) == nil)
        #expect(problem(trusted: false, failed: true, granted: true) == .notTrusted)
        #expect(problem(denied: true, failed: true, granted: true) == .inputMonitoringDenied)
    }

    @Test func aTapThatFailsAfterThePermissionCameWhileRunningAsksForARelaunch() {
        let problem = GestureTapPolicy.problem(
            enabled: true, trusted: true, inputMonitoringDenied: false, failed: true,
            grantedWhileRunning: true)
        #expect(problem == .needsRelaunch)
    }
}
