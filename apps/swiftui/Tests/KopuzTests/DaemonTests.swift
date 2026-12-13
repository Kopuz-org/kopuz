import Foundation
import KopuzProto
import Testing
@testable import Kopuz

private let binary = ProcessInfo.processInfo.environment["KOPUZ_TEST_DAEMON"]

@MainActor
private func eventually(_ condition: () async throws -> Bool) async throws {
    for _ in 0..<150 {
        if try await condition() { return }
        try await Task.sleep(for: .milliseconds(100))
    }
    throw CocoaError(.executableRuntimeMismatch, userInfo: [NSLocalizedDescriptionKey: "Daemon timed out"])
}

@Test(.enabled(if: binary != nil)) @MainActor
func localLibraryRoundTrip() async throws {
    let root = URL(fileURLWithPath: "/tmp/kopuz-\(UUID().uuidString)")
    let music = root.appendingPathComponent("Music")
    let socket = root.appendingPathComponent("test.sock").path
    try FileManager.default.createDirectory(at: music, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: root) }
    let daemon = Process()
    daemon.executableURL = URL(fileURLWithPath: try #require(binary))
    daemon.arguments = ["--socket", socket, "--db-path", root.appendingPathComponent("test.db").path, "--offline"]
    daemon.environment = ["HOME": root.path, "KOPUZ_RUNTIME_DIR": root.path]
    try daemon.run()
    defer {
        if daemon.isRunning { daemon.terminate() }
        daemon.waitUntilExit()
    }
    try await eventually { FileManager.default.fileExists(atPath: socket) }
    let player = Daemon()
    let client = Task { await player.run(socket: socket, launchIfNeeded: false) }
    defer { client.cancel() }
    try await eventually { player.connected }
    let api = try #require(player.api)
    let song = music.appendingPathComponent("Silence.wav")
    try silentWave().write(to: song)
    let source = try await api.upsertSource(.with {
        $0.service = "folders"
        $0.name = "Tests"
        $0.values = [.with { $0.key = "directories"; $0.value = "[\"\(music.path)\"]" }]
    })
    _ = try await api.selectSource(.with { $0.id = source.id })
    _ = try await api.startJob(.with { $0.kind = .scan })
    try await eventually { try await api.getTracks(.init()).total == 1 }
    let track = try #require(try await api.getTracks(.init()).items.first)
    let input = PlaylistInput(url: music.appendingPathComponent("List.m3u8"), data: Data("Silence.wav\n".utf8))
    let result = try await input.send(to: api)
    #expect(result.matched == 1)
    try await eventually { player.playlists.contains { $0.id == result.id && $0.trackKeys == [track.key] } }
    player.setFavorite(track.key, true)
    try await eventually { try await api.getFavorites(.init()).refs.contains(track.key) }
    player.play(.playlist(result.id))
    try await eventually { player.track?.key == track.key }
    player.setSpeed(1.25)
    try await eventually { player.speed == 1.25 }
    player.toggleMute()
    try await eventually { try await api.getPlayerState(.init()).muted }
    player.setVolume(0.25)
    try await eventually { try await api.getPlayerState(.init()).volume == 0.25 }
    _ = try await api.pause(.init())
    try await eventually { !player.playing }
}

private func silentWave() -> Data {
    let size: UInt32 = 44_100 * 2 * 30
    var bytes = Data("RIFF".utf8)
    func append<T: FixedWidthInteger>(_ value: T) {
        withUnsafeBytes(of: value.littleEndian) { bytes.append(contentsOf: $0) }
    }
    append(size + 36)
    bytes.append(contentsOf: "WAVEfmt ".utf8)
    append(UInt32(16))
    append(UInt16(1))
    append(UInt16(1))
    append(UInt32(44_100))
    append(UInt32(88_200))
    append(UInt16(2))
    append(UInt16(16))
    bytes.append(contentsOf: "data".utf8)
    append(size)
    bytes.append(Data(count: Int(size)))
    return bytes
}
