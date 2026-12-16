import Foundation
import KopuzProto
import Testing
@testable import Kopuz

@Test @MainActor func offlineReadsShelveOnlyPlaylistsWithADownloadedSong() {
    let playlists: [Playlist] = (0..<3).map { index in
        .with {
            $0.id = "p\(index)"
            $0.trackKeys = ["k\(index)", "shared"]
        }
    }
    #expect(HomePage.Feed.shelved(playlists, restricted: false, downloads: []).map(\.id) == ["p0", "p1", "p2"])
    #expect(HomePage.Feed.shelved(playlists, restricted: true, downloads: ["k1"]).map(\.id) == ["p1"])
    #expect(HomePage.Feed.shelved(playlists, restricted: true, downloads: []).isEmpty)
    let many: [Playlist] = (0..<30).map { index in .with { $0.id = "\(index)" } }
    #expect(HomePage.Feed.shelved(many, restricted: false, downloads: []).count == 18)
}

@Test func queueOptionArrowsMoveARowOnlyWithinTheQueue() {
    let contents = QueueContents((0..<3).map { index in .with { $0.index = UInt32(index) } })
    #expect(contents.nudged(1, up: true) == 0)
    #expect(contents.nudged(1, up: false) == 2)
    #expect(contents.nudged(0, up: true) == nil)
    #expect(contents.nudged(2, up: false) == nil)
}

@Test @MainActor func shelfArrowsRoveBetweenTilesAndStopAtTheEnds() {
    #expect(ShelfPaging.rove(from: 0, .right, count: 3) == 1)
    #expect(ShelfPaging.rove(from: 2, .right, count: 3) == 2)
    #expect(ShelfPaging.rove(from: 0, .left, count: 3) == 0)
    #expect(ShelfPaging.rove(from: 1, .up, count: 3) == 1)
    #expect(ShelfPaging.rove(from: nil, .right, count: 3) == nil)
}

@Test @MainActor func artistLengthReadsInHoursAndMinutes() {
    #expect(totalDuration(ms: 43 * 60_000 + 59_000) == fluent("duration_minutes", ["minutes": "43"]))
    #expect(totalDuration(ms: 125 * 60_000) == fluent("duration_hours_minutes", ["hours": "2", "minutes": "5"]))
}

/// A one second silent WAV carrying an ID3 tag, the way the scanner reads one from a WAV file.
func taggedWave(title: String, artist: String, album: String, genre: String) -> Data {
    var wave = silentWave(seconds: 1)
    var frames = Data()
    for (id, value) in [("TIT2", title), ("TPE1", artist), ("TPE2", artist), ("TALB", album), ("TCON", genre)] {
        let text = Data(value.utf8)
        frames.append(contentsOf: id.utf8)
        withUnsafeBytes(of: UInt32(text.count + 1).bigEndian) { frames.append(contentsOf: $0) }
        frames.append(contentsOf: [0, 0, 0])
        frames.append(text)
    }
    var tag = Data("ID3".utf8) + Data([3, 0, 0])
    let size = UInt32(frames.count)
    tag.append(contentsOf: [21, 14, 7, 0].map { UInt8((size >> $0) & 127) })
    tag.append(frames)
    wave.append(contentsOf: "id3 ".utf8)
    withUnsafeBytes(of: UInt32(tag.count).littleEndian) { wave.append(contentsOf: $0) }
    wave.append(tag)
    if tag.count % 2 == 1 { wave.append(0) }
    let riff = UInt32(wave.count - 8).littleEndian
    withUnsafeBytes(of: riff) { wave.replaceSubrange(4..<8, with: $0) }
    return wave
}
