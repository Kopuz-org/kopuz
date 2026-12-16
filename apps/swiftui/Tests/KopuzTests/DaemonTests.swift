import Foundation
import GRPCCore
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
    let base = ProcessInfo.processInfo.environment["KOPUZ_TEST_ROOT"] ?? "/tmp"
    let root = URL(fileURLWithPath: base).appendingPathComponent(String(UUID().uuidString.prefix(12)))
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
    let status = try await api.getStatus(.init())
    #expect(status.protoRevision == Contract.wireRevision)
    let exportURL = root.appending(path: "kopuz-logs.txt")
    try await LogReport.export(from: root.appending(path: "Library/Caches/kopuz/logs"), to: exportURL, version: status.version)
    let text = try String(contentsOf: exportURL, encoding: .utf8)
    #expect(text.contains("daemon-latest.log"))
    #expect(text.contains(status.version))
    #expect(Daemon.socketTaken(socket))
    #expect(!Daemon.socketTaken(root.appendingPathComponent("absent.sock").path))
    let song = music.appendingPathComponent("Silence.wav")
    try silentWave().write(to: song)
    let draft = Kopuz_V1_SourceDraft.with {
        $0.service = "folders"
        $0.name = "Tests"
        $0.values = [.with { $0.key = "directories"; $0.value = "[\"\(music.path)\"]" }]
    }
    let probe = try await api.probeSourceDraft(draft)
    let folder = try #require(probe.folders.folders.first)
    #expect(folder.exists && folder.readable)
    #expect(folder.audioFiles == 1)
    let source = try await api.upsertSource(draft)
    _ = try await api.selectSource(.with { $0.id = source.id })
    _ = try await api.startJob(.with { $0.kind = .scan })
    try await eventually { try await api.getTracks(.init()).total == 1 }
    let track = try #require(try await api.getTracks(.init()).items.first)
    _ = try await api.getAlbumLetters(.init())
    _ = try await api.getArtistLetters(.init())
    _ = try await api.getStats(.init())
    let daily = try await api.getListeningStats(.with { $0.days = 1 })
    #expect(daily.plays == 0)
    _ = try await api.getTopGenre(.init())
    let report = try await api.editConfig(.with {
        $0.edits = [
            .with { $0.language = "tr" },
            .with { $0.customThemes.put.name = "custom-test"; $0.customThemes.put.theme.name = "Test"; $0.customThemes.put.theme.vars = ThemeColors.builtIns[0].vars },
            .with { $0.theme = "custom-test" },
        ]
    })
    #expect(report.view.config.language == "tr")
    #expect(report.view.config.customThemes["custom-test"]?.name == "Test")
    #expect(report.view.config.theme == "custom-test")
    let input = PlaylistInput(url: music.appendingPathComponent("List.m3u8"), data: Data("Silence.wav\n".utf8))
    let result = try await input.send(to: api)
    #expect(result.matched == 1)
    try await eventually { player.playlists.contains { $0.id == result.id && $0.trackKeys == [track.key] } }
    let empty = try await api.createPlaylistFolder(.with { $0.name = "Empty" })
    try await eventually { player.folders.contains { $0.id == empty.id && $0.playlistIds.isEmpty } }
    _ = try await api.renamePlaylistFolder(.with { $0.id = empty.id; $0.name = "Renamed" })
    try await eventually { player.folders.contains { $0.id == empty.id && $0.name == "Renamed" } }
    player.setFavorite(track.key, true)
    try await eventually { try await api.getFavorites(.init()).refs.contains(track.key) }
    player.setFavorite(track.key, false)
    try await eventually { player.notices.visible.contains { $0.undo != nil } }
    let restoreFavorite = try #require(player.notices.visible.last(where: { $0.undo != nil })?.undo)
    #expect(try await !api.getFavorites(.init()).refs.contains(track.key))
    restoreFavorite()
    try await eventually { try await api.getFavorites(.init()).refs.contains(track.key) }
    player.play(.playlist(result.id))
    try await eventually { player.track?.key == track.key }
    try await eventually { player.output != nil }
    let output = try #require(player.output)
    #expect(output.systemDefault)
    let outputs = try await api.getOutputDevices(.init()).devices
    #expect(outputs.contains { $0.id == output.id && $0.kind == output.kind })
    let targets = try await api.getExternalDevices(.with { $0.sourceID = "" }).devices.filter(\.hasOutput)
    // The daemon offers AirPlay only where macOS has the private output context it plays into,
    // and still offers none when that context turns out unusable at runtime.
    let airPlay = targets.filter { $0.output == .airPlay }
    if !AirPlayPicker.contextAvailable {
        #expect(airPlay.isEmpty)
    }
    #expect(airPlay.count <= 1)
    #expect(airPlay.allSatisfy { $0.hasPicker && $0.id == "airplay:\($0.picker)" })
    let queue = try await api.getQueueSnapshot(.init())
    #expect(queue.matches(.playlist(result.id), tracks: [track]))
    #expect(Int(player.queueLength) == queue.items.count)
    player.setSpeed(1.25)
    try await eventually { player.speed == 1.25 }
    player.toggleMute()
    try await eventually { try await api.getPlayerState(.init()).muted }
    player.setVolume(0.25)
    try await eventually { try await api.getPlayerState(.init()).volume == 0.25 }
    _ = try await api.pause(.init())
    try await eventually { !player.playing }
    player.stop()
    try await eventually {
        if case .stopped = player.state.intent.kind { return player.position() == 0 }
        return false
    }

    for name in ["Second", "Third", "Fourth"] {
        try silentWave().write(to: music.appendingPathComponent("\(name).wav"))
    }
    _ = try await api.startJob(.with { $0.kind = .scan })
    try await eventually { try await api.getTracks(.init()).total == 4 }
    let songs = try await api.getTracks(.init()).items
    let original = try #require(player.playlists.first { $0.id == result.id })
    player.add(songs, to: original)
    try await eventually { player.playlists.first { $0.id == result.id }?.trackKeys.count == 4 }
    let playlist = try #require(player.playlists.first { $0.id == result.id })
    let originalOrder = playlist.trackKeys
    _ = try await api.setQueue(.with { $0.context = .playlist(result.id); $0.mode = .replace })
    try await eventually { player.queueLength == 4 }
    player.editQueue(.move(.with { $0.from = 1; $0.to = 3 }))
    try await eventually {
        try await api.getQueueSnapshot(.init()).items.map(\.key) == [originalOrder[0], originalOrder[2], originalOrder[3], originalOrder[1]]
    }
    player.editQueue([.remove(.with { $0.index = 3 }), .remove(.with { $0.index = 1 })])
    try await eventually {
        try await api.getQueueSnapshot(.init()).items.map(\.key) == [originalOrder[0], originalOrder[3]]
    }
    let epoch = player.queueEpoch
    player.editQueue(.move(.with { $0.from = 35; $0.to = 1 }))
    try await eventually { player.queueEpoch > epoch }
    #expect(player.notice?.level == .error)
    let filtered = LibraryCard.playlists(player.playlists, folders: player.folders, inside: nil,
                                         filter: LibraryFilter(search: "list"), sort: .songs,
                                         descending: true, server: false, downloads: [])
    let card = try #require(filtered.first { $0.playlist?.id == playlist.id })
    let selected = try await card.songs(api, playlists: player.playlists)
    #expect(selected.map(\.key) == originalOrder)
    let matching = try await api.getTracks(.with { $0.filter = LibraryFilter(search: "Second").tracks })
    #expect(matching.total == 1)
    await player.removeRows([0, 2], from: playlist)
    #expect(player.playlists.first { $0.id == result.id }?.trackKeys == [originalOrder[1], originalOrder[3]])
    let undo = try #require(player.notice?.undo)
    undo()
    try await eventually { player.playlists.first { $0.id == result.id }?.trackKeys == originalOrder }

    let sample = silentWave(seconds: 1)
    for index in 0..<201 {
        try sample.write(to: music.appendingPathComponent(String(format: "Window %03d.wav", index)))
    }
    _ = try await api.startJob(.with { $0.kind = .scan })
    try await eventually { try await api.getTracks(.init()).total == 205 }
    let order = SongOrder(field: .title)
    let query = order.query(.init(search: "Window"), favorites: false)
    let request = SongRequest(source: source.id, filter: query, sort: order, grouping: nil,
                              genres: true, generation: 1, recents: 0, favorites: 0, retry: 0)
    let first = try await request.page(api, offset: 0, stats: .init())
    let second = try await request.page(api, offset: SongWindow.size, stats: .init())
    #expect(first.total == 201 && first.rows.count == 200)
    #expect(second.rows.count == 1 && second.rows.first?.id == 200)
    #expect(first.rows.last?.track.key != second.rows.first?.track.key)
    let grouped = SongRequest(source: source.id, filter: query, sort: SongOrder(field: .year),
                              grouping: .year, genres: true, generation: 1, recents: 0, favorites: 0, retry: 0)
    let entire = try await grouped.page(api, offset: 0, stats: .init())
    #expect(entire.rows.count == 201)
}

private func silentWave(seconds: UInt32 = 30) -> Data {
    let size: UInt32 = 44_100 * 2 * seconds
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

@Test @MainActor func playerRejectsStaleRevisionsAndFollowsTheOutgoingToken() async throws {
    let player = Daemon()
    try await player.handle(.with {
        $0.playerState.rev = 8
        $0.playerState.intent.committed.token = 20
        $0.playerState.row.key = "new"
        $0.playerState.fading.row.key = "old"
        $0.playerState.fading.fromToken = 19
        $0.playerState.external.device = "Kitchen"
        $0.playerState.position.ms = 5000
    })
    try await player.handle(.with { $0.playerState.rev = 7 })
    #expect(player.track?.key == "old")
    #expect(player.external?.device == "Kitchen")
    try await player.handle(.with { $0.position.token = 20; $0.position.positionMs = 100 })
    #expect(player.position() == 5)
    try await player.handle(.with { $0.position.token = 19; $0.position.positionMs = 7000 })
    #expect(player.position() == 7)
    try await player.handle(.with { $0.buffered.token = 20; $0.buffered.ranges = [.with { $0.end = 300 }] })
    #expect(player.state.buffered.first?.end == 300)
    try await player.handle(.with { $0.playerState.rev = 9; $0.playerState.row.key = "new" })
    #expect(player.track?.key == "new")
    #expect(player.external == nil)
}

@Test @MainActor func seekIgnoresLatePositionsAndReanchorsOnLanding() async throws {
    let player = Daemon()
    try await player.handle(.with {
        $0.playerState.intent.committed.token = 4
        $0.playerState.nowMs = 3000
        $0.playerState.position.ms = 800
    })
    player.seek(to: 50)
    try await player.handle(.with { $0.position.token = 4; $0.position.atMs = 2999; $0.position.positionMs = 810 })
    #expect(player.position() == 50)
    try await player.handle(.with {
        $0.position.token = 4
        $0.position.atMs = 1_000_000
        $0.position.positionMs = 50_100
        $0.position.playing = true
    })
    #expect((51.09...51.5).contains(player.position(at: ProcessInfo.processInfo.systemUptime + 1)))
}

@Test @MainActor func rpcDetailTakesPrecedenceOverStatusCode() throws {
    let detail = Kopuz_V1_ErrorDetail.with { $0.reason = .settingLocked }
    var metadata = Metadata()
    metadata.addBinary(Array(try detail.serializedData()), forKey: "grpc-status-details-bin")
    let locked = RPCError(code: .invalidArgument, message: "raw", metadata: metadata)
    #expect(Daemon.describe(locked) == fluent("error_setting_locked"))
    let conflict = RPCError(code: .alreadyExists, message: "name")
    #expect(Daemon.describe(conflict) == fluent("error_code_conflict", ["detail": "name"]))
}
