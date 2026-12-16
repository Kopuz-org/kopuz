import KopuzProto
import Testing
@testable import Kopuz

@Test @MainActor func stationFilterSearchesAllVisibleFields() {
    var station = Station()
    station.name = "Evening Mix"
    station.description_p = "A coastal station"
    station.tags = ["Jazz", "Chill"]
    station.streams = [.with { $0.name = "High Quality" }]
    for term in ["", "eVeNiNg", "COAST", "jazz", "HIGH quality"] {
        #expect(station.matches(term))
    }
    #expect(!station.matches("other station"))
}
