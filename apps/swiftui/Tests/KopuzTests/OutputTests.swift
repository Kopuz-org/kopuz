import KopuzProto
import Testing
@testable import Kopuz

@Test func audioRouteGlyphsAndWirelessIndicator() {
    #expect(Kopuz_V1_OutputKind.bluetooth.symbol == "headphones")
    #expect(Kopuz_V1_OutputKind.display.symbol == "tv")
    #expect(Kopuz_V1_OutputKind.wired.symbol == "cable.connector")
    let away: [Kopuz_V1_OutputKind] = [.bluetooth, .cast, .network, .airPlay]
    let allWireless = away.allSatisfy(\.wireless)
    #expect(allWireless)
    let local: [Kopuz_V1_OutputKind] = [.builtIn, .virtual, .aggregate, .wired, .display]
    let anyWireless = local.contains(where: \.wireless)
    #expect(!anyWireless)
}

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
