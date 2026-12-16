#if KOPUZ_PERF
import AppKit
import KopuzProto

/// The scripted Kopuz scenarios perf/run.sh measures. Started when `KOPUZ_PERF_OUT` names the
/// file to write; the app quits when they are done.
@MainActor
enum PerfScenarios {
    static func startIfRequested() {
        let env = ProcessInfo.processInfo.environment
        switch env["KOPUZ_PERF_APPEARANCE"] {
        case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
        case "light": NSApp.appearance = NSAppearance(named: .aqua)
        default: break
        }
        guard let output = env["KOPUZ_PERF_OUT"] else { return }
        let only = env["KOPUZ_PERF_ONLY"].map { Set($0.split(separator: ",").map(String.init)) }
        let speed = CGFloat(Double(env["KOPUZ_PERF_SPEED"] ?? "") ?? 40)
        let rounds = Int(env["KOPUZ_PERF_ROUNDS"] ?? "") ?? 1
        Task { await run(output: output, only: only, speed: speed, rounds: rounds) }
    }

    private static func run(output: String, only: Set<String>?, speed: CGFloat, rounds: Int) async {
        let daemon = Daemon.shared
        let shell = Shell.shared
        while !daemon.connected { try? await Task.sleep(for: .milliseconds(100)) }
        try? await Task.sleep(for: .seconds(1))
        guard let window = NSApp.windows.first(where: { $0.canBecomeMain && $0.isVisible }) else { return }
        window.setFrame(NSRect(x: 0, y: 0, width: 1280, height: 800), display: true)
        let h = PerfHarness(window: window, output: output, theme: Preferences.shared.config.theme)
        func wanted(_ name: String) -> Bool { only?.contains(name) ?? true }
        /// The page's scroll view once the destination has replaced the previous page: the same
        /// view under the detail column for half a second, with at least `minHeight` of content.
        func scroller(minHeight: CGFloat) async -> NSScrollView? {
            var found: NSScrollView?
            var steady = 0
            await h.wait(upTo: 900) {
                let current = h.pageScrollView()
                steady = current != nil && current === found ? steady + 1 : 0
                found = current
                return steady >= 30 && (found?.documentView?.frame.height ?? 0) >= minHeight
            }
            return found
        }
        func measureScroll(_ name: String, _ destination: Destination, minHeight: CGFloat) async {
            guard wanted(name) else { return }
            shell.select(destination)
            await h.frames(30)
            guard let scroll = await scroller(minHeight: minHeight) else {
                NSLog("perf: no scroll view for %@", name)
                return
            }
            await h.frames(90)
            h.scrollToTop(scroll)
            await h.frames(30)
            await h.measure(name) { await h.scrollToEnd(of: scroll, speed: speed, limit: 900) }
        }
        let albums = (try? await daemon.api?.getAlbums(.with { $0.page.limit = 6 }))?.albums ?? []

        if let shots = ProcessInfo.processInfo.environment["KOPUZ_PERF_SHOTS"] {
            for (name, destination) in [("songs", Destination.library), ("albums", .albums)] {
                shell.select(destination)
                await h.frames(30)
                guard let scroll = await scroller(minHeight: 3000) else { continue }
                h.scrollToTop(scroll)
                await h.frames(60)
                capture(window, to: "\(shots)/\(name)-top.png")
                for _ in 0..<15 {
                    h.scroll(at: h.centre(of: scroll), dy: 40)
                    await h.frame()
                }
                await h.frames(60)
                capture(window, to: "\(shots)/\(name)-scrolled.png")
            }
        }

        for _ in 0..<rounds {
            if only?.contains("inspector-switch") == true {
                shell.pane = .queue
                shell.inspector = true
                await h.frames(60)
                for pane in [Pane.lyrics, .queue, .lyrics, .queue] {
                    await h.measure("inspector-\(pane.rawValue)") {
                        shell.pane = pane
                        await h.frames(24)
                    }
                }
            }
            await measureScroll("songs-scroll", .library, minHeight: 3000)
            if wanted("songs-hover"), let scroll = h.pageScrollView() {
                h.scrollToTop(scroll)
                await h.frames(30)
                await h.measure("songs-hover") {
                    let rect = scroll.convert(scroll.bounds, to: nil)
                    for i in 0..<180 {
                        h.move(to: NSPoint(x: rect.minX + 400, y: rect.maxY - 80 - CGFloat(i) * 3))
                        await h.frame()
                    }
                }
            }
            await measureScroll("albums-scroll", .albums, minHeight: 3000)
            if wanted("album-open") {
                shell.select(.albums)
                await h.frames(60)
                await h.measure("album-open") {
                    for album in albums {
                        shell.open(.album(id: album.id, title: album.title))
                        await h.frames(40)
                        shell.path = []
                        await h.frames(20)
                    }
                }
            }
            if wanted("sidebar-switch") {
                let cycle: [Destination] = [.home, .library, .albums, .artists, .playlists, .favorites]
                await h.measure("sidebar-switch") {
                    for i in 0..<18 {
                        shell.select(cycle[i % cycle.count])
                        await h.frames(10)
                    }
                }
            }
            if wanted("search-typing") {
                shell.select(.library)
                await h.frames(60)
                await h.measure("search-typing") {
                    var typed = ""
                    for character in "amber violet" {
                        typed.append(character)
                        shell.query = typed
                        await h.frames(6)
                    }
                    await h.frames(60)
                }
                shell.query = ""
                await h.frames(30)
            }
            let resizes: [(String, Destination)] = [("resize", .library), ("home-resize", .home), ("albums-resize", .albums)]
            for (scene, target) in resizes where wanted(scene) {
                shell.select(target)
                await h.frames(90)
                await h.measure(scene) {
                    for i in 0..<120 {
                        let width = 1280 - 380 * sin(Double(i) / 119 * .pi)
                        window.setFrame(NSRect(x: 0, y: 0, width: width, height: 800), display: false)
                        await h.frame()
                    }
                }
            }
            if wanted("home-scroll") || wanted("playing-songs") || wanted("playing-albums") || wanted("nowplaying-lyrics") || wanted("playing-scroll") {
                if !daemon.playing {
                    daemon.play(Kopuz_V1_QueueContext.with { $0.filter = .init() }, at: 0)
                    await h.wait(upTo: 300) { daemon.playing && daemon.track != nil }
                    await h.frames(60)
                }
                // Home only fills past one screen once something has played.
                await measureScroll("home-scroll", .home, minHeight: 0)
                if wanted("playing-songs") {
                    shell.select(.library)
                    await h.frames(120)
                    await h.measure("playing-songs") { await h.frames(180) }
                }
                if wanted("playing-scroll") {
                    await measureScroll("playing-scroll", .albums, minHeight: 3000)
                }
                if wanted("playing-albums") {
                    shell.select(.albums)
                    await h.frames(120)
                    await h.measure("playing-albums") { await h.frames(180) }
                }
                if wanted("nowplaying-lyrics") {
                    shell.nowPlayingSide = .lyrics
                    await h.measure("nowplaying-lyrics") {
                        shell.fullPlayer = true
                        await h.frames(240)
                        shell.fullPlayer = false
                        await h.frames(60)
                    }
                }
                if daemon.playing { daemon.toggle() }
                await h.frames(30)
            }
        }
        h.finish()
        NSApp.terminate(nil)
    }

    private static func capture(_ window: NSWindow, to path: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
        process.arguments = ["-x", "-o", "-l", String(window.windowNumber), path]
        try? process.run()
        process.waitUntilExit()
    }
}
#endif
