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
