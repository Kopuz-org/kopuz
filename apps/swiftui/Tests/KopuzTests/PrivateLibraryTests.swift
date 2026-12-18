import AppKit
import Foundation
import GRPCCore
import KopuzProto
import SwiftUI
import Testing
@testable import Kopuz

private let executable = ProcessInfo.processInfo.environment["KOPUZ_TEST_DAEMON"]

/// Every case owns the socket, settings, database, marketplace and source directories
/// for the full lifetime of its gRPC connection, including daemon restarts.
@MainActor
private final class PrivateLibrary {
    let player = Daemon()
    private var service: Process?
    private var server: Process?
    private var client: Task<Void, Never>?
    private let root: URL
    var music: URL { root.appending(path: "Music") }
    var settings: URL { root.appending(path: "settings.toml") }
    var registry: URL { root.appending(path: "radio.json") }
    var database: URL { root.appending(path: "test.db") }
    private var socket: String { root.appending(path: "test.sock").path }
    private var marketplace: URL { root.appending(path: "index.json") }

    init() {
        let base = ProcessInfo.processInfo.environment["KOPUZ_TEST_ROOT"] ?? "/tmp"
        root = URL(fileURLWithPath: base).appending(path: String(UUID().uuidString.prefix(12)))
    }

    func start(remote: Bool = false) async throws -> KopuzClient {
        try FileManager.default.createDirectory(at: music, withIntermediateDirectories: true)
        if service == nil {
            try """
            auto_check_updates = false
            radio_registries = [{ url = "\(registry.path)", enabled = true, is_default = true }]
            """.write(to: settings, atomically: true, encoding: .utf8)
            try """
            {"registry_name":"Local","description":"Private test registry",
             "stations":[{"id":"local-fm","manifest_url":"station.json"}]}
            """.write(to: registry, atomically: true, encoding: .utf8)
            try """
            {"schema_version":"1","id":"local-fm","name":"Local FM","description":"Test",
             "streams":[{"id":"main","name":"Main","url":"https://example.invalid/stream"}]}
            """.write(to: root.appending(path: "station.json"), atomically: true, encoding: .utf8)
            // A consent mismatch must be refused before the service tries to read either file.
            try """
            {"schema":1,"plugins":[{"id":"test-consent","name":"Private","version":"1.0","api":"0.2",
             "integration":true,"network":["example.invalid"],"library":"read",
             "manifest":{"url":"file://\(root.path)/unused.toml","sha256":""},
             "component":{"url":"file://\(root.path)/unused.wasm","sha256":""}}]}
            """.write(to: marketplace, atomically: true, encoding: .utf8)
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: try #require(executable))
        process.arguments = ["--socket", socket, "--db-path", root.appending(path: "test.db").path, "--offline"]
        process.environment = [
            "HOME": root.path, "KOPUZ_RUNTIME_DIR": root.path, "KOPUZ_CONFIG_PATH": settings.path,
            "KOPUZ_PLUGIN_DIR": root.appending(path: "plugins").path, "KOPUZ_PLUGIN_INDEX": marketplace.absoluteString
        ]
        if remote {
            // Loopback sources work offline. An isolated HTTP proxy gives the daemon
            // a network-only source while every request stays on this machine.
            process.environment?["HTTP_PROXY"] = try await startServer()
        }
        try process.run()
        service = process
        try await eventually { FileManager.default.fileExists(atPath: self.socket) }
        if client == nil {
            let path = socket
            client = Task { [player] in await player.run(socket: path, launchIfNeeded: false) }
        } else {
            player.retryNow()
        }
        try await eventually { self.player.connected }
        return try #require(player.api)
    }

    func stop() {
        guard let service, service.isRunning else { return }
        service.terminate()
        service.waitUntilExit()
    }

    func close() {
        client?.cancel()
        stop()
        if let server, server.isRunning {
            server.terminate()
            server.waitUntilExit()
        }
        try? FileManager.default.removeItem(at: root)
    }

    private func startServer() async throws -> String {
        let script = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().appending(path: "Fixtures/subsonic.py")
        try silentWave(seconds: 1).write(to: root.appending(path: "silence.wav"))
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        process.arguments = ["-I", "-B", script.path, root.path]
        try process.run()
        server = process
        let address = root.appending(path: "url")
        try await eventually { FileManager.default.fileExists(atPath: address.path) }
        return try String(contentsOf: address, encoding: .utf8)
    }

    func addServer() async throws {
        let api = try #require(player.api)
        player.setOffline(false)
        try await eventually { self.player.network.offlineMode == .off }
        let source = try await api.upsertSource(.with {
            $0.service = "subsonic"
            $0.name = "Fixture"
            $0.values = [.with { $0.key = "url"; $0.value = "http://music.invalid" }]
        })
        _ = try await api.loginSource(.with {
            $0.serverID = source.id
            $0.username = "kopuz"
            $0.password = "fixture"
        })
        _ = try await api.selectSource(.with { $0.id = source.id })
        await player.loadSources()
        try #require(player.activeSource?.authenticated == true)
    }

    func failMix(_ fail: Bool) throws {
        let marker = root.appending(path: "fail-mix")
        if fail { try Data().write(to: marker) }
        else { try FileManager.default.removeItem(at: marker) }
    }

    func requests(_ method: String) throws -> Int {
        try String(contentsOf: root.appending(path: "requests"), encoding: .utf8)
            .split(separator: "\n").count { $0 == method }
    }

    func addMusic() async throws -> String {
        try silentWave(seconds: 1).write(to: music.appending(path: "Silence.wav"))
        let api = try #require(player.api)
        let folders = String(decoding: try JSONEncoder().encode([music.path]), as: UTF8.self)
        let draft = Kopuz_V1_SourceDraft.with {
            $0.service = "folders"
            $0.name = "Tests"
            $0.values = [.with { $0.key = "directories"; $0.value = folders }]
        }
        let source = try await api.upsertSource(draft)
        _ = try await api.selectSource(.with { $0.id = source.id })
        await player.loadSources()
        return source.id
    }
}

@Suite(.serialized, .enabled(if: executable != nil))
@MainActor
struct PrivateLibraryTests {
    private func host(_ view: some View) -> NSWindow {
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: 900, height: 640),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.contentViewController = NSHostingController(rootView: view)
        window.contentView?.layoutSubtreeIfNeeded()
        return window
    }

    @Test func remoteLibrarySyncRefreshAndOfflineAvailability() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let player = library.player
        let api = try await library.start(remote: true)
        try await library.addServer()
        try #require(player.capabilities.sync && player.capabilities.downloads)
        try #require(player.activeSource?.worksOffline == false)
        let kinds: [Kopuz_V1_JobKind] = [.librarySync, .playlistSync]
        for kind in kinds {
            try await eventually { player.finishedJobs.contains { $0.kind == kind && $0.automatic } }
            player.syncOnce(kind)
            try await eventually { player.finishedJobs.contains { $0.kind == kind && !$0.automatic } }
            let job = try #require(player.finishedJobs.first { $0.kind == kind && !$0.automatic })
            try #require(job.success, "\(job.message)")
        }
        let synced = Set(player.finishedJobs.map(\.id))
        for kind in kinds { player.syncOnce(kind) }
        #expect(try await api.getTracks(.init()).total == 12)
        await player.loadPlaylists()
        let morning = try #require(player.playlists.first { $0.name == "Morning" })
        let reads = try library.requests("getPlaylist")
        let window = host(PlaylistPage(id: morning.id, daemon: player))
        defer { window.orderOut(nil) }
        try await eventually { try library.requests("getPlaylist") > reads }
        await player.loadPlaylists()
        let updated = try #require(player.playlists.first { $0.id == morning.id })
        #expect(updated.trackKeys.count == 6)
        let key = try #require(updated.trackKeys.first)
        let job = try await api.startDownloads(.with { $0.keys = [key] })
        try await eventually { player.finishedJobs.contains { $0.id == job.jobID } }
        let downloads = Set(try await api.getDownloads(.init()).keys)
        try #require(downloads == [key])
        let cards = LibraryCard.playlists(player.playlists, folders: [], inside: nil, filter: .init(),
                                          sort: .title, descending: false, server: true, downloads: downloads)
        #expect(cards.map(\.downloaded) == [0, 1])
        let album = try #require(try await api.getAlbums(.init()).albums.first)
        let artist = try #require(try await api.getArtists(.init()).artists.first)
        player.setOffline(true)
        try await eventually { player.offlineReads }
        let shelves = HomePage.Feed.shelved(player.playlists, restricted: player.offlineReads, downloads: downloads)
        #expect(shelves.map(\.id) == [morning.id])
        let albumSongs = try await api.getAlbumTracks(.with { $0.id = album.id }).items
        let artistSongs = try await api.getArtistTracks(.with { $0.key = artist.key }).items
        #expect(player.playable(albumSongs).map(\.key) == [key])
        #expect(player.playable(artistSongs).map(\.key) == [key])
        #expect(!player.finishedJobs.contains { kinds.contains($0.kind) && !synced.contains($0.id) })
        player.removeDownloads([key])
        try await eventually { try await api.getDownloads(.init()).keys.isEmpty }
        let offline = try await api.getAlbumTracks(.with { $0.id = album.id }).items
        #expect(player.playable(offline).isEmpty)
        #expect(HomePage.Feed.shelved(player.playlists, restricted: player.offlineReads, downloads: []).isEmpty)
    }

    @Test func homeLoadsTheRemoteFeedAndOpensItsGenrePage() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start(remote: true)
        try await library.addServer()
        let capabilities = library.player.capabilities
        try #require(capabilities.discover && capabilities.pages.isEmpty)
        let feed = try await CatalogFeed.fetch(from: api, id: nil, after: nil)
        let items = feed.shelves.flatMap(\.items)
        #expect(items.contains { $0.title == "Coast" })
        let genre = try #require(items.first { $0.title == "Jazz" })
        let detail = try await CatalogFeed.fetch(from: api, id: genre.id, after: nil)
        #expect(detail.shelves.flatMap(\.items).count == 12)
    }

    @Test func homeMixUsesFavoritesAndRefreshesTheRadio() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        _ = try await library.start(remote: true)
        try await library.addServer()
        let player = library.player
        try #require(player.capabilities.trackRadio)
        try await eventually { player.isFavorite("s1") }
        player.setFavorite("s1", false)
        try await eventually { try library.requests("unstar") > 0 && !player.hasFavorites }
        let model = HomeMixModel()
        await model.load(from: player)
        #expect(model.tracks == [])
        player.setFavorite("s1", true)
        try await eventually { player.hasFavorites }
        await model.load(from: player)
        let first = try #require(model.tracks)
        #expect(!first.contains { $0.title == "Wave 1" })
        let reads = try library.requests("getSimilarSongs")
        await model.load(from: player)
        #expect(model.tracks == first)
        #expect(try library.requests("getSimilarSongs") == reads)
        try library.failMix(true)
        model.refresh()
        await model.load(from: player)
        #expect(model.error != nil)
        #expect(model.tracks == nil)
        let failed = try library.requests("getSimilarSongs")
        #expect(failed > reads)
        try library.failMix(false)
        model.refresh()
        await model.load(from: player)
        #expect(model.tracks?.isEmpty == false && model.error == nil)
        #expect(try library.requests("getSimilarSongs") > failed)
    }

    @Test func settingsEditReloadAndLiveChange() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        _ = try await library.start()
        let preferences = Preferences(daemon: library.player)
        await preferences.load()
        let target = !preferences.config.reduceAnimations
        preferences.binding(\.reduceAnimations) { .reduceAnimations($0) }.wrappedValue = target
        try await eventually { preferences.saved[.reduceAnimations] != nil }
        let reloaded = Preferences(daemon: library.player)
        await reloaded.load()
        #expect(reloaded.config.reduceAnimations == target)
        let old = try String(contentsOf: library.settings, encoding: .utf8)
        let changed = old.replacingOccurrences(of: "reduce_animations = \(target)", with: "reduce_animations = \(!target)")
        try #require(old != changed)
        try changed.write(to: library.settings, atomically: true, encoding: .utf8)
        try await eventually {
            await reloaded.load()
            return reloaded.config.reduceAnimations != target
        }
    }

    @Test func setupRetainsTheSourceAndBackRemovesItAfterRestart() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        _ = try await library.start()
        let player = library.player
        let setup = Setup(daemon: player)
        await setup.read()
        let run = try #require(setup.run)
        setup.step = .music
        setup.originalIDs = Set(player.sources.map(\.id))
        setup.previous = player.activeSource?.id
        let id = try await library.addMusic()
        setup.added = id
        library.stop()
        try await eventually { !player.connected }
        try await player.handle(.with { $0.notice.level = .error; $0.notice.code = "daemon_gone" })
        let api = try await library.start()
        await setup.read()
        #expect(setup.run == run)
        #expect(setup.step == .music)
        #expect(setup.added == id)
        #expect(player.activeSource?.id == id)
        #expect(player.notices.history.allSatisfy { !$0.daemonGone })
        #expect(try await setup.removeAddedSource())
        #expect(try await !api.getSources(.init()).sources.contains { $0.id == id })
        #expect(await setup.write(complete: true))
        let next = Setup(daemon: player)
        await next.read()
        #expect(next.run == nil)
    }

    @Test func reboundShortcutInvokesThePlayerAfterReload() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        let suite = UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let saved = Shortcuts(defaults: defaults)
        let combo = KeyCombo("j", option: true)
        saved.set(.mute, to: combo)
        #expect(saved.set(.next, to: combo) == .mute)
        let loaded = Shortcuts(defaults: defaults)
        let command = try #require(Command.allCases.first { loaded.combo($0) == combo })
        #expect(command == .mute)
        let before = try await api.getPlayerState(.init()).muted
        command.run(daemon: library.player)
        try await eventually { try await api.getPlayerState(.init()).muted != before }
    }

    @Test func scanPublishesCompletionAndMetadataChanges() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        _ = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        #expect(library.player.jobs[job.jobID] == nil)
        let track = try #require(try await api.getTracks(.init()).items.first)
        var draft = TagDraft(track)
        draft.title = "Quiet"
        let patch = try #require(draft.patch(for: track))
        let updated = try await api.updateTrackMetadata(patch)
        #expect(updated.title == "Quiet")
        #expect(try await api.getTracks(.init()).items.first?.title == "Quiet")
    }

    @Test func playLinkQueuesTheTrackItNames() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        _ = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        let key = try #require(try await api.getTracks(.init()).items.first?.key)
        // Local keys are file paths, so the slashes travel percent-encoded inside one segment.
        let encoded = try #require(key.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        let url = try #require(URL(string: "kopuz://play/track/\(encoded)"))
        let link = try #require(DeepLink(url))
        guard case .play(let context) = link else {
            Issue.record("Expected a play link, got \(link)")
            return
        }
        library.player.play(context)
        try await eventually {
            let state = try await api.getPlayerState(.init())
            return state.row.key == key && state.queue.length == 1
        }
    }

    @Test func optionArrowsMoveAlbumArtistAndFolderPins() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        _ = try await library.start()
        let pins = Pins(daemon: library.player)
        await pins.load()
        for pin in [Pins.Pin(kind: .album, id: "a", name: "A"), Pins.Pin(kind: .artist, id: "b", name: "B"),
                    Pins.Pin(kind: .folder, id: "c", name: "C")] {
            pins.toggle(pin)
        }
        await pins.saved?.value
        #expect(pins.pins.map(\.id) == ["album|a", "artist|b", "folder|c"])

        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: 400, height: 300),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let previous = PlayerWindow.library
        PlayerWindow.library = window
        defer { PlayerWindow.library = previous }
        func option(_ code: UInt16) throws -> NSEvent {
            try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .option, timestamp: 0,
                                          windowNumber: window.windowNumber, context: nil, characters: "",
                                          charactersIgnoringModifiers: "", isARepeat: false, keyCode: code))
        }
        let shell = Shell()
        shell.focusedSidebars = [UUID()]
        shell.pinCursor = "folder|c"
        #expect(shell.sidebarShortcut(try option(126), pins: pins))
        await pins.saved?.value
        #expect(pins.pins.map(\.id) == ["album|a", "folder|c", "artist|b"])
        shell.pinCursor = "album|a"
        #expect(shell.sidebarShortcut(try option(125), pins: pins))
        await pins.saved?.value
        #expect(pins.pins.map(\.id) == ["folder|c", "album|a", "artist|b"])
        let reloaded = Pins(daemon: library.player)
        await reloaded.load()
        #expect(reloaded.pins.map(\.id) == ["folder|c", "album|a", "artist|b"])
        // Picking another page in the sidebar ends the cursor on the pin.
        shell.select(.albums)
        #expect(shell.pinCursor == nil)
        #expect(!shell.sidebarShortcut(try option(126), pins: pins))
    }

    @Test func albumArtistAndFolderPinsAreSelectedWhileTheirPageShows() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        _ = try await library.start()
        let pins = Pins(daemon: library.player)
        await pins.load()
        for pin in [Pins.Pin(kind: .album, id: "a", name: "A"), Pins.Pin(kind: .artist, id: "b", name: "B"),
                    Pins.Pin(kind: .folder, id: "c", name: "C"), Pins.Pin(kind: .playlist, id: "d", name: "D")] {
            pins.toggle(pin)
        }
        await pins.saved?.value
        let shell = Shell()
        shell.select(.albums)
        #expect(shell.sidebarSelection(pins: pins) == .page(.albums))

        shell.pick(.pin("album|a"), pins: pins)
        #expect(shell.path == [.album(id: "a", title: "A")])
        #expect(shell.sidebarSelection(pins: pins) == .pin("album|a"))
        #expect(shell.pinCursor == "album|a")
        // Opened from anywhere else, under another title, it is still that pin's page.
        shell.open(.artist(key: "b", name: "Renamed"))
        #expect(shell.sidebarSelection(pins: pins) == .pin("artist|b"))
        shell.open(.playlistFolder("c"))
        #expect(shell.sidebarSelection(pins: pins) == .pin("folder|c"))
        shell.open(.album(id: "unpinned", title: "U"))
        #expect(shell.sidebarSelection(pins: pins) == .page(.albums))

        // The section's own row, picked over a selected pin, goes back to the top of it.
        shell.goBack()
        #expect(shell.sidebarSelection(pins: pins) == .pin("folder|c"))
        shell.pick(.page(.albums), pins: pins)
        #expect(shell.path.isEmpty)
        #expect(shell.section == .albums)
        shell.pick(.page(.playlist("d")), pins: pins)
        #expect(shell.sidebarSelection(pins: pins) == .page(.playlist("d")))

        shell.pick(.pin("artist|b"), pins: pins)
        pins.setShown(false)
        await pins.saved?.value
        #expect(shell.sidebarSelection(pins: pins) == .page(.playlist("d")))
    }

    @Test func radioPinSurvivesGoingOffline() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        let entries = try await api.getConfig(.init()).config.radioRegistries.filter(\.enabled)
        try #require(entries.map(\.url) == [library.registry.path])
        #expect(try await api.validateRadioRegistry(.with { $0.url = library.registry.path }).stations == 1)
        _ = try await api.setOffline(.with { $0.offline = false })
        try await eventually { try await api.getRadioStations(.init()).stations.contains { $0.id == "local-fm" } }
        _ = try await api.pinRadioStation(.with { $0.id = "local-fm"; $0.pinned = true })
        _ = try await api.setOffline(.with { $0.offline = true })
        #expect(try await api.getRadioStations(.init()).stations.contains { $0.id == "local-fm" && $0.pinned })
        _ = try await api.pinRadioStation(.with { $0.id = "local-fm"; $0.pinned = false })
        #expect(try await !api.getRadioStations(.init()).stations.contains { $0.pinned })
    }

    @Test func integrationSettingPersistsAndTheDaemonRefusesIncompleteConsent() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        let list = try await api.getPlugins(.init())
        let plugin = try #require(list.plugins.first { $0.id == "test-consent" })
        #expect(Set(plugin.consent) == ["example.invalid", "$library:read"])
        do {
            _ = try await api.installPlugin(.with { $0.id = plugin.id; $0.network = plugin.network })
            Issue.record("The daemon accepted an undisclosed library grant")
        } catch let error as RPCError {
            #expect(error.code == .invalidArgument)
            #expect(error.message.contains("permissions"))
        }
        for enabled in [false, true] {
            _ = try await api.setIntegrationSettings(.with {
                $0.id = "discord"
                $0.values = [.with { $0.key = "presence"; $0.value = String(enabled) }]
            })
            let integration = try await api.getIntegrations(.init()).integrations.first { $0.id == "discord" }
            #expect(integration?.fields.first { $0.key == "presence" }?.value == String(enabled))
        }
    }
}

extension PrivateLibraryTests {
    @Test func homeRanksArtistsBySummedPlaysAndDropsUnplayedOnes() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        try FileManager.default.createDirectory(at: library.music, withIntermediateDirectories: true)
        for (name, artist) in [("One", "Alba Rivers"), ("Two", "Alba Rivers"), ("Three", "Breakwater"), ("Four", "Clover Field")] {
            try taggedWave(title: name, artist: artist, album: "\(artist) Album", genre: "Jazz")
                .write(to: library.music.appending(path: "\(name).wav"))
        }
        var api = try await library.start()
        let source = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        let keys = Dictionary(try await api.getTracks(.init()).items.map { ($0.title, $0.key) }, uniquingKeysWith: { first, _ in first })
        let one = try #require(keys["One"]), two = try #require(keys["Two"]), three = try #require(keys["Three"])
        library.stop()
        let rows = [(one, 1), (two, 2), (three, 2)].map { "('\(source)','\($0.0)',\($0.1),0)" }.joined(separator: ",")
        let sqlite = Process()
        sqlite.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        sqlite.arguments = [library.database.path, "INSERT INTO listen_counts (source, track_key, count, last_played_at) VALUES \(rows)"]
        try sqlite.run()
        sqlite.waitUntilExit()
        try #require(sqlite.terminationStatus == 0)
        api = try await library.start()
        let played = try await api.getTracks(.with { $0.filter.sort = .playCount; $0.page.limit = 200 })
        let stats = try await api.getStats(.init())
        let ranks = HomePage.Feed.ranked(played.items, counts: stats.listenCounts)
        #expect(ranks.map(\.name) == ["Alba Rivers", "Breakwater"])
        #expect(ranks.map(\.plays) == [3, 2])
    }

    @Test func albumsSortByGenreInBothDirections() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        for (album, genre) in [("A", "Rock"), ("B", "Jazz"), ("C", "Pop")] {
            try taggedWave(title: album, artist: "Alba", album: album, genre: genre)
                .write(to: library.music.appending(path: "\(album).wav"))
        }
        _ = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        for descending in [false, true] {
            let result = try await api.getAlbums(.with {
                $0.query.sort = [.with { $0.field = GridOrder.genre.albumField; $0.descending = descending }]
            })
            let genres = result.albums.filter { $0.artist == "Alba" }.map(\.genre)
            #expect(genres == (descending ? ["Rock", "Pop", "Jazz"] : ["Jazz", "Pop", "Rock"]))
        }
    }

    @Test func missingArtistAndAlbumReadAsNotFound() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let api = try await library.start()
        _ = try await library.addMusic()
        #expect(try await !api.getAlbum(.with { $0.id = "missing-album" }).hasAlbum)
        do {
            _ = try await api.getArtist(.with { $0.key = "missing-artist" })
            Issue.record("The daemon answered for an artist it does not have")
        } catch let error as RPCError {
            #expect(error.code == .notFound)
        }
    }
}

extension PrivateLibraryTests {
    @Test func addFolderMakesAPlaylistOfEverySongUnderIt() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        let trip = library.music.appending(path: "Road Trip")
        try FileManager.default.createDirectory(at: trip, withIntermediateDirectories: true)
        for name in ["One", "Two"] {
            try taggedWave(title: name, artist: "Alba Rivers", album: "Trip", genre: "Jazz")
                .write(to: trip.appending(path: "\(name).wav"))
        }
        let api = try await library.start()
        _ = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        await library.player.createPlaylist(fromFolder: trip)
        try await eventually {
            await library.player.loadPlaylists()
            return library.player.playlists.contains { $0.name == "Road Trip" && $0.trackKeys.count == 2 }
        }
        #expect(library.player.playlistsLoaded)
    }

    @Test func selectionResolvesTheCurrentFilterAndEveryPickedAlbum() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        try FileManager.default.createDirectory(at: library.music, withIntermediateDirectories: true)
        for name in ["North", "South"] {
            try taggedWave(title: name, artist: "Breakwater", album: name, genre: "Jazz")
                .write(to: library.music.appending(path: "\(name).wav"))
        }
        let api = try await library.start()
        let source = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        let cards = try await api.getAlbums(.init()).albums.filter { ["North", "South"].contains($0.title) }.map {
            LibraryCard(title: $0.title, subtitle: "", artwork: nil, route: .album(id: $0.id, title: $0.title), target: nil)
        }
        try #require(cards.count == 2)
        let songs = try await LibraryCard.songs(for: cards, api: api, playlists: [])
        #expect(songs.map(\.title) == cards.map(\.title))
        let request = SongRequest(source: source, filter: .with { $0.search = "Breakwater" },
                                  sort: SongOrder(field: .added), grouping: nil, genres: false,
                                  generation: 0, recents: 0, favorites: 0, retry: 0)
        let page = try await request.page(api, offset: 0, stats: .init())
        try #require(page.total == 2)
        let window = SongWindow(request: request, total: page.total, stats: .init(), rows: page.rows)
        let first = try #require(page.rows.first?.track)
        var draft = TagDraft(first)
        draft.title = "Renamed"
        _ = try await api.updateTrackMetadata(try #require(draft.patch(for: first)))
        let all = try await window.resolve([0, 1], kept: [], api: api)
        #expect(all.count == 2)
        #expect(all.first { $0.key == first.key }?.title == "Renamed")
    }

    @Test func removingPlaylistRowsSaysSoAndUndoPutsThemBack() async throws {
        let library = PrivateLibrary()
        defer { library.close() }
        try FileManager.default.createDirectory(at: library.music, withIntermediateDirectories: true)
        for name in ["One", "Two", "Three"] {
            try taggedWave(title: name, artist: "Breakwater", album: "Rows", genre: "Jazz")
                .write(to: library.music.appending(path: "\(name).wav"))
        }
        let api = try await library.start()
        _ = try await library.addMusic()
        let job = try await api.startJob(.with { $0.kind = .scan })
        try await eventually { library.player.finishedJobs.contains { $0.id == job.jobID && $0.success } }
        let keys = Dictionary(try await api.getTracks(.init()).items.map { ($0.title, $0.key) }, uniquingKeysWith: { first, _ in first })
        let ordered = try ["One", "Two", "Three"].map { try #require(keys[$0]) }
        let id = try await api.createPlaylist(.with { $0.name = "Rows"; $0.keys = ordered }).id
        await library.player.loadPlaylists()
        let playlist = try #require(library.player.playlists.first { $0.id == id })
        try #require(library.player.capabilities.playlists == .reorder)
        await library.player.removeRows([1], from: playlist)
        #expect(library.player.playlists.first { $0.id == id }?.trackKeys == [ordered[0], ordered[2]])
        let notice = try #require(library.player.notices.visible.last { $0.text == fluent("track_removed_from_playlist") })
        let undo = try #require(notice.undo)
        undo()
        try await eventually { library.player.playlists.first { $0.id == id }?.trackKeys == ordered }
    }
}
