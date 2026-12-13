import Foundation
import KopuzProto
import Testing
@testable import Kopuz

@Test @MainActor func sleepTimerFollowsSongChanges() {
    var pauses = 0
    let timer = SleepTimer { pauses += 1 }
    timer.set(.endOfTrack, track: nil)
    timer.update(track: "one")
    timer.update(track: "one")
    #expect(pauses == 0)
    timer.update(track: "two")
    timer.update(track: nil)
    #expect(pauses == 1)
    #expect(timer.choice == nil)
    timer.set(.minutes(5), track: "two")
    #expect(timer.deadline != nil)
    timer.set(nil, track: nil)
    #expect(timer.deadline == nil)
    timer.update(track: "three")
    #expect(pauses == 1)
}

@Test func playlistInputsPreserveRelativePathsAndUnicode() {
    let url = URL(fileURLWithPath: "/Music/Lists/Çağrı.M3U8")
    let input = PlaylistInput(url: url, data: Data("\u{feff}#EXTM3U\n../one.wav".utf8))
    #expect(input == .file(.with {
        $0.name = "Çağrı"
        $0.m3U = "#EXTM3U\n../one.wav"
        $0.baseDir = "/Music/Lists"
    }))
    let csv = PlaylistInput(url: URL(fileURLWithPath: "/Lists/Artists.CSV"), data: Data("Artist,Title".utf8))
    #expect(csv == .external(.with { $0.csv = .with {
        $0.name = "Artists"
        $0.text = "Artist,Title"
    } }))
}

@Test @MainActor func jobSnapshotExcludesFinishedAndKeepsUnknownTotals() {
    let jobs = Daemon.runningJobs(in: .with {
        $0.jobs = [
            .with { $0.id = "a"; $0.state = .finished },
            .with { $0.id = "b"; $0.state = .cancelled },
            .with { $0.id = "c"; $0.state = .running; $0.current = 5; $0.kind = .scan },
        ]
    })
    #expect(Set(jobs.keys) == ["c"])
    #expect(jobs["c"]?.current == 5)
    #expect(jobs["c"]?.hasTotal == false)
}

@Test @MainActor func navigationLeavesSearchAndPlayer() {
    let shell = Shell()
    shell.query = "artist"
    shell.open(.playlist("1"))
    shell.fullPlayer = true
    shell.select(.home)
    #expect(shell.path.isEmpty)
    #expect(!shell.searching)
    #expect(!shell.fullPlayer)
}

@Test func linksDecodeKeysOnceAndRejectInvalidActions() throws {
    func parse(_ string: String) throws -> DeepLink? { DeepLink(try #require(URL(string: string))) }
    #expect(try parse("kopuz://album/a%2Fb%20c") == .detail(.album(id: "a/b c", title: "")))
    #expect(try parse("kopuz://search?q=a+b%2Bc") == .search("a b+c"))
    #expect(try parse("kopuz://queue/track/t1") == .queue("t1"))
    #expect(try parse("kopuz://play/genre/rock") == nil)
    #expect(try parse("kopuz://album/a/b") == nil)
    #expect(try parse("https://open/library") == nil)
    #expect(try parse("kopuz://search?q=%20") == nil)
}

@Test func uploadUsesBoundedChunks() async throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: url) }
    let bytes = Data(repeating: 1, count: 256 * 1024 + 1)
    try bytes.write(to: url)
    let file = try UploadFile(url)
    var chunks: [Data] = []
    try await file.stream { chunks.append($0) }
    #expect(chunks.map(\.count) == [256 * 1024, 1])
    #expect(chunks.reduce(Data(), +) == bytes)
}

@Test @MainActor func forwardHistoryTracksPopsAndNewBranches() {
    let shell = Shell()
    shell.open(.playlist("1"))
    shell.open(.playlist("2"))
    shell.path = []
    shell.goForward()
    #expect(shell.path == [.playlist("1")])
    shell.goForward()
    #expect(shell.path == [.playlist("1"), .playlist("2")])
    shell.path.removeLast()
    shell.open(.playlist("3"))
    #expect(!shell.canGoForward)
}
