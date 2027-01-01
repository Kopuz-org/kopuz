import KopuzProto
import Testing
@testable import Kopuz

@Test func outputPairingRequestsKeepLeadingZerosAndOmitTheFirstCode() throws {
    let start = try #require(PairingStep.start.request(for: "tv"))
    #expect(start.deviceID == "tv")
    #expect(!start.hasCode)
    let finish = try #require(PairingStep.submit("0042").request(for: "tv"))
    #expect(finish.deviceID == start.deviceID)
    #expect(finish.hasCode && finish.code == "0042")
    #expect(PairingStep.submit("").request(for: "tv") == nil)
    #expect(PairingStep.submit("12a").request(for: "tv") == nil)
    #expect(PairingStep.enter.request(for: "tv") == nil)
    #expect(PairingStep.failed("Try again").request(for: "tv") == nil)
}
