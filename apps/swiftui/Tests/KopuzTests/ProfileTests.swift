import KopuzProto
import Testing
@testable import Kopuz

@Test func listeningBucketsIncludeSilentDaysAndBoundLongHistories() {
    let rows: [Kopuz_V1_DayPlays] = [
        .with { $0.day = 1; $0.plays = 5 }, .with { $0.day = 2; $0.plays = 2 },
        .with { $0.day = 366; $0.plays = 3 }, .with { $0.day = 367; $0.plays = 1 }
    ]
    #expect(ListeningBucket.grouped(rows, days: 1, today: 366).isEmpty)
    #expect(ListeningBucket.grouped(rows, days: 3, today: 366).map(\.plays) == [0, 0, 3])
    let year = ListeningBucket.grouped(rows, days: 365, today: 366)
    #expect(year.count <= 60)
    #expect(year.map(\.plays).reduce(0, +) == 5)
    let all = ListeningBucket.grouped(rows, days: 0, today: 366)
    #expect(all.first?.plays == 7)
    #expect(all.last?.plays == 3)
}

@Test @MainActor func syncReportsPrerequisitesBeforeProgress() {
    var status = Kopuz_V1_HubSyncStatus()
    status.pendingOps = 3
    let describe = AccountSettings.summary
    #expect(describe(false, false, false, status) == fluent("hub_sync_status_off"))
    #expect(describe(true, true, false, status) == fluent("hub_key_needed"))
    #expect(describe(true, true, true, status) == fluent("hub_sync_status_pending", ["count": "3"]))
    status.syncing = true
    #expect(describe(true, true, true, status) == fluent("hub_sync_status_syncing"))
}
