import Foundation
import KopuzProto
import Testing
import SwiftUI
@testable import Kopuz

@Test func sleepTimerReflectsTheDaemonClockAndOriginalChoice() {
    var state = Kopuz_V1_PlayerState()
    #expect(SleepTimer(state).choice == nil)
    state.sleep.endOfTrack = .init()
    #expect(SleepTimer(state).choice == .endOfTrack)
    state.nowMs = 285_000
    state.sleep.deadline = .with { $0.atMs = 300_000; $0.durationMs = 300_000 }
    let timer = SleepTimer(state)
    #expect(timer.choice == .minutes(5))
    #expect(abs((timer.deadline?.timeIntervalSinceNow ?? 0) - 15) < 1)
    state.clearSleep()
    #expect(SleepTimer(state).deadline == nil)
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

@Test @MainActor func backFromSearchRestoresTheUnderlyingPage() {
    let shell = Shell()
    shell.open(.playlist("original"))
    shell.query = "album"
    shell.open(.playlist("result"))
    shell.query = "other"
    #expect(shell.path.isEmpty)
    #expect(shell.canGoBack)
    shell.goBack()
    #expect(!shell.searching)
    #expect(shell.path == [.playlist("original")])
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

@Test func publicHubRemoteControlRequiresOptIn() {
    var config = Kopuz_V1_Config()
    #expect(config.usesPublicHub)
    config.hubRemoteControlEnabled = true
    #expect(!config.allowsRemoteControl)
    config.hubURL = " https://PUBLIC-SYNC.KOPUZ.MOE.:443/hub "
    #expect(config.usesPublicHub)
    config.hubPublicRemoteControlEnabled = true
    #expect(config.allowsRemoteControl)
    config.hubURL = "https://public-sync.kopuz.moe.example.org"
    config.hubRemoteControlEnabled = false
    #expect(!config.usesPublicHub)
    #expect(!config.allowsRemoteControl)
}

@Test func shuffledPlaylistMatchesBothIdentityAndOrder() {
    let songs = ["one", "two", "one"].map { key in Track.with { $0.key = key } }
    var queue = Kopuz_V1_QueueSnapshot.with {
        $0.context = .playlist("first")
        $0.items = [songs[2], songs[0], songs[1]]
        $0.shuffleOrder = [2, 0, 1]
        $0.position = 0
    }
    #expect(queue.matches(.playlist("first"), tracks: songs))
    #expect(!queue.matches(.playlist("second"), tracks: songs))
    #expect(!queue.matches(.playlist("first"), tracks: queue.items))
    #expect(queue.physicalIndex == 2)
    queue.shuffleOrder[0] = 4
    #expect(queue.physicalIndex == nil)
    #expect(!queue.matches(.playlist("first"), tracks: songs))
}

@Test func bundledDaemonPrefersTheAppHelper() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let macOS = root.appendingPathComponent("MacOS")
    let sibling = macOS.appendingPathComponent("kopuzd")
    let helper = root.appendingPathComponent("Helpers/Kopuz.app/Contents/MacOS/kopuzd")
    #expect(Daemon.bundledDaemon(in: macOS) == nil)
    for file in [sibling, helper] {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data().write(to: file)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: file.path)
        #expect(Daemon.bundledDaemon(in: macOS) == file)
    }
}

@Test @MainActor func songAndVideoVersionsAndReadLimits() {
    var track = Track()
    #expect(track.cut == nil)
    track.counterpart.version = .video
    #expect(track.cut == .song)
    track.counterpart.version = .song
    #expect(track.cut == .video)
    #expect(VideoFeed.length(at: 0, end: .max) == 2 * 1024 * 1024)
    #expect(VideoFeed.length(at: 50, end: 75) == 25)
    #expect(VideoFeed.length(at: 76, end: 75) == 0)
}

@Test @MainActor func languageSelectionUsesSharedCatalogs() {
    let original = Strings.selected
    defer { Strings.useLanguage(original) }
    #expect(Strings.language(for: "pt_BR.UTF-8") == "pt-BR")
    #expect(Strings.language(for: "el-GR") == "gr")
    #expect(Strings.language(for: "vi") == "vi-VN")
    #expect(Strings.language(for: "C") == nil)
    #expect(Strings.language(for: "zh-Hans") == "zh-CN")
    Strings.useLanguage("ru")
    #expect(fluent("playlist_track_count", ["count": "22"]) == "22 трека")
    #expect(fluent("playlist_track_count", ["count": "11"]) == "11 треков")
    Strings.useLanguage("ar")
    #expect(fluent("is_rtl") == "true")
    Strings.useLanguage("tr")
    #expect(fluent("home") == "Ana Sayfa")
    Strings.useLanguage("en")
    #expect(fluent("home") == "Home")
}

@Test func editedColorsKeepValidHexValuesAndNames() throws {
    #expect(ThemeColors.normalizedHex(" #3bA ") == "#33bbaa")
    #expect(ThemeColors.normalizedHex("FFAA31") == "#ffaa31")
    for value in ["", "#", "1f", "abcde", "00000011", "##fff", "xyz", "ＦＦＦ"] {
        #expect(ThemeColors.normalizedHex(value) == nil)
    }
    let seed = try #require(Color(hex: "#88c0d0"))
    for dark in [true, false] {
        let vars = ThemeColors.generated(from: seed, dark: dark)
        #expect(Set(vars.keys) == Set(ThemeColors.keys))
        #expect(vars.values.allSatisfy { ThemeColors.normalizedHex($0) != nil })
        let ratio = try #require(ThemeColors.minimumContrast(vars))
        #expect(ratio >= 4.5)
    }
    let theme = ThemeDocument(name: "Winter", vars: ["accent": "#204260"])
    let url = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString + ".kopuz-theme.json")
    defer { try? FileManager.default.removeItem(at: url) }
    try JSONEncoder().encode(theme).write(to: url)
    let imported = try ThemeDocument(importing: url)
    #expect(imported == theme)
}

@Test func unmodifiedThemeWarnsWhileRenderedInkHasContrast() throws {
    for bg in ["#12131c", "#878787", "#f7f2ef"] {
        let source = ["bg": bg, "raised": bg, "text": bg, "text-muted": bg]
        #expect(ThemeColors.minimumContrast(source) == 1)
        let palette = WindowTheme(source).colors
        let ground = try #require(palette["bg"])
        for key in ["text", "text-muted"] {
            let ink = try #require(palette[key])
            #expect(ThemeColors.contrast(ink, on: ground) >= 4.5)
        }
    }
}

@Test func presetRowTextMeetsContrastOnBothSurfaces() throws {
    for preset in ThemeColors.builtIns {
        let rendered = WindowTheme(preset.vars).colors
        for key in ["text", "text-muted", "accent-soft"] {
            let ink = try #require(rendered[key])
            for surface in ["bg", "raised"] {
                let ground = try #require(rendered[surface])
                #expect(ThemeColors.contrast(ink, on: ground) >= 4.5, "\(preset.id) \(key) on \(surface)")
            }
        }
    }
}

@Test func themesReadKopuzAndWallpaperColors() throws {
    for item in ThemeColors.builtIns {
        #expect(Set(item.vars.keys) == Set(ThemeColors.keys))
    }
    let flat = try ThemeColors.parse(Data(##"{"bg":"#202020","accent":"#1255ee","danger":"oops","unknown":"#ff0000"}"##.utf8))
    #expect(flat == ["bg": "#202020", "accent": "#1255ee"])
    let wal = try ThemeColors.parse(Data(##"{"special":{"background":"#010203"},"colors":{"color4":"#ff1122"}}"##.utf8))
    #expect(wal["bg"] == "#010203")
    #expect(wal["accent"] == "#ff1122")
    #expect(throws: CocoaError.self) { try ThemeColors.parse(Data("{}".utf8)) }
}

@Test func systemAndTheDaemonDefaultFollowMacAppearance() {
    var config = Kopuz_V1_Config()
    for id in ["", "system", "default", "album-art", "unknown", "live"] {
        config.theme = id
        #expect(ThemeColors.background(for: config, live: [:]) == nil)
    }
    config.theme = "default-dark"
    #expect(ThemeColors.background(for: config, live: [:]) == "#000000")
    config.theme = "amoled"
    #expect(ThemeColors.background(for: config, live: [:]) == "#000000")
    config.theme = "live"
    #expect(ThemeColors.background(for: config, live: ["bg": "#123456"]) == "#123456")
}

@Test func fragmentedVideoFindsThePictureAtTheAudioClock() throws {
    var bytes = Data()
    func word(_ value: UInt32) {
        withUnsafeBytes(of: value.bigEndian) { bytes.append(contentsOf: $0) }
    }
    word(8)
    bytes.append(Data("moov".utf8))
    word(56)
    bytes.append(Data("sidx".utf8))
    for value: UInt32 in [0, 1, 1000, 0, 5, 2, 3000, 5000, 0x90000000, 1000, 2500, 0x90000000] {
        word(value)
    }
    let index = try #require(VideoIndex(bytes, total: 4069))
    #expect(index.initialization.count == 8)
    #expect(index.segments.count == 2)
    #expect(index.segments[0].offset == 69)
    #expect(index.segments[1].offset == 3069)
    #expect(index.segments[1].duration == 2.5)
    #expect(index.index(at: 4.99) == 0)
    #expect(index.index(at: 5) == 1)
    #expect(index.index(at: 7.5) == 1)
    #expect(VideoIndex(bytes, total: 4068) == nil)
    for count in bytes.indices {
        #expect(VideoIndex(bytes.prefix(count), total: 4069) == nil)
    }
    bytes[52] = 0x80
    #expect(VideoIndex(bytes, total: 4069) == nil)
}

@Test func fullScreenShelvesDistributeSpareSpaceWithoutResizingCovers() {
    #expect(shelfSpacing(width: 1367, tile: 170) * 6 + 7 * 170 == 1367)
    #expect(shelfSpacing(width: 1170, tile: 150) == 20)
    #expect(shelfSpacing(width: 0, tile: 170) == 18)
    #expect(shelfSpacing(width: 480, tile: 170) == 18)
}

@Test @MainActor func homeBannerFollowsPlaybackWithoutWaitingForHistory() throws {
    let old = Album.with {
        $0.id = "old"
        $0.artwork.target.album = $0.id
    }
    let feed = HomePage.Feed(jumpBackIn: [old])
    var track = Track.with {
        $0.key = "new"
        $0.albumID = "new-album"
        $0.artwork.target.track = $0.key
    }
    #expect(feed.banner(for: nil)?.artwork == old.artwork)
    #expect(feed.banner(for: track)?.artwork == track.artwork)
    #expect(HomePage.Feed().banner(for: track)?.artwork == track.artwork)
    track.key = "next"
    track.artwork.target.track = track.key
    let banner = try #require(feed.banner(for: track))
    #expect(banner.artwork == track.artwork)
    #expect(banner.albumID == track.albumID)
    guard case .song(let row, _) = banner else {
        Issue.record("The current song should take precedence over listening history")
        return
    }
    #expect(row.key == "next")
    #expect(HomePage.Feed().banner(for: nil) == nil)
}

@Test @MainActor func homeBannerNeverSubstitutesUnrelatedAlbumArtwork() {
    let album = Album.with {
        $0.id = "matching"
        $0.artwork.target.album = $0.id
    }
    let feed = HomePage.Feed(jumpBackIn: [.with { $0.id = "other" }, album])
    var track = Track.with { $0.key = "stream" }
    #expect(feed.banner(for: track)?.artwork == nil)
    track.albumID = album.id
    #expect(feed.banner(for: track)?.artwork == album.artwork)
    track.artwork.target.track = track.key
    #expect(feed.banner(for: track)?.artwork == track.artwork)
}

@Test @MainActor func lyricScrollFitsBetweenRapidLines() {
    let lines = [3000, 3100, 3100, 5200].map { time in
        Kopuz_V1_LyricLine.with { $0.startMs = UInt64(time) }
    }
    #expect(LyricsPane.transitionDuration(for: -1, in: lines) == 0.35)
    #expect(LyricsPane.transitionDuration(for: 0, in: lines) == 0.05)
    #expect(LyricsPane.transitionDuration(for: 1, in: lines) == 0)
    #expect(LyricsPane.transitionDuration(for: 3, in: lines) == 0.35)
}

@Test @MainActor func videoFrameFitsWideAndPortraitPictures() {
    let bounds = CGSize(width: 480, height: 480)
    #expect(MusicVideo.fittedSize(CGSize(width: 1920, height: 1080), in: bounds) == CGSize(width: 480, height: 270))
    #expect(MusicVideo.fittedSize(CGSize(width: 1080, height: 1920), in: bounds) == CGSize(width: 270, height: 480))
    #expect(MusicVideo.fittedSize(bounds, in: bounds) == bounds)
}

@Test func artworkAccentAdaptsToTheWindowAppearance() throws {
    #expect(ThemeColors.artworkAccent([.white, .black], scheme: .dark) == nil)
    let warm = Color(red: 1, green: 0.2, blue: 0.1)
    let dark = try #require(ThemeColors.artworkAccent([.gray, warm], scheme: .dark))
    let light = try #require(ThemeColors.artworkAccent([.gray, warm], scheme: .light))
    #expect(ThemeColors.hex(dark) != ThemeColors.hex(light))
    #expect(ThemeColors.hex(dark) != ThemeColors.hex(try #require(ThemeColors.artworkAccent([.blue], scheme: .dark))))
}

@Test func coverAccentsKeepContrastAcrossHues() throws {
    for hue in stride(from: 0.0, to: 1, by: 1.0 / 12) {
        let sample = Color(hue: hue, saturation: 1, brightness: 1)
        let dark = try #require(ThemeColors.artworkAccent([sample], scheme: .dark))
        let light = try #require(ThemeColors.artworkAccent([sample], scheme: .light))
        #expect(ThemeColors.luminance(dark) >= 0.419)
        #expect(ThemeColors.luminance(light) <= 0.131)
    }
}

@Test func attributesAndCardinalCategories() {
    let catalog = Strings.parse("""
        greeting = Hello
            .tooltip = A hint
                with more detail
        next = Next
        """)
    #expect(catalog == ["greeting": "Hello", "next": "Next"])
    #expect([0, 1, 2, 3, 11, 100].map { Strings.cardinal($0, language: "ar") }
            == ["zero", "one", "two", "few", "many", "other"])
    #expect(Strings.cardinal(21, language: "pl") == "many")
    #expect(Strings.cardinal(21, language: "uk") == "one")
    #expect(Strings.cardinal(1, language: "zh-CN") == "other")
}

@Test func linksRouteAliasesAndKeepSignInSeparateFromTheSourceDraft() throws {
    func parse(_ value: String) throws -> DeepLink? { DeepLink(try #require(URL(string: "kopuz://" + value))) }
    #expect(try parse("open/downloader") == .page(.downloads))
    #expect(try parse("open/search") == .search(""))
    for (alias, tab) in ["audio": "sound", "library": "general", "hub": "account", "connectivity": "advanced"] {
        #expect(try parse("open/settings/" + alias) == .settings(tab))
    }
    #expect(try parse("open/settings/bogus") == nil)
    guard case .addSource(let offer) = try parse("add-source/test?username=a%2Bb&password=p%26q&name=Demo") else {
        Issue.record("Missing source offer")
        return
    }
    #expect(offer.values == ["name": "Demo"])
    #expect(offer.username == "a+b")
    #expect(offer.password == "p&q")
}

@Test func pinsUseKindForIdentityAndKeepTheStoredID() throws {
    let album = Pins.Pin(kind: .album, id: "1", name: "A")
    let folder = Pins.Pin(kind: .folder, id: "1", name: "F")
    #expect(album.id != folder.id)
    let data = try JSONEncoder().encode(folder)
    let values = try JSONDecoder().decode([String: String].self, from: data)
    #expect(values == ["kind": "folder", "id": "1", "name": "F"])
}

@Test func wordTimingKeepsProviderSpacingAndFillsEachChunkUntilTheNext() {
    let line = Kopuz_V1_LyricLine.with {
        $0.endMs = 900
        $0.chunks = [.with { $0.text = "one "; $0.startMs = 100 }, .with { $0.text = "two"; $0.startMs = 500 }]
    }
    let spans = line.sungSpans
    #expect(spans.map(\.text).joined() == "one two")
    #expect(spans.map(\.span) == [SungSpan(start: 100, end: 500), SungSpan(start: 500, end: 900)])
    #expect(SungFill.progress(spans[0].span, at: 50) == 0)
    #expect(SungFill.progress(spans[0].span, at: 300) == 0.5)
    #expect(SungFill.progress(spans[0].span, at: 700) == 1)
    let held = Kopuz_V1_LyricLine.with { $0.chunks = [.with { $0.text = "la"; $0.startMs = 0 }, .with { $0.text = "la"; $0.startMs = 9000 }] }
    #expect(held.sungSpans.map(\.span.end) == [2000, 9600])
}

@Test func videoIndexReadsLargeBoxesAndPresentationTime() throws {
    var bytes = Data()
    func word(_ value: UInt32) {
        withUnsafeBytes(of: value.bigEndian) { bytes.append(contentsOf: $0) }
    }
    word(1)
    bytes.append(Data("moov".utf8))
    word(0)
    word(70000)
    bytes.append(Data(count: 70000 - bytes.count))
    word(1)
    bytes.append(Data("sidx".utf8))
    for value: UInt32 in [0, 60, 0x01000000, 1, 1000, 0, 2500, 0, 0, 1, 500, 4000, 0x90000000] {
        word(value)
    }
    var needsMore = false
    #expect(VideoIndex(bytes.prefix(65536), total: 70560, needsMore: &needsMore) == nil)
    #expect(needsMore)
    let index = try #require(VideoIndex(bytes, total: 70560))
    #expect(index.segments.first?.start == 2.5)
    #expect(index.segments.first?.offset == 70060)
    bytes[8] = 0xff
    #expect(VideoIndex(bytes, total: .max) == nil)
}

@Test func outputKindsDrawTheirOwnGlyph() {
    #expect(Kopuz_V1_OutputKind.airPlay.symbol == "airplayaudio")
    #expect(Kopuz_V1_OutputKind.bluetooth.symbol == "headphones")
    #expect(Kopuz_V1_OutputKind.cast.symbol == "tv.and.mediabox")
    #expect(Kopuz_V1_OutputKind.builtIn.symbol == "hifispeaker")
    #expect(Kopuz_V1_OutputKind.unspecified.symbol == "hifispeaker")
}

@Test func trackShortcutsRequireExactModifiers() {
    #expect(TrackShortcut(.return, modifiers: []) == .play)
    #expect(TrackShortcut(.return, modifiers: .shift) == .playNext)
    #expect(TrackShortcut(.escape, modifiers: []) == .clear)
    #expect(TrackShortcut(.delete, modifiers: []) == .delete)
    #expect(TrackShortcut(.deleteForward, modifiers: []) == .delete)
    #expect(TrackShortcut(.delete, modifiers: .command) == nil)
    #expect(TrackShortcut(.return, modifiers: [.control, .shift]) == nil)
    #expect(TrackShortcut("d", modifiers: []) == nil)
    for modifier in [EventModifiers.control, .command] {
        #expect(TrackShortcut(.return, modifiers: modifier) == .enqueue)
        #expect(TrackShortcut("a", modifiers: modifier) == .selectAll)
        #expect(TrackShortcut("d", modifiers: modifier) == .favorite)
    }
}

@Test func optionArrowMovesOnlyOneRowWithinThePlaylist() {
    var selection = RowSelection()
    #expect(selection.movableRow(by: 1, count: 3) == nil)
    selection.cursor = 0
    #expect(selection.movableRow(by: -1, count: 3) == nil)
    #expect(selection.movableRow(by: 1, count: 3) == 0)
    selection.pick(2, extending: false)
    selection.cursor = 0
    #expect(selection.movableRow(by: -1, count: 3) == 2)
    #expect(selection.movableRow(by: 1, count: 3) == nil)
    selection.pick(1, extending: false)
    #expect(selection.movableRow(by: 1, count: 3) == nil)
}

@Test func selectionReplacesOnlyTheExtendedRange() {
    var selection = RowSelection()
    selection.pick(0, extending: false)
    selection.pick(3, extending: false)
    selection.pick(7, extending: true)
    #expect(Array(selection.picked) == [0, 3, 4, 5, 6, 7])
    selection.pick(5, extending: true)
    #expect(Array(selection.picked) == [0, 3, 4, 5])
    selection.pick(1, extending: true)
    #expect(Array(selection.picked) == [0, 1, 2, 3])
    selection.clear()
    #expect(selection.picked.isEmpty)
    #expect(selection.cursor == 1)
}

@Test func selectionRetainsOccurrencesWhenAPlaylistRefreshes() {
    var selection = RowSelection()
    selection.pick(2, extending: false)
    selection.pick(3, extending: false)
    selection.reconcile(old: ["a", "b", "a", "c"], new: ["a", "a", "b"])
    #expect(Array(selection.picked) == [1])
    selection.selectAll(3)
    selection.reconcile(old: ["a", "a", "b"], new: ["a", "a", "b", "c"])
    #expect(selection.picked.count == 4)
}

@Test func libraryFiltersUseInclusiveYearsAndOmitInactiveConstraints() {
    var filter = LibraryFilter()
    #expect(filter.tracks == Kopuz_V1_TrackFilter())
    #expect(filter.albums == Kopuz_V1_AlbumQuery())
    filter.search = "Björk"
    filter.genre = "Pop"
    filter.decade = 1990
    filter.favorites = true
    filter.downloaded = true
    #expect(filter.tracks.favorite && filter.tracks.downloaded)
    #expect(filter.tracks.search == filter.albums.search)
    #expect(filter.tracks.genre == "Pop")
    #expect(filter.tracks.yearFrom == 1990 && filter.albums.yearTo == 1999)
    #expect(LibraryFilter.decades(1983, 2004) == [1980, 1990, 2000])
    #expect(LibraryFilter.decades(0, 2004).isEmpty)
    #expect(LibraryFilter.decades(2010, 2000).isEmpty)
}

@Test func playlistGridFiltersInsideFoldersAndRetainsFolderOrder() {
    let entries = ["Beta", "Alpha", "Delta", "Gamma"].enumerated().map { index, name in
        Playlist.with {
            $0.id = name
            $0.name = name
            $0.trackKeys = Array(repeating: "track", count: index + 1)
        }
    }
    let folder = Kopuz_V1_PlaylistFolderInfo.with {
        $0.id = "folder"
        $0.name = "Mixes"
        $0.playlistIds = ["Gamma", "Alpha"]
    }
    func grid(_ query: String = "", inside: Bool = false, by order: GridOrder = .title, descending: Bool = false) -> [LibraryCard] {
        LibraryCard.playlists(entries, folders: [folder], inside: inside ? folder : nil,
                              filter: LibraryFilter(search: query), sort: order, descending: descending,
                              server: false, downloads: ["track"])
    }
    #expect(grid().map(\.title) == ["Mixes", "Beta", "Delta"])
    #expect(grid("ALP").map(\.title) == ["Alpha"])
    #expect(grid("mIx").map(\.title) == ["Mixes"])
    #expect(grid(inside: true).map(\.title) == ["Gamma", "Alpha"])
    #expect(grid(by: .songs, descending: true).map(\.title) == ["Mixes", "Delta", "Beta"])
    #expect(grid().last?.downloaded == 3)
    #expect(GridOrder.played.albumField == .lastPlayed)
    #expect(GridOrder.genre.albumField == .genre)
    #expect(GridFacet.albums.sorting.contains(.genre))
    #expect(GridOrder.albums.artistField == .albumCount)
}

@Test func libraryUsesDaemonOrderingAndStableLocalQualitySorts() {
    let order = SongOrder(field: .added, order: .reverse)
    let added = order.query(.init(genre: "Jazz", decade: 1970), favorites: true)
    #expect(added.sortFields.first?.field == .dateAdded)
    #expect(added.sortFields.first?.descending == true)
    #expect(added.favorite && added.genre == "Jazz" && added.yearTo == 1979)
    let byPlays = SongOrder(field: .plays, order: .forward).query(.init(), favorites: false)
    #expect(byPlays.sort == .playCount && byPlays.reverse)
    let liked = SongOrder(field: .liked).query(.init(), favorites: true)
    #expect(liked.favorite && liked.sort == .unspecified && liked.sortFields.isEmpty)
    let rows = [16, 24, 16].enumerated().map { index, value in
        LibrarySong(id: index, track: .with { $0.bitDepth = UInt32(value) })
    }
    #expect(rows.sorted(using: SongOrder(field: .depth, order: .reverse)).map(\.id) == [1, 0, 2])
}

@Test func libraryWindowKeepsGlobalPositionsAndGroupBoundaries() {
    var request = SongRequest(source: "test", filter: .init(), sort: SongOrder(field: .title),
                              grouping: nil, genres: false, generation: 1, recents: 0, favorites: 0, retry: 0)
    var window = SongWindow(request: request, total: 404, stats: .init(), rows: [])
    window.pages[2] = [LibrarySong(id: 400, track: .with { $0.key = "last" })]
    #expect(window[399] == nil)
    #expect(window[400]?.track.key == "last")
    #expect(window.keys == nil)
    request = SongRequest(source: "test", filter: .init(), sort: SongOrder(field: .year),
                          grouping: .year, genres: false, generation: 1, recents: 0, favorites: 0, retry: 0)
    let rows = [0, 1991, 1991, 2021].enumerated().map { index, year in
        LibrarySong(id: index, track: .with { $0.key = String(index) }, year: UInt32(year))
    }
    window = SongWindow(request: request, total: 4, stats: .init(), rows: rows)
    #expect(window.groups.map(\.rows) == [0..<1, 1..<3, 3..<4])
    #expect(window.groups[1].title == "1991")
    #expect(window.keys == ["0", "1", "2", "3"])
}

@Test @MainActor func noticesRememberMutedJobsAndExpireOnlyTransientMessages() throws {
    let name = "kopuz.tests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    var history = NoticeHistory()
    let job = Notice(level: .error, text: "Scan failed", job: .scan)
    #expect(job.timeout == nil)
    #expect(job.wanted(in: defaults))
    defaults.set(true, forKey: "notifications.hideJob.\(Kopuz_V1_JobKind.scan.rawValue)")
    history.record(job, show: job.wanted(in: defaults))
    #expect(history.visible.isEmpty)
    #expect(history.history.first?.text == "Scan failed")
    history.record(job, show: true)
    history.record(job, show: true)
    #expect(history.visible == [job])
    #expect(history.history.first?.repeats == 3)
    let undo = Notice(level: .info, text: "Removed") {}
    #expect(undo.timeout == .seconds(6))
    history.record(undo, show: true)
    #expect(history.history.first?.undo == nil)
    #expect(history.visible.last?.undo != nil)
    for index in 0..<115 {
        history.record(.init(level: .warning, text: "Notice \(index)"), show: false)
    }
    #expect(history.history.count == 100)
    #expect(history.history.first?.text == "Notice 114")
    #expect(history.history.last?.text == "Notice 15")
    #expect(history.unseen == 100)
    defaults.set(true, forKey: "notifications.hideErrors")
    #expect(!Notice(level: .error, text: "Error").wanted(in: defaults))
    #expect(Notice(level: .info, text: "Info").timeout == .seconds(4))
    #expect(Daemon.mismatch(0).contains("Update the music service"))
    #expect(Daemon.mismatch(.max).contains("Update the Kopuz app"))
}

@Test @MainActor func sharedStatusViewsLayOutInACompactColumn() {
    _ = NSApplication.shared
    let content = VStack {
        NoticeToast(notice: .init(level: .error, text: "Unable to load this album"))
        Loadable(value: Optional<[Int]>.none, error: "No connection") { _ in EmptyView() }
            .retryableLoad(id: 1) {}
        Loadable(value: [Int](), error: nil, isEmpty: \.isEmpty, emptyAction: ("Add Songs", {})) { _ in EmptyView() }
        NotificationBell()
    }.frame(width: 420)
    let host = NSHostingView(rootView: content)
    #expect(host.fittingSize.width == 420)
    #expect(host.fittingSize.height > 100)
}

@Test @MainActor func filterAndSectionHistoryRestoreDetailsWithoutSteppingThroughTyping() throws {
    let name = "kopuz.tests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    defaults.set("library", forKey: "navigation.start")
    let shell = Shell(defaults: defaults)
    #expect(shell.section == .library)
    let songs = shell.filter(for: .library)
    songs.wrappedValue.search = "Rock"
    songs.wrappedValue.search = "Rock and Roll"
    #expect(!shell.canGoBack)
    songs.wrappedValue.genre = "Rock"
    shell.open(.playlist("a"))
    shell.select(.artists)
    shell.goBack()
    #expect(shell.section == .library)
    #expect(shell.path == [.playlist("a")])
    shell.goBack()
    #expect(songs.wrappedValue.genre == "Rock")
    shell.goBack()
    #expect(songs.wrappedValue == LibraryFilter(search: "Rock and Roll"))
    #expect(!shell.canGoBack)
    shell.goForward()
    shell.goForward()
    shell.goForward()
    #expect(shell.section == .artists)
    #expect(!shell.canGoForward)
    let restored = Shell(defaults: defaults)
    #expect(restored.filter(for: .library).wrappedValue.genre == "Rock")
    shell.goBack()
    shell.open(.playlist("b"))
    #expect(!shell.canGoForward)
    shell.sourceChanged()
    #expect(!shell.canGoBack)
    #expect(shell.section == .home)
    #expect(!songs.wrappedValue.narrowed)
}

@Test @MainActor func sidebarPreferencesPersistAndRetainAllDestinations() throws {
    let name = "kopuz.tests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let layout = SidebarLayout(defaults: defaults)
    layout.move(.home, by: -1)
    #expect(layout.destinations.first == .home)
    layout.move(.discover, by: -1)
    layout.visible(.genres).wrappedValue = false
    layout.covers = false
    layout.right = true
    layout.width = 320
    let restored = SidebarLayout(defaults: defaults)
    #expect(restored.destinations.first == .discover)
    #expect(Set(restored.destinations) == Set(Destination.roots))
    #expect(!restored.visible(.genres).wrappedValue)
    #expect(!restored.covers)
    #expect(restored.separate && restored.width == 320)
}

@Test @MainActor func scrubbersSnapBufferRangesAndClampKeyboardSteps() {
    let ranges: [Kopuz_V1_BufferedRange] = [
        .with { $0.start = 2; $0.end = 4 },
        .with { $0.total = 1000; $0.start = 100; $0.end = 400 },
        .with { $0.total = 1000; $0.start = 407; $0.end = 500 },
        .with { $0.total = 1000; $0.start = 700; $0.end = 1100 },
    ]
    #expect(Scrubber.ranges(ranges, played: 0.06) == [0.06...0.5, 0.7...1])
    #expect(Scrubber.ranges(ranges, played: 0) == [0.1...0.5, 0.7...1])
    #expect(Scrubber.adjusted(0.5, key: .leftArrow, duration: 100) == 0.45)
    #expect(Scrubber.adjusted(0.5, key: .rightArrow, duration: 10) == 1)
    #expect(Scrubber.adjusted(0.5, key: .pageUp, duration: 200) == 0.75)
    #expect(Scrubber.adjusted(0.5, key: .pageDown, duration: 60) == 0)
    #expect(Scrubber.adjusted(0.5, key: .end, duration: 100) == 1)
    #expect(Scrubber.adjusted(0.5, key: .home, duration: 100) == 0)
    #expect(Scrubber.adjusted(0.5, key: .upArrow, duration: nil) == 0.55)
    #expect(Scrubber.adjusted(0.5, key: .return, duration: nil) == nil)
}

@Test @MainActor func volumeAccumulatesWheelMotionAndIgnoresEchoWhileHeld() async throws {
    var wheel = VolumeWheel()
    #expect(wheel.change(30, precise: true, step: 0.1) == 0)
    #expect(wheel.change(30, precise: true, step: 0.1) == 0.1)
    #expect(wheel.change(8, precise: false, step: 0.1) == 0.3)
    #expect(wheel.change(-1, precise: false, step: 0) == 0)
    let player = Daemon()
    #expect(player.volumeSymbol == "speaker.slash.fill")
    player.holdingVolume = true
    player.setVolume(0.3)
    try await player.handle(.with { $0.playerState.rev = 1; $0.playerState.volume = 0.84 })
    #expect(player.volume == 0.3)
    #expect(player.volumeSymbol == "speaker.wave.1.fill")
    player.holdingVolume = false
    try await player.handle(.with { $0.playerState.rev = 2; $0.playerState.volume = 0.84 })
    #expect(player.volume == 0.84)
    #expect(player.volumeSymbol == "speaker.wave.3.fill")
    let track = Track.with { $0.format = "flac"; $0.bitDepth = 24; $0.khz = 44100 }
    #expect(track.qualityLine == "FLAC · 24-bit · 44.1 kHz")
}

@Test func queueOnlyStopsFollowingWhenTheCurrentSongLeavesTheViewport() {
    var follow = QueueFollow()
    follow.visibility(false, of: 6, current: 6)
    #expect(follow.enabled)
    follow.visibility(true, of: 6, current: 6)
    follow.visibility(false, of: 6, current: 7)
    #expect(follow.enabled)
    follow.visibility(true, of: 7, current: 7)
    follow.visibility(false, of: 7, current: 7)
    #expect(!follow.enabled)
    follow.visibility(true, of: 7, current: 7)
    #expect(!follow.enabled)
    follow.resume()
    #expect(follow.enabled)
    follow.visibility(false, of: 7, current: 7)
    #expect(!follow.enabled)
}

@Test func queueOptimisticEditsKeepIndicesAndDurationInSync() {
    var contents = QueueContents((0..<4).map { index in
        .with {
            $0.index = UInt32(index)
            $0.track.key = String(index)
            $0.track.durationMs = UInt64(index + 1) * 1000
        }
    })
    #expect(contents.duration == 10_000)
    contents.move(0, to: 2)
    #expect(contents.items.map(\.track.key) == ["1", "2", "0", "3"])
    contents.move(3, to: 0)
    #expect(contents.items.map(\.index) == [0, 1, 2, 3])
    contents.remove([0, 2])
    #expect(contents.items.map(\.track.key) == ["1", "0"])
    #expect(contents.items.map(\.index) == [0, 1])
    #expect(contents.duration == 3000)
}

@Test func lyricGapsRespectBackingVocalsAndPreserveParentIndices() {
    var lyrics = Kopuz_V1_Lyrics()
    lyrics.synced = [
        .with { $0.startMs = 5000; $0.endMs = 6000; $0.text = "A" },
        .with { $0.startMs = 5500; $0.endMs = 8000; $0.background = true; $0.parentLineIndex = 0 },
        .with { $0.startMs = 12999; $0.text = "B" },
        .with { $0.startMs = 24999; $0.text = "C"; $0.oppositeTurn = true },
        .with { $0.startMs = 25000; $0.background = true; $0.parentLineIndex = 3 },
    ]
    lyrics.insertInterludes()
    #expect(lyrics.synced.map(\.startMs) == [0, 5000, 5500, 12999, 19999, 24999, 25000])
    #expect(lyrics.synced[0].endMs == 5000)
    #expect(lyrics.synced[2].parentLineIndex == 1)
    #expect(lyrics.synced[5].oppositeTurn)
    #expect(lyrics.synced[6].parentLineIndex == 5)
}

@Test func plainReadingsKeepBlankLinesAndTolerateShortLists() {
    var lyrics = Kopuz_V1_Lyrics()
    lyrics.plain = "あ\n\nえ\nお"
    lyrics.plainRomanized = ["a", "", "e"]
    #expect(lyrics.plainLines.map(\.text) == ["あ", "", "え", "お"])
    #expect(lyrics.plainLines.map(\.reading) == ["a", "", "e", ""])
}

@Test func homeArrangementsAreSeparateAndStayWithinBounds() throws {
    var local = HomeLayout(catalog: false)
    local.move(.forYou, by: -1)
    #expect(local.order.first == .forYou)
    local.move(.featured, by: -1)
    local.hidden.insert(.listen)
    local.resize(180)
    #expect(local.height == 220)
    local.resize(990)
    #expect(local.height == 800)
    let data = try JSONEncoder().encode(local)
    #expect(HomeLayout(data: data, catalog: false) == local)
    let catalog = HomeLayout(data: data, catalog: true)
    #expect(catalog.order.filter { !catalog.hidden.contains($0) } == [.forYou, .catalog, .playlists])
    local.order[0] = .forYou
    let invalid = try JSONEncoder().encode(local)
    #expect(HomeLayout(data: invalid, catalog: false) == HomeLayout(catalog: false))
}

@Test @MainActor func homeRanksByUIDAndKeepsSinglesInHistory() {
    func song(_ uid: String, _ artist: String, album: String = "") -> Track {
        .with {
            $0.key = "ref:\(uid)"
            $0.title = uid
            $0.uid = uid
            $0.artist = artist
            $0.albumID = album
            $0.credits = [.with { $0.key = artist; $0.name = artist }]
        }
    }
    let songs = [song("a", "One", album: "A"), song("b", "Two"),
                 song("c", "One", album: "A"), song("d", "Unknown Artist")]
    let album = Album.with { $0.id = "A"; $0.title = "First"; $0.artist = "One" }
    let feed = HomePage.Feed(recents: songs, jumpBackIn: [album])
    #expect(feed.jump.count == 2)
    #expect(feed.jump.first?.albumID == "A")
    let ranks = HomePage.Feed.ranked(songs, counts: ["a": 2, "b": 4, "c": 3, "d": 6])
    #expect(ranks.map(\.name) == ["One", "Two"])
    #expect(ranks.map(\.plays) == [5, 4])
}

@Test @MainActor func menuBarLyricSkipsBackingVocalsAndInstrumentalPauses() {
    var lyrics = Kopuz_V1_Lyrics()
    lyrics.synced = [
        .with { $0.startMs = 1000; $0.endMs = 6000; $0.text = "Lead" },
        .with { $0.startMs = 2000; $0.background = true; $0.text = "Backing" },
        .with { $0.startMs = 17000; $0.text = "Next" },
    ]
    lyrics.insertInterludes()
    #expect(PlaybackMenu.lyric(lyrics.synced, at: 0.1) == nil)
    #expect(PlaybackMenu.lyric(lyrics.synced, at: 2.5) == "Lead")
    #expect(PlaybackMenu.lyric(lyrics.synced, at: 6) == nil)
    #expect(PlaybackMenu.lyric(lyrics.synced, at: 12) == nil)
    #expect(PlaybackMenu.lyric(lyrics.synced, at: 17) == "Next")
}

@Test @MainActor func menuBarKeepsTransportDisabledWithoutASong() {
    let menu = NSMenu()
    PlaybackMenu.shared.menuNeedsUpdate(menu)
    #expect(menu.items.prefix(3).map(\.isEnabled) == [false, false, false])
    #expect(menu.items.filter { !$0.isSeparatorItem }.count == 7)
    PlaybackMenu.shared.menuNeedsUpdate(menu)
    #expect(menu.items.filter { !$0.isSeparatorItem }.count == 7)
}

@Test @MainActor func reassignmentRequiresConfirmationAndSurvivesRelaunch() throws {
    let name = "KopuzShortcutTests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let shortcuts = Shortcuts(defaults: defaults)
    let key = try #require(shortcuts.combo(.next))
    #expect(shortcuts.set(.previous, to: key) == .next)
    #expect(shortcuts.combo(.next) == key)
    #expect(shortcuts.combo(.previous) == Command.previous.standard)
    #expect(shortcuts.set(.previous, to: key, reassign: true) == nil)
    let reopened = Shortcuts(defaults: defaults)
    #expect(reopened.combo(.next) == nil)
    #expect(reopened.combo(.previous) == key)
    #expect(reopened.set(.next, to: Command.next.standard) == .previous)
    reopened.resetAll()
    #expect(reopened.combo(.next) == key)
    #expect(reopened.combo(.previous) == Command.previous.standard)
    #expect(Set(Command.Group.allCases.flatMap(\.commands)) == Set(Command.allCases))
}

@Test func settingsIndexMatchesDescriptionsAndSeparatesCategories() {
    let entries = SettingEntry.entries
    #expect(Set(entries.map(\.id)).count == entries.count)
    #expect(entries.filter { $0.matches("EMBEDDED lyrics") }.map(\.id) == ["preferLocalLyrics"])
    #expect(entries.filter { $0.matches("shortcuts volume") }.count == 2)
    #expect(entries.filter { $0.matches("not-a-setting") }.isEmpty)
    #expect(String(describing: Kopuz_V1_SettingKey.lyricsOffsetMs) == "lyricsOffsetMs")
    #expect(Kopuz_V1_ConfigEdit.OneOf_Edit.lyricsOffsetMs(50).settingKey == .lyricsOffsetMs)
}

@Test func palettePrefixesOnlyNarrowAtTheBeginning() {
    #expect(PaletteQuery(" >  play ").section == .commands)
    #expect(!PaletteQuery(">play").needsSearch)
    #expect(PaletteQuery(" # Coastal  ").text == "Coastal")
    #expect(PaletteQuery("#Coastal").section == .albums)
    #expect(PaletteQuery("@First").section == .artists)
    #expect(PaletteQuery(":mix").section == .playlists)
    #expect(PaletteQuery("Live @ home").section == nil)
    #expect(PaletteQuery("Live @ home").text == "Live @ home")
}

@Test @MainActor func palettePromotesOneMatchAndArrowsFollowItsID() {
    let tracks = ["DTMF Live", "DTMF"].map { title in Track.with { $0.key = title; $0.title = title } }
    let songs = tracks.map { PaletteItem.song($0, queue: tracks) }
    let matches = PaletteItem.rankedMusic(songs, for: "dtmf")
    #expect(matches.map(\.section) == [.top, .songs])
    #expect(matches.map(\.id) == songs.reversed().map(\.id))
    #expect(PaletteItem.next(nil, step: 1, in: matches) == songs.last?.id)
    #expect(PaletteItem.next(nil, step: -1, in: matches) == songs.first?.id)
    #expect(PaletteItem.next(songs.first?.id, step: 1, in: matches) == songs.last?.id)
    #expect(PaletteItem.next(songs.last?.id, step: -1, in: matches) == songs.first?.id)
    #expect(PaletteItem.next(nil, step: 1, in: []) == nil)
}

@Test @MainActor func searchFieldUsesThePaletteForNavigationAndPlainReturn() async throws {
    let suite = UUID().uuidString
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let palette = Palette(defaults: defaults)
    let shell = Shell(defaults: defaults)
    palette.isOpen = true
    let controller = NSHostingController(rootView: PaletteView(shell: shell, palette: palette))
    let window = NSWindow(contentViewController: controller)
    defer { window.orderOut(nil) }
    window.setContentSize(NSSize(width: 940, height: 640))
    func findField(_ view: NSView) -> SearchField.Field? {
        if let field = view as? SearchField.Field { return field }
        for child in view.subviews {
            if let field = findField(child) { return field }
        }
        return nil
    }
    func update() async throws {
        try await Task.sleep(for: .milliseconds(50))
        controller.view.layoutSubtreeIfNeeded()
    }
    try await update()
    let field = try #require(findField(controller.view))
    #expect(field.focusRingType == .none)
    #expect(!field.isBezeled && !field.drawsBackground)
    #expect((field.font?.pointSize ?? 0) > NSFont.systemFontSize)
    let editor = NSTextView()
    func send(_ selector: Selector) -> Bool {
        field.control(field, textView: editor, doCommandBy: selector)
    }
    field.setAccessibilityValue("dtmf")
    try await update()
    #expect(send(#selector(NSResponder.moveDown(_:))))
    #expect(send(#selector(NSResponder.moveUp(_:))))
    #expect(send(#selector(NSResponder.cancelOperation(_:))))
    try await update()
    #expect(field.stringValue.isEmpty)
    #expect(palette.isOpen)
    field.setAccessibilityValue("dtmf")
    try await update()
    #expect(send(#selector(NSResponder.insertNewline(_:))))
    #expect(shell.query == "dtmf")
    #expect(!palette.isOpen)
}

@Test @MainActor func paletteActivationFollowsTheClickedResultAcrossUpdates() throws {
    let track = Track.with { $0.key = "dtmf"; $0.title = "DTMF" }
    let live = Track.with { $0.key = "dtmf-live"; $0.title = "DTMF Live" }
    let song = PaletteItem.song(track, queue: [live, track])
    let setting = PaletteItem.setting(SettingEntry("appearance", "liveThemePath", "Live theme",
                                                  "Reload a theme file when it changes."))
    var actions: [String] = []
    let command = PaletteItem(id: "play", section: .commands, title: "Play") { actions.append("play") }
    let previous = [setting, command]
    let updated = [song, command, setting]
    #expect(PaletteItem.selected(nil, in: previous, defaultToFirst: false) == nil)
    #expect(PaletteItem.selected(song.id, in: previous, defaultToFirst: true) == nil)
    #expect(setting.searchTerms(matching: "dtmf").allSatisfy { PaletteView.score($0, "dtmf") == nil })
    for clicked in [song, setting, command] {
        let item = try #require(PaletteItem.selected(clicked.id, in: updated, defaultToFirst: false))
        item.action.activate { chosen, queue in
            #expect(queue.map(\.key) == ["dtmf-live", "dtmf"])
            actions.append(chosen.key)
        } open: { entry in
            actions.append(entry.tab)
        } showTab: { _ in
            Issue.record("Unexpected tab activation")
        }
    }
    #expect(actions == ["dtmf", "appearance", "play"])
}

@Test @MainActor func paletteHistorySeparatesCommandsAndSearchesAndHonorsOptOut() throws {
    let name = "KopuzPaletteTests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let palette = Palette(defaults: defaults)
    for value in ["next", "previous", "queue", "next", "mini"] { palette.remember(value) }
    for value in ["#Coast", "TRACK", " track ", "@artist", "  "] { palette.rememberSearch(value) }
    palette.limit = 3
    palette.currentFirst = false
    let restored = Palette(defaults: defaults)
    #expect(restored.limit == 3)
    #expect(!restored.currentFirst)
    #expect(restored.recent == ["mini", "next", "queue"])
    #expect(restored.searches == ["@artist", "track", "#Coast"])
    restored.history = false
    restored.remember("toggle")
    restored.rememberSearch("private")
    let reopened = Palette(defaults: defaults)
    #expect(reopened.recent.isEmpty && reopened.searches.isEmpty)
    #expect(!reopened.history)
}

@Test @MainActor func paletteActionsStayScopedToTheirTarget() {
    let song = Track.with { $0.key = "first"; $0.title = "First" }
    let actions = PaletteTarget.track(song).actions()
    #expect(actions.contains { $0.id == "action-enqueue" })
    #expect(!actions.contains { $0.id == "action-artist" || $0.id == "action-album" })
    let playlist = Playlist.with { $0.id = "p"; $0.name = "Empty" }
    let empty = PaletteTarget.playlist(playlist).actions()
    #expect(!empty.contains { $0.id == "action-play" || $0.id == "action-export" })
    #expect(empty.contains { $0.id == "action-pin" })
}

@Test func downloadBatchesKeepFailuresAndForgetOlderJobs() {
    var batch = DownloadBatch()
    batch.update(job: "a", statuses: [
        .with { $0.key = "one"; $0.state = .downloadItemDownloading },
        .with { $0.key = "two"; $0.state = .downloadItemQueued },
        .with { $0.key = "three"; $0.state = .downloadItemFailed },
    ])
    #expect(batch.inFlight == ["one", "two"])
    batch.update(job: "a", statuses: [.with { $0.key = "two"; $0.state = .downloadItemDownloading }])
    #expect(batch.failed == ["three"])
    #expect(batch.items.map(\.state) == [.done, .downloading, .failed])
    batch.finish(id: "a", success: true)
    #expect(batch.pending == 0)
    #expect(batch.items.map(\.state) == [.done, .done, .failed])
    batch.update(job: "b", statuses: [.with { $0.key = "three" }])
    batch.finish(id: "a", success: true)
    #expect(batch.job == "b")
    #expect(batch.items.map(\.id) == ["three"])
    #expect(batch.failed.isEmpty)
    batch.finish(id: "b", success: false)
    #expect(batch.failed == ["three"])
}

@Test @MainActor func jobsRespectSchedulingAndStopRequests() async throws {
    let daemon = Daemon()
    var finished = Kopuz_V1_JobFinished.with { $0.id = "scan"; $0.kind = .scan; $0.automatic = true; $0.ok = true }
    #expect(JobOutcome(finished, stopped: false).notification == nil)
    try await daemon.handle(.with { $0.jobProgress = .with { $0.kind = .scan; $0.id = "scan" } })
    #expect(daemon.runningJobs.count == 1)
    try await daemon.handle(.with { $0.jobFinished = finished })
    #expect(daemon.runningJobs.isEmpty)
    #expect(daemon.finishedJobs.first?.success == true)
    #expect(daemon.notices.history.isEmpty)
    finished.ok = false
    #expect(JobOutcome(finished, stopped: false).notification?.level == .error)
    #expect(JobOutcome(finished, stopped: true).notification == nil)
    finished.ok = true
    finished.automatic = false
    #expect(JobOutcome(finished, stopped: false).notification?.level == .info)
}

@Test func uploadQueueAcceptsUniqueAudioAndRejectsLargeFiles() throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: directory) }
    let small = directory.appendingPathComponent("song.wav")
    let large = directory.appendingPathComponent("large.wav")
    try Data([1]).write(to: small)
    try Data([1]).write(to: large)
    let file = try FileHandle(forWritingTo: large)
    try file.truncate(atOffset: UploadEntry.maxBytes + 1)
    try file.close()
    var entries: [UploadEntry] = []
    #expect(UploadEntry.append([small, small, large, directory.appendingPathComponent("note.txt")], to: &entries))
    #expect(!UploadEntry.append([small], to: &entries))
    try #require(entries.count == 2)
    #expect(entries[0].status == .waiting)
    #expect(entries[0].size == 1)
    guard case .failed = entries[1].status else { Issue.record("Oversized upload accepted"); return }
}

@Test @MainActor func unsupportedSourceToolsLayOutAndIgnoreUnrelatedJobs() {
    let source = Source.with { $0.name = "Upload test" }
    let upload = NSHostingView(rootView: MusicUploadSheet(source: source))
    #expect(upload.fittingSize.width >= 520)
    let rip = NSHostingView(rootView: RipSheet())
    #expect(rip.fittingSize.width >= 460)
    let session = RipSession()
    session.present(["song"])
    session.finished(JobOutcome(.with { $0.kind = .scan; $0.id = "unrelated" }, stopped: false))
    #expect(session.keys == ["song"])
    #expect(session.message == nil)
}

@MainActor
@Test func scrollingAListNeverAdjustsVolume() throws {
    // Record delivery synchronously without AppKit's animated scrolling or a visible window.
    final class ListView: NSView {
        var offset: CGFloat = 0
        override func scrollWheel(with event: NSEvent) { offset -= event.scrollingDeltaY }
    }

    _ = NSApplication.shared
    let root = NSView(frame: NSRect(x: 0, y: 0, width: 520, height: 360))
    let list = NSScrollView(frame: root.bounds)
    list.hasVerticalScroller = true
    let rows = ListView(frame: NSRect(x: 0, y: 0, width: 400, height: 1800))
    list.documentView = rows
    root.addSubview(list)
    let receiver = VolumeScroll.Receiver(frame: NSRect(x: 340, y: 20, width: 140, height: 24))
    root.addSubview(receiver)
    root.layoutSubtreeIfNeeded()
    var volume: Float = 0.6
    receiver.adjust = { volume += $0 }
    receiver.step = { 0.05 }
    let control = NSPoint(x: 380, y: 31)
    let row = NSPoint(x: 150, y: 210)
    receiver.eventType = { .leftMouseDown }
    #expect(root.hitTest(control) !== receiver)
    receiver.eventType = { .scrollWheel }
    for precise in [false, true] {
        let raw = try #require(CGEvent(scrollWheelEvent2Source: nil, units: precise ? .pixel : .line,
                                       wheelCount: 1, wheel1: precise ? -60 : -1, wheel2: 0, wheel3: 0))
        let event = try #require(NSEvent(cgEvent: raw))
        let before = volume
        let initialOffset = rows.offset
        let target = try #require(root.hitTest(row))
        #expect(target !== receiver)
        target.scrollWheel(with: event)
        let scrolled = rows.offset
        #expect(scrolled > initialOffset)
        #expect(volume == before)
        let hit = try #require(root.hitTest(control))
        #expect(hit === receiver)
        hit.scrollWheel(with: event)
        #expect(abs(volume - (before - 0.05)) < 0.0001)
        #expect(rows.offset == scrolled)
    }
    receiver.step = { 0 }
    #expect(root.hitTest(control) !== receiver)
}

@Test func presentationNeedsADistinctScreenAndAvoidsTheLibrary() {
    let main = CGRect(x: 0, y: 80, width: 1440, height: 820)
    let secondary = CGRect(x: -1920, y: 0, width: 1920, height: 1080)
    #expect(PlayerWindow.otherDisplayFrame(in: [], library: nil) == nil)
    #expect(PlayerWindow.otherDisplayFrame(in: [main], library: main) == nil)
    #expect(PlayerWindow.otherDisplayFrame(in: [main, main], library: main) == nil)
    #expect(PlayerWindow.otherDisplayFrame(in: [main, secondary], library: main) == secondary)
    #expect(PlayerWindow.otherDisplayFrame(in: [main, secondary], library: secondary) == main)
    #expect(PlayerWindow.otherDisplayFrame(in: [main, secondary], library: nil) == secondary)
}
