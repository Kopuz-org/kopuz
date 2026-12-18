import Foundation
import KopuzProto
import SwiftUI
import Synchronization
import Testing
@testable import Kopuz

/// Guards the causes perf/ found for per-frame rebuilds of the main window.
struct RedrawTests {
    private static let sources = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("Sources/Kopuz")

    private static func source(_ name: String) throws -> String {
        try String(contentsOf: sources.appendingPathComponent(name), encoding: .utf8)
    }

    @Test @MainActor func playerChoosesOneLayoutForTheAvailableWidth() {
        func mode(_ width: CGFloat, buttons: Int = 2, output: CGFloat = 30, volume: Bool = true) -> PlayerBar.Density {
            PlayerBar.density(width: width, buttons: buttons, output: output, volume: volume)
        }
        #expect(mode(958) == .full)
        #expect(mode(698) == .noSlider)
        #expect(mode(640) == .essential)
        #expect(mode(350) == .compact)
        #expect(mode(698, volume: false) == .full)
        #expect(mode(698, output: 136) == .compact)
        #expect(mode(698, buttons: 0, output: 0) == .full)
    }

    @Test @MainActor func splitTransitionsOnlyReflowAtPaneEdges() async {
        let page = PageInsets()
        func update(_ sidebar: CGFloat, _ inspector: CGFloat, resizing: Bool = false) {
            page.update(EdgeInsets(top: 0, leading: sidebar, bottom: 0, trailing: inspector), resizing: resizing)
        }

        update(260, 290)
        for width in stride(from: 242, through: 0, by: -2) {
            update(CGFloat(width), 290)
            #expect(page.value?.leading == 0)
            #expect(page.value?.trailing == 290)
        }
        for width in stride(from: 2, through: 260, by: 2) {
            update(CGFloat(width), 290)
            #expect(page.value?.leading == 0)
        }
        await page.settlement?.value
        #expect(page.value?.leading == 260)

        update(260, 246)
        #expect(page.value?.trailing == 0)
        update(260, 0)
        update(260, 40)
        #expect(page.value?.trailing == 0)
        let pending = page.settlement
        update(260, 320, resizing: true)
        await pending?.value
        #expect(page.value?.trailing == 320)
    }

    @Test func detailAndSearchUseLayoutBreakpoints() throws {
        for name in ["DetailPages.swift", "SearchPage.swift"] {
            #expect(try !Self.source(name).contains("onGeometryChange(for: CGFloat.self)"))
        }
    }

    /// A live resize writes the window and split view frames to the app's defaults on every frame,
    /// and each write re-evaluates every view holding an @AppStorage.
    @Test func mainWindowViewsKeepOutOfAppStorage() throws {
        let files = try FileManager.default.contentsOfDirectory(atPath: Self.sources.path)
            .filter { $0.hasSuffix(".swift") && $0 != "Settings.swift" }
        for file in files {
            let text = try Self.source(file)
            let uses = text.split(separator: "\n").filter {
                $0.contains("@AppStorage") && !$0.trimmingCharacters(in: .whitespaces).hasPrefix("//")
            }
            #expect(uses.isEmpty, "\(file) holds @AppStorage: \(uses)")
        }
    }

    /// A bound ScrollPosition over a grid is rewritten as each row crosses the top, rebuilding the
    /// page and every tile on each frame of a scroll.
    @Test func libraryGridsJumpWithoutABoundScrollPosition() throws {
        let grid = try Self.source("LibraryGrid.swift")
        #expect(grid.contains("ScrollViewReader"))
        #expect(!grid.contains(".scrollPosition($"))
        #expect(try !Self.source("LibraryPage.swift").contains(".scrollPosition($"))
    }

    @Test func appStartsWithOverlayScrollersEvenWithAlwaysInTheArgumentDomain() async {
        await #expect(processExitsWith: .success) {
            let defaults = UserDefaults.standard
            var arguments = defaults.volatileDomain(forName: UserDefaults.argumentDomain)
            arguments["AppleShowScrollBars"] = "Always"
            arguments["scrollBars.followSystem"] = false
            defaults.setVolatileDomain(arguments, forName: UserDefaults.argumentDomain)
            KopuzLauncher.configureScrollBars()
            await MainActor.run {
                guard NSScroller.preferredScrollerStyle == .overlay, NSScrollView().scrollerStyle == .overlay else {
                    exit(1)
                }
            }
        }
    }

    @Test func followingTheSystemLeavesTheScrollBarPreferenceAlone() throws {
        let defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
        defaults.setVolatileDomain(["scrollBars.followSystem": true, "AppleShowScrollBars": "Always"],
                                   forName: UserDefaults.argumentDomain)
        KopuzLauncher.configureScrollBars(in: defaults)
        #expect(defaults.string(forKey: "AppleShowScrollBars") == "Always")
    }

    @Test func movingInspectorClipsOnlyTheCoveredPartOfThePage() {
        let frame = CGRect(x: 0, y: 0, width: 990, height: 748)
        for overlap: CGFloat in [0, 0.5, 120, 290] {
            let clip = TrailingEdge(inset: overlap).path(in: frame).boundingRect
            #expect(clip.maxX == frame.maxX - overlap)
            #expect(clip.minX < -420)
            #expect(clip.minY < 0)
            #expect(clip.maxY > frame.maxY)
        }
    }

    @Test func tableDefinesOneDragExclusion() throws {
        let bar = try Self.source("PlayerBar.swift")
        #expect(!bar.contains(".toolbarBackground("))
        let table = try #require(bar.components(separatedBy: "private struct TableScrollReport: ViewModifier").last)
        #expect(table.contains(".contentShape(.interaction, Rectangle())"))
    }

    @Test @MainActor func motionDurationsRespectTheGeneralOverride() {
        #expect(MotionSetting.full.durationScale == 1)
        #expect(MotionSetting.reduced.durationScale == 0.4)
        #expect(MotionSetting.off.adjusted(.default) == nil)
        #expect(MotionSetting.reduced.adjusted(nil) == nil)
        let window = WindowPreferences()
        var config = Kopuz_V1_Config()
        config.reduceAnimations = true
        window.update(config)
        #expect(window.motion == .off)
        #expect(window.reduceAnimations)
    }

    @Test func coverTintPreservesThePaletteAndRejectsUnreadableAccents() throws {
        let gray = Color(red: 0.4, green: 0.4, blue: 0.4)
        let red = Color(red: 1, green: 0, blue: 0)
        #expect(abs(ThemeColors.chroma(red) - 113.36) < 0.1)
        #expect(ThemeColors.chroma(gray) < 15)
        #expect(ThemeColors.artworkAccent([gray], scheme: .dark) == nil)
        let preset = WindowTheme(["bg": "#2e3440", "accent": "#55ff88"])
        let cover = WindowTheme(samples: [red], scheme: .dark)
        let applied = preset.applying(cover, albumTheme: false, accent: .on)
        #expect(applied.glass == preset.glass)
        #expect(applied.scheme == preset.scheme)
        #expect(applied.light == applied.artwork)
        let ink = try #require(applied.artwork)
        let ground = try #require(preset.colors["bg"])
        #expect(ThemeColors.contrast(ink, on: ground) >= 3)
        #expect(preset.wearing(ground) == preset)
        #expect(preset.applying(cover, albumTheme: false, accent: .sheet) == preset)
        #expect(preset.applying(cover, albumTheme: false, accent: .off) == preset)
        let untinted = preset.applying(cover, albumTheme: true, accent: .off)
        #expect(untinted.light == nil)
        #expect(untinted.glass == cover.glass)
    }

    @Test @MainActor func windowBackgroundAndFontFollowSavedConfiguration() async throws {
        let window = WindowPreferences()
        var config = Kopuz_V1_Config()
        config.coverArtBackground = true
        config.customBackgroundPath = "/missing/picture"
        config.customFontPath = "/missing/font"
        config.coverArtDarkening = 75
        config.coverArtBlur = 35
        window.update(config)
        #expect(window.backdrop.cover)
        #expect(window.backdrop.path == config.customBackgroundPath)
        #expect(window.backdrop.opacity == 0.25)
        #expect(window.backdrop.radius == 35)
        #expect(window.fontPath == config.customFontPath)
        #expect(await BackgroundImage.thumbnail(config.customBackgroundPath) == nil)
        #expect(await InterfaceFont.load(config.customFontPath, size: 13) == nil)
        #expect(InterfaceFont.installed("Kopuz missing family", size: 13) == nil)
        #expect(InterfaceFont.installed("Helvetica", size: 13) != nil)
        config.customBackgroundPath = ""
        config.customFontPath = ""
        window.update(config)
        #expect(window.backdrop.path.isEmpty)
        #expect(window.fontPath.isEmpty)
    }

    @Test @MainActor func glassKeepsItsThemeWhenTheWindowResignsFocus() throws {
        var environment = EnvironmentValues()
        for theme in [WindowTheme(["bg": "#2e3440"]), WindowTheme(["bg": "#fef9dd"]),
                      WindowTheme(samples: [.blue], scheme: .dark)] {
            environment.windowTheme = theme
            environment.appearsActive = true
            let tint = try #require(environment.glassTint)
            #expect(environment.inactiveGlassTint == nil)
            environment.appearsActive = false
            #expect(environment.inactiveGlassTint == tint)
            #expect(environment.glassTint == tint)
            environment.appearsActive = true
            #expect(environment.inactiveGlassTint == nil)
            #expect(environment.glassTint == tint)
        }
        environment.windowTheme = WindowTheme()
        environment.appearsActive = false
        #expect(environment.glassTint == nil)
        #expect(environment.inactiveGlassTint == nil)
    }

    @Test @MainActor func unrelatedSavesLeaveWindowAndThemeAlone() {
        let window = WindowPreferences()
        var config = Kopuz_V1_Config.with {
            $0.theme = "nord"
            $0.showRowImages = true
            $0.language = "en"
        }
        window.update(config)
        let changed = Mutex(false)
        withObservationTracking {
            _ = window.theme
            _ = window.usesArtwork
            _ = window.livePath
            _ = window.language
            _ = window.reduceAnimations
            _ = window.showRowImages
            _ = window.showSourceToggle
            _ = window.playerBarAtTop
            _ = window.fullscreenUsePlayerBar
        } onChange: {
            changed.withLock { $0 = true }
        }
        config.preferLocalLyrics.toggle()
        window.update(config)
        window.update(config)
        #expect(!changed.withLock { $0 })
        #expect(window.theme.colors["bg"] == Color(hex: "#2e3440"))
        config.theme = "album-art"
        window.update(config)
        #expect(changed.withLock { $0 })
        #expect(window.usesArtwork)
        #expect(window.theme.colors.isEmpty)
    }

    @Test @MainActor func artworkThemeIgnoresPositionAndMetadata() async throws {
        let player = Daemon()
        var state = Kopuz_V1_PlayerState.with {
            $0.intent.committed.token = 7
            $0.row.key = "song"
            $0.row.artwork.version = 1
        }
        try await player.handle(.with { $0.playerState = state })
        let changed = Mutex(false)
        withObservationTracking {
            _ = player.playingArtwork
        } onChange: {
            changed.withLock { $0 = true }
        }
        try await player.handle(.with {
            $0.position.token = 7
            $0.position.positionMs = 5500
        })
        #expect(player.position() == 5.5)
        state.row.title = "Renamed"
        try await player.handle(.with { $0.playerState = state })
        #expect(!changed.withLock { $0 })
        state.row.artwork.version = 2
        try await player.handle(.with { $0.playerState = state })
        #expect(changed.withLock { $0 })
        #expect(player.playingArtwork?.version == 2)
    }

    @Test func unchangedLiveThemeIsNotReadAgain() async throws {
        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: directory) }
        let url = directory.appending(path: "live.json")
        try Data(##"{"bg":"#2e3440"}"##.utf8).write(to: url)
        let first = await ThemeColors.readLive(path: url.path, since: nil)
        let (date, vars) = try #require(first)
        let same = await ThemeColors.readLive(path: url.path, since: date)
        #expect(same == nil)
        #expect(WindowTheme(vars) == WindowTheme(["bg": "#2E3440"]))
    }

    @Test @MainActor func settingsObserveOnlyTheirKey() {
        let key = UUID().uuidString
        let otherKey = UUID().uuidString
        defer {
            UserDefaults.standard.removeObject(forKey: key)
            UserDefaults.standard.removeObject(forKey: otherKey)
        }
        let size = WindowSetting(wrappedValue: BarSize.normal, key)
        let settings = WindowSetting(wrappedValue: BarSize.normal, key)
        let other = WindowSetting(wrappedValue: false, otherKey)
        let changed = Mutex(false)
        withObservationTracking {
            _ = size.wrappedValue
        } onChange: {
            changed.withLock { $0 = true }
        }
        other.wrappedValue = true
        #expect(!changed.withLock { $0 })
        settings.projectedValue.wrappedValue = .large
        #expect(changed.withLock { $0 })
        #expect(size.wrappedValue == .large)
        #expect(UserDefaults.standard.string(forKey: key) == "large")
    }

    @Test @MainActor func onlyTheFirstFavoriteInvalidatesTheMixAndLeavesHomeAlone() async throws {
        let daemon = Daemon()
        let feed = Mutex(false)
        let mix = Mutex(false)
        withObservationTracking {
            _ = daemon.generation(.albums)
            _ = daemon.generation(.recents)
        } onChange: {
            feed.withLock { $0 = true }
        }
        withObservationTracking {
            _ = HomeMix(daemon: daemon).body
        } onChange: {
            mix.withLock { $0 = true }
        }
        daemon.setFavorite("first", true)
        #expect(!mix.withLock { $0 })
        daemon.receiveFavorites(["first"])
        #expect(mix.withLock { $0 })
        mix.withLock { $0 = false }
        withObservationTracking {
            _ = HomeMix(daemon: daemon).body
        } onChange: {
            mix.withLock { $0 = true }
        }
        daemon.setFavorite("second", true)
        daemon.receiveFavorites(["first", "second"])
        #expect(!mix.withLock { $0 })
        try await daemon.handle(.with { $0.libraryInvalidated.table = .favorites })
        #expect(!feed.withLock { $0 })
        try await daemon.handle(.with { $0.libraryInvalidated.table = .albums })
        #expect(feed.withLock { $0 })
    }

    @Test @MainActor func resizingAShelfOnlyInvalidatesControlsAtItsEdges() {
        let paging = ShelfPaging()
        paging.update(.init(offset: 10, visible: 600, content: 2400))
        let changed = Mutex(false)
        withObservationTracking {
            _ = paging.overflow
            _ = paging.back
            _ = paging.forward
        } onChange: {
            changed.withLock { $0 = true }
        }
        for width in 601...940 {
            paging.update(.init(offset: 50, visible: CGFloat(width), content: 2400))
        }
        #expect(!changed.withLock { $0 })
        #expect(paging.target(1) == 990)
        #expect(paging.target(-1) == 0)
        paging.update(.init(offset: 1460, visible: 940, content: 2400))
        #expect(changed.withLock { $0 })
        #expect(!paging.forward)
    }

    @Test @MainActor func tableFeedbackOnlyInvalidatesRowsWhenVisibilityChanges() async throws {
        let key = UUID().uuidString
        defer { UserDefaults.standard.removeObject(forKey: key) }
        let columns = SongColumns(key)
        let changed = Mutex(false)
        withObservationTracking {
            _ = columns.value
        } onChange: {
            changed.withLock { $0 = true }
        }
        var state = columns.value
        state[visibility: "title"] = .visible
        columns.binding.wrappedValue = state
        #expect(!changed.withLock { $0 })
        state[visibility: SongField.artist.rawValue] = .hidden
        columns.binding.wrappedValue = state
        #expect(changed.withLock { $0 })
        try await Task.sleep(for: .milliseconds(250))
        #expect(SongColumns(key).value == state)
    }

    @Test @MainActor func columnPreferencesKeepSwiftUIEncoding() {
        let key = UUID().uuidString
        defer { UserDefaults.standard.removeObject(forKey: key) }
        let original = AppStorage(wrappedValue: TableColumnCustomization<LibrarySong>(), key)
        original.wrappedValue[visibility: "artist"] = .hidden
        let columns = WindowSetting(wrappedValue: TableColumnCustomization<LibrarySong>(), key)
        #expect(columns.wrappedValue[visibility: "artist"] == .hidden)
        columns.wrappedValue[visibility: "album"] = .visible
        let saved = AppStorage(wrappedValue: TableColumnCustomization<LibrarySong>(), key)
        #expect(saved.wrappedValue[visibility: "album"] == .visible)
    }

    @Test @MainActor func automaticToolbarMetricsAndPlaybackProminence() throws {
        #expect(InterfaceScale.overrideSize(at: 100) == nil)
        #expect(InterfaceScale.overrideSize(at: 110) == nil)
        #expect(InterfaceScale.overrideSize(at: 80) == .small)
        #expect(InterfaceScale.overrideSize(at: 125) == .large)
        let source = try Self.source("InterfaceScale.swift")
        #expect(!source.contains(#".transformEnvironment(\.controlSize)"#))
        let home = try Self.source("HomePage.swift")
        let play = try #require(home.range(of: #".accessibilityLabel(daemon.playing ? fluent("pause") : fluent("play"))"#))
        let action = home[play.upperBound...].trimmingCharacters(in: .whitespacesAndNewlines)
        #expect(action.hasPrefix(".pageAction(prominent: true, circle: true)"))
        #expect(try Self.source("Appearance.swift").contains(".buttonStyle(.glassProminent)"))
    }

    @Test @MainActor func switchingInspectorKeepsToolbarAndPicker() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.pane)
            defer { (shell.inspector, shell.pane) = previous }
            shell.inspector = true
            shell.pane = .queue
            let controller = NSHostingController(rootView: InspectorColumn(room: ColumnRoom()).modifier(InterfaceScale()))
            let window = NSWindow(
                contentRect: NSRect(x: 0, y: 0, width: 520, height: 480),
                styleMask: [.titled, .resizable, .fullSizeContentView], backing: .buffered, defer: false
            )
            defer { window.orderOut(nil) }
            window.toolbar = NSToolbar(identifier: "Inspector")
            window.contentViewController = controller
            @MainActor func picker(in view: NSView) -> NSSegmentedControl? {
                if let control = view as? NSSegmentedControl { return control }
                for child in view.subviews {
                    if let control = picker(in: child) { return control }
                }
                return nil
            }
            let root = try #require(window.contentView?.superview)
            root.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(50))
            let toolbar = try #require(window.toolbar)
            let item = try #require(toolbar.items.first)
            let view = try #require(item.view)
            view.layoutSubtreeIfNeeded()
            let control = try #require(picker(in: view))
            for (index, pane) in [(1, Pane.lyrics), (0, .queue)] {
                control.selectedSegment = index
                control.sendAction(control.action, to: control.target)
                try await Task.sleep(for: .milliseconds(50))
                root.layoutSubtreeIfNeeded()
                #expect(shell.pane == pane)
                #expect(window.toolbar === toolbar)
                #expect(toolbar.items.first === item)
                let updated = try #require(item.view)
                #expect(picker(in: updated) === control)
            }

            let lyricsChanged = Mutex(false)
            withObservationTracking {
                _ = shell.showsInspectorLyrics
            } onChange: {
                lyricsChanged.withLock { $0 = true }
            }
            for visible in [false, true] {
                shell.inspector = visible
                try await Task.sleep(for: .milliseconds(50))
                root.layoutSubtreeIfNeeded()
                #expect(toolbar.items.first === item)
                let updated = try #require(item.view)
                #expect(picker(in: updated) === control)
            }
            #expect(!lyricsChanged.withLock { $0 })
            shell.pane = .lyrics
            #expect(lyricsChanged.withLock { $0 })
            #expect(shell.showsInspectorLyrics)
        }
    }

    @Test @MainActor func sidebarDisclosurePersists() {
        let shell = Shell.shared
        let before = shell.libraryExpanded
        defer { shell.libraryExpanded = before }
        shell.libraryExpanded = !before
        #expect(UserDefaults.standard.object(forKey: "sidebar.library") as? Bool == !before)
    }
}
