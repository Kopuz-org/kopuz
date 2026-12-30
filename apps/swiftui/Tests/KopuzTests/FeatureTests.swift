import AppKit
import Foundation
import KopuzProto
import SwiftUI
import Testing
@testable import Kopuz

private func line(_ start: UInt64, end: UInt64? = nil, backing: Bool = false) -> Kopuz_V1_LyricLine {
    .with {
        $0.startMs = start
        if let end { $0.endMs = end }
        $0.background = backing
    }
}

@Test func backingVocalsLightUpWithoutTakingOverTheMainLine() {
    let cues = LyricCues([line(1000), line(1500, end: 2500, backing: true), line(3000), line(3500, backing: true), line(5000)])
    #expect(cues.active(at: 500) == nil)
    #expect(cues.active(at: 2000) == 0)
    #expect(cues.backing(at: 2000) == [1])
    #expect(cues.backing(at: 2500).isEmpty)
    #expect(cues.active(at: 4000) == 2)
    #expect(cues.backing(at: 4999) == [3])
    #expect(cues.backing(at: 5000).isEmpty)
    let early = LyricCues([line(0, end: 800, backing: true), line(1000)])
    #expect(early.active(at: 500) == nil)
    #expect(early.backing(at: 500) == [0])
    #expect(abs((cues.wait(at: 2, speed: 1) ?? 0) - 0.5) < 0.001)
    #expect(abs((cues.wait(at: 2, speed: 2) ?? 0) - 0.25) < 0.001)
    #expect(cues.wait(at: 6, speed: 1) == nil)
}

@Test func lyricsThatAreAllBackingStillFollowTheSong() {
    let cues = LyricCues([line(1000, backing: true), line(2000, backing: true)])
    #expect(cues.active(at: 2100) == 1)
    #expect(cues.backing(at: 2100).isEmpty)
}

@Test func sponsorsAreSkippedOnlyInsideTheSongTheyWereListedFor() {
    let segments: [Kopuz_V1_SponsorSegments.Segment] = [
        .with { $0.startMs = 10_000; $0.endMs = 20_000 },
        .with { $0.startMs = 95_000; $0.endMs = 100_400 },
        .with { $0.startMs = 50_000; $0.endMs = 130_000 }
    ]
    #expect(SponsorSkip.current(segments, at: 9_999, duration: 100_000) == nil)
    #expect(SponsorSkip.current(segments, at: 10_000, duration: 100_000) == 0)
    #expect(SponsorSkip.current(segments, at: 19_900, duration: 100_000) == nil)
    #expect(SponsorSkip.current(segments, at: 60_000, duration: 100_000) == nil)
    #expect(SponsorSkip.current(segments, at: 96_000, duration: 100_000) == 1)
    #expect(SponsorSkip.current(segments, at: 10_000, duration: 0) == nil)
}

@Test @MainActor func eachCreditedArtistLinksItsOwnName() {
    let billing = "Ann & Annabel feat. Zed"
    let links = ArtistLinks.links(in: billing, credits: [("1", "Ann"), ("2", "Annabel"), ("", "Zed"), ("4", "Nobody")])
    #expect(links.map { String(billing[$0.range]) } == ["Ann", "Annabel"])
    #expect(links.map(\.key) == ["1", "2"])
}

@Test @MainActor func aNameInsideAnArtistWithoutAPageIsNotLinked() {
    let billing = "Annabel & Ann feat. Zed"
    let links = ArtistLinks.links(in: billing, credits: [("1", "Ann"), ("", "Annabel"), ("3", "Zed")])
    #expect(links.map(\.key) == ["1", "3"])
    #expect(links.first.map { billing.distance(from: billing.startIndex, to: $0.range.lowerBound) } == 10)
}

@Test func aSponsorAtTheEndNeverSkipsBackwards() {
    let segments: [Kopuz_V1_SponsorSegments.Segment] = [.with { $0.startMs = 95_000; $0.endMs = 100_000 }]
    #expect(SponsorSkip.landing(100_000, duration: 100_000) == 98_000)
    #expect(SponsorSkip.landing(20_000, duration: 100_000) == 20_000)
    #expect(SponsorSkip.current(segments, at: 95_000, duration: 100_000) == 0)
    #expect(SponsorSkip.current(segments, at: 98_500, duration: 100_000) == nil)
}

@Test @MainActor func pinsStayWithTheirSource() {
    let pin = Pins.Pin(kind: .album, id: "1", name: "A")
    let list: [[String: Any]] = [
        ["kind": "album", "id": "1", "name": "A", "source": "other"],
        ["kind": "album", "id": "1", "name": "A"],
        ["kind": "artist", "id": "1", "name": "B", "source": "mine"]
    ]
    let removed = Pins.changed(list, pin: pin, source: "mine", adding: false)
    #expect(removed.map { $0["source"] as? String } == ["other", "mine"])
    let added = Pins.changed(removed, pin: pin, source: "mine", adding: true)
    #expect(added.count == 3)
    #expect(added.last?["source"] as? String == "mine")
    #expect(Pins.Pin(kind: .album, id: "1", name: "A").belongs(to: "any"))
    #expect(!Pins.Pin(kind: .album, id: "1", name: "A", source: "other").belongs(to: "mine"))
}

@Test func speedDialPagesCoverEveryPickOnce() {
    for (count, perPage) in [(0, 9), (1, 3), (8, 9), (9, 9), (26, 9), (27, 9), (27, 12)] {
        let pages = SpeedDial.pages(perPage: perPage, count: count)
        let shown = (0..<pages).flatMap { Array(SpeedDial.range(page: $0, perPage: perPage, count: count)) }
        #expect(shown == Array(0..<count))
        #expect(pages == 1 || !SpeedDial.range(page: pages - 1, perPage: perPage, count: count).isEmpty)
    }
}

@Test @MainActor func speedDialDropsRepeatsAndNamelessSongs() {
    let song = Track.with { $0.key = "a"; $0.title = "A" }
    let nameless = Track.with { $0.key = "b"; $0.title = " " }
    let album = Album.with { $0.id = "a"; $0.title = "A" }
    let history = CatalogItem.with { $0.kind = .track; $0.track = song }
    let picks = SpeedDial.picks(history: [history], recents: [song, nameless], suggestions: [song], albums: [album, album])
    #expect(picks.map(\.id) == ["t:a", "a:a"])
}

@Test func snowFallsOnlyAtChristmas() throws {
    let calendar = Calendar(identifier: .gregorian)
    func festive(_ month: Int, _ day: Int) throws -> Bool {
        SnowOverlay.festive(try #require(calendar.date(from: DateComponents(year: 2026, month: month, day: day, hour: 12))))
    }
    #expect(try festive(12, 24))
    #expect(try festive(12, 25))
    #expect(try !festive(12, 23))
    #expect(try !festive(12, 26))
    #expect(try !festive(11, 25))
}

@Test @MainActor func aPinAndUnpinThatBothFailLeaveNothingBehind() {
    let pin = Pins.Pin(kind: .album, id: "1", name: "A")
    let other = Pins.Pin(kind: .album, id: "1", name: "A", source: "other")
    let add = Pins.Change(pin: pin, source: "mine", adding: true)
    let remove = Pins.Change(pin: pin, source: "mine", adding: false)
    let added = add.applied(to: [other])
    #expect(added.map(\.source) == ["other", "mine"])
    #expect(add.applied(to: added) == added)
    #expect(remove.applied(to: added) == [other])
    #expect(remove.applied(to: [other]) == [other])
}

@Test func pluginPermissionsAreNotShownAsHosts() {
    let added = ["api.example.com", "$library:read", "$server", "$playback:control"]
    #expect(PluginGrant.hosts(in: added) == ["api.example.com", "$server"])
}

@Test func aListSurvivesAReconnectOnlyWhileItIsStillQueued() {
    func queue(_ keys: [String]) -> Kopuz_V1_QueueSnapshot {
        .with { $0.items = keys.map { key in .with { $0.key = key } } }
    }
    #expect(queue(["b", "a", "added"]).stillHolds(["a", "b"]))
    #expect(!queue(["a", "other"]).stillHolds(["a", "b"]))
    #expect(!queue([]).stillHolds(["a"]))
    var playlist = queue(["a", "b"])
    playlist.context = .playlist("1")
    #expect(!playlist.stillHolds(["a", "b"]))
}

@Test @MainActor func clicksOnNowPlayingDoNotReachThePageBehind() async throws {
    final class Clicks { var count = 0 }
    final class Behind: NSView {
        var clicks: Clicks?
        override func mouseDown(with event: NSEvent) { clicks?.count += 1 }
        override func rightMouseDown(with event: NSEvent) { clicks?.count += 1 }
        override func scrollWheel(with event: NSEvent) { clicks?.count += 1 }
    }
    struct Page: NSViewRepresentable {
        let clicks: Clicks
        func makeNSView(context: Context) -> Behind { Behind() }
        func updateNSView(_ view: Behind, context: Context) { view.clicks = clicks }
    }
    func clicks(covered: Bool) async throws -> Int {
        let clicks = Clicks()
        let size = NSRect(x: 0, y: 0, width: 1200, height: 800)
        let window = NSWindow(contentRect: size, styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: Page(clicks: clicks)
            .onTapGesture { clicks.count += 1 }
            .overlay { if covered { NowPlayingView() } }
            .frame(width: size.width, height: size.height))
        window.contentView?.layoutSubtreeIfNeeded()
        try await Task.sleep(for: .milliseconds(100))
        for spot in [CGPoint(x: 20, y: 400), CGPoint(x: 600, y: 70), CGPoint(x: 1180, y: 400)] {
            for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp, .rightMouseDown, .rightMouseUp] {
                let event = try #require(NSEvent.mouseEvent(
                    with: type, location: spot, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                    windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
                ))
                window.sendEvent(event)
            }
        }
        try await Task.sleep(for: .milliseconds(100))
        window.close()
        return clicks.count
    }
    #expect(try await clicks(covered: false) > 0)
    #expect(try await clicks(covered: true) == 0)
}

@Test func droppedTextIsNotTakenForARemoteSong() {
    let songs = DraggedSongs()
    let indexed = Kopuz_V1_TrackInfo.with { $0.key = "42" }
    #expect(songs.begin("remote") == "remote")
    #expect(songs.tracks(["remote", "42", "hello"], found: [indexed], remote: true).map(\.key) == ["remote", "42"])
    #expect(songs.tracks(["remote", "42"], found: [indexed], remote: false).map(\.key) == ["42"])
}
