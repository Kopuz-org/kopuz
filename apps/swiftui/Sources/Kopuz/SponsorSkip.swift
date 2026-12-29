import Foundation
import KopuzProto

/// Skips the sponsored parts of a song that SponsorBlock lists. Off unless turned on, as asking
/// tells SponsorBlock which video plays.
@MainActor
final class SponsorSkip {
    static let shared = SponsorSkip()
    nonisolated static let key = "playback.skipSponsors"

    private struct Song: Equatable {
        let key: String
        let token: UInt64
    }

    private var daemon: Daemon { .shared }
    private var song: Song?
    private var task: Task<Void, Never>?

    /// Where skipping to `end` lands: the daemon keeps a seek 2 seconds short of the song's end.
    nonisolated static func landing(_ end: UInt64, duration: UInt64) -> UInt64 {
        min(end, duration > 2000 ? duration - 2000 : duration)
    }

    /// The part of `segments` the playhead is in, all in milliseconds. One that runs past the song
    /// belongs to another cut of the video, and one that lands behind the playhead is left to play.
    nonisolated static func current(
        _ segments: [Kopuz_V1_SponsorSegments.Segment],
        at position: UInt64,
        duration: UInt64
    ) -> Int? {
        guard duration > 0 else { return nil }
        return segments.firstIndex {
            position >= $0.startMs && position + 150 < landing($0.endMs, duration: duration) && $0.endMs <= duration + 500
        }
    }

    /// Called with every player state and when the setting changes.
    func follow() {
        let next = playing()
        guard next != song else { return }
        song = next
        task?.cancel()
        task = next.map { song in Task { await skip(in: song) } }
    }

    private func playing() -> Song? {
        guard UserDefaults.standard.bool(forKey: Self.key),
              daemon.external == nil,
              let track = daemon.track, track.seekable,
              let token = daemon.visibleToken else { return nil }
        return Song(key: track.key, token: token)
    }

    private func skip(in song: Song) async {
        guard var segments = await segments(of: song.key) else {
            if !Task.isCancelled, self.song == song { self.song = nil }
            return
        }
        var failures = 0
        while !segments.isEmpty, !Task.isCancelled {
            let position = UInt64(max(0, daemon.position()) * 1000)
            let duration = UInt64(max(0, daemon.duration) * 1000)
            if daemon.advancing, let index = Self.current(segments, at: position, duration: duration) {
                if await daemon.seek(toMs: Self.landing(segments[index].endMs, duration: duration), token: song.token) {
                    segments.remove(at: index)
                    failures = 0
                } else {
                    failures += 1
                    if failures == 3 { return }
                    try? await Task.sleep(for: .seconds(1))
                }
            }
            try? await Task.sleep(for: daemon.advancing ? .milliseconds(300) : .seconds(1))
        }
    }

    private func segments(of key: String) async -> [Kopuz_V1_SponsorSegments.Segment]? {
        for wait in [2, 5, 0] {
            if let found = try? await daemon.api?.getSponsorSegments(.with { $0.key = key }) { return found.items }
            guard wait > 0, (try? await Task.sleep(for: .seconds(wait))) != nil else { return nil }
        }
        return nil
    }
}
