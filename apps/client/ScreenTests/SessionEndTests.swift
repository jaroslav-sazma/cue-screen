import Testing

struct SessionEndTests {
    @Test(arguments: [
        (UInt32(0), SessionEnd.disconnected),
        (4, .keyChanged),
        (5, .wrongCredentials),
        (6, .notPermitted),
        (7, .notTheMac),
        (8, .declined),
        (9, .misunderstood),
        (11, .connectionLost),
        (12, .misunderstood),
        (14, .notOffered),
        (100, .unreachable),
        (101, .timedOut),
        (102, .connectionLost),
        (104, .keyNotTrusted),
        (105, .fellBehind),
        (106, .internalError),
        (107, .endedAtTheMac),
        (108, .notFound),
        (13, .failed(code: 13)),
    ])
    func codesReadAsReasons(code: UInt32, reason: SessionEnd) {
        #expect(SessionEnd(code: code) == reason)
    }

    @Test func onlyWhatTheUserDidNotChooseIsAnError() {
        #expect(!SessionEnd.disconnected.isError)
        #expect(!SessionEnd.keyNotTrusted.isError)
        #expect(SessionEnd.wrongCredentials.isError)
    }
}
