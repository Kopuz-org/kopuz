#if KOPUZ_PERF
import AppKit
import KopuzProto
import ScreenCaptureKit
import SwiftUI

@MainActor @Observable
final class PerfReflow {
    static let shared = PerfReflow()
    /// Taken off the page's width, so a reflow happens with no pane moving.
    var narrow: CGFloat = 0
}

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

        if only?.contains("input") == true {
            await InputChecks.run(h)
            h.finish()
            NSApp.terminate(nil)
            return
        }

        if only?.contains("reflow") == true {
            await measureReflow(h, rounds: rounds)
            h.finish()
            NSApp.terminate(nil)
            return
        }

        if only?.contains("split") == true {
            await measureSplit(h, album: albums.first, rounds: rounds, speed: speed)
            h.finish()
            NSApp.terminate(nil)
            return
        }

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

    /// One width change of the page and nothing else: no pane moves, the page loses or gets
    /// back 220 pt at its trailing edge in one update.
    private static func measureReflow(_ h: PerfHarness, rounds: Int) async {
        let shell = Shell.shared
        let screens = ProcessInfo.processInfo.environment["KOPUZ_PERF_SCREENS"]?.split(separator: ",").map(String.init) ?? ["home", "songs"]
        shell.inspector = ProcessInfo.processInfo.environment["KOPUZ_PERF_INSPECTOR"] != "0"
        for screen in screens {
            switch screen {
            case "home": shell.select(.home)
            case "albums": shell.select(.albums)
            default: shell.select(.library)
            }
            await h.frames(120)
            for _ in 0..<rounds {
                for (name, narrow) in [("narrow", CGFloat(220)), ("widen", 0)] {
                    await h.measure("\(screen)-reflow-\(name)") {
                        PerfReflow.shared.narrow = narrow
                        await h.frames(16)
                    }
                    await h.frames(20)
                }
            }
        }
    }

    /// Capture the system split animation itself. Changing the window frame exercises a
    /// different AppKit layout path. Keep opening and closing separate for the hitch trace.
    private static func measureSplit(_ h: PerfHarness, album: Album?, rounds: Int, speed: CGFloat) async {
        let shell = Shell.shared
        shell.inspector = true
        await h.frames(60)
        func sidebar(in view: NSView) -> NSSplitViewController? {
            if let split = view as? NSSplitView, let controller = split.delegate as? NSSplitViewController,
               controller.splitViewItems.first?.behavior == .sidebar { return controller }
            for child in view.subviews {
                if let result = sidebar(in: child) { return result }
            }
            return nil
        }
        let shots = ProcessInfo.processInfo.environment["KOPUZ_PERF_SHOTS"]
        func item(_ behavior: NSSplitViewItem.Behavior, in view: NSView) -> NSSplitViewItem? {
            if let split = view as? NSSplitView, let controller = split.delegate as? NSSplitViewController,
               let found = controller.splitViewItems.first(where: { $0.behavior == behavior }) { return found }
            for child in view.subviews {
                if let result = item(behavior, in: child) { return result }
            }
            return nil
        }
        func scroll(_ name: String, _ view: NSScrollView?) async {
            guard let view else { return }
            h.scrollToTop(view)
            await h.frames(10)
            await h.measure(name + "-scroll") { await h.advanceDocument(view, speed: speed, limit: 150) }
            h.scrollToTop(view)
            await h.frames(18)
        }
        let screens = ProcessInfo.processInfo.environment["KOPUZ_PERF_SCREENS"]?.split(separator: ",").map(String.init)
            ?? ["home", "songs", "albums", "album", "search"]
        for screen in screens {
            if screen == "album", album == nil { continue }
            await h.measure(screen + "-open") {
                switch screen {
                case "home": shell.select(.home)
                case "songs": shell.select(.library)
                case "albums": shell.select(.albums)
                case "album":
                    if let album { shell.open(.album(id: album.id, title: album.title)) }
                default: shell.query = "Track"
                }
                await h.frames(32)
            }
            await h.frames(36)
            if let shots { await requestCapture(h, to: "\(shots)/\(screen)-panes.png") }
            await scroll(screen, h.pageScrollView())
            guard let root = h.window.contentView, let controller = sidebar(in: root) else {
                NSLog("perf: missing split controller on %@", screen)
                continue
            }
            let sequence = ProcessInfo.processInfo.environment["KOPUZ_PERF_SEQUENCE"]
            for _ in 0..<rounds {
                for side in ["sidebar", "inspector"] {
                    for action in ["close", "open"] {
                        let name = "\(screen)-\(side)-\(action)"
                        let pane = item(side == "sidebar" ? .sidebar : .inspector, in: root)
                        if let sequence {
                            await stepThrough(h, name: name, to: sequence, side: side, controller: controller)
                            continue
                        }
                        if let burst = ProcessInfo.processInfo.environment["KOPUZ_PERF_BURST"] {
                            // Every committed frame the capture can reach, through the slide and the layout after it.
                            if side == "sidebar" { clickSidebarToggle(h.window, fallback: controller) } else { shell.inspector.toggle() }
                            for step in 0..<24 {
                                await captureOwnWindow(h.window, to: String(format: "%@/%@-%02d.jpg", burst, name, step))
                            }
                            await h.frames(30)
                            continue
                        }
                        var samples: [String] = []
                        await h.measure(name) {
                            if side == "sidebar" { clickSidebarToggle(h.window, fallback: controller) } else { shell.inspector.toggle() }
                            for _ in 0..<32 {
                                await h.frame()
                                samples.append(paneSample(pane, in: h.window) + "/" + pageEdge(in: root))
                            }
                        }
                        // One sample per recorded frame: the pane's visible edge in window points, its
                        // opacity, whether the split item is collapsed, whether a slide is attached and
                        // where the page's scroll view shows on screen.
                        NSLog("PHASE %@ %@", name, samples.joined(separator: " "))
                        await h.frames(9)
                        if let shots, action == "close" {
                            await h.frames(30)
                            await requestCapture(h, to: "\(shots)/\(screen)-\(side)-closed.png")
                        }
                    }
                }
            }
        }

        // Now Playing hides both panes through the split's bindings. Closing it has to bring
        // back the panes and the pane selection that were there before.
        if let root = h.window.contentView, let controller = sidebar(in: root) {
            for sidebarOpen in [true, false] {
                if controller.splitViewItems.first?.isCollapsed == sidebarOpen {
                    controller.toggleSidebar(nil)
                    await h.frames(40)
                }
                shell.inspector = true
                shell.pane = .lyrics
                await h.frames(20)
                shell.fullPlayer = true
                await h.frames(60)
                shell.fullPlayer = false
                await h.frames(60)
                let inspector = item(.inspector, in: root)
                let restored = controller.splitViewItems.first?.isCollapsed == !sidebarOpen
                    && shell.inspector && inspector?.isCollapsed == false && shell.pane == .lyrics
                NSLog("SPLIT nowplaying-restore sidebar %d restored %d (sidebar collapsed %d, inspector %d, collapsed %d, pane %@)", sidebarOpen ? 1 : 0, restored ? 1 : 0,
                      controller.splitViewItems.first?.isCollapsed == true ? 1 : 0, shell.inspector ? 1 : 0, inspector?.isCollapsed == true ? 1 : 0, String(describing: shell.pane))
                precondition(restored)
            }
        }

        // Settings is a separate window without the library split view.
        let settings = NSWindow(contentViewController: NSHostingController(rootView: SettingsView()))
        settings.setFrame(NSRect(x: 260, y: 100, width: 820, height: 660), display: false)
        await h.measure("settings-open") {
            settings.orderFront(nil)
            await h.frames(32)
        }
        await h.frames(45)
        func form(in view: NSView) -> NSScrollView? {
            if let scroll = view as? NSScrollView,
               (scroll.documentView?.frame.height ?? 0) > scroll.contentView.bounds.height + 5 { return scroll }
            for child in view.subviews {
                if let result = form(in: child) { return result }
            }
            return nil
        }
        if let root = settings.contentView { await scroll("settings", form(in: root)) }
        await h.measure("settings-appearance") {
            UserDefaults.standard.set("appearance", forKey: "settings.tab")
            await h.frames(32)
        }
        settings.orderOut(nil)
    }

    /// Clicks SwiftUI's sidebar button in the toolbar, the path a person takes. Events go to this
    /// app's window only.
    private static func clickSidebarToggle(_ window: NSWindow, fallback: NSSplitViewController) {
        guard let view = window.toolbar?.items.first(where: { $0.itemIdentifier.rawValue.hasSuffix("toggleSidebar") })?.view else {
            fallback.toggleSidebar(nil)
            return
        }
        let rect = view.convert(view.bounds, to: nil)
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            guard let event = NSEvent.mouseEvent(with: type, location: NSPoint(x: rect.midX, y: rect.midY), modifierFlags: [],
                                                 timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                                 context: nil, eventNumber: 0, clickCount: 1, pressure: type == .leftMouseDown ? 1 : 0)
            else { continue }
            NSApp.sendEvent(event)
        }
    }

    /// The page's widest scroll view, in window points as drawn: its frame plus the column's slide.
    private static func pageEdge(in root: NSView) -> String {
        func sidebarItem(_ view: NSView) -> NSSplitViewItem? {
            if let split = view as? NSSplitView, let found = (split.delegate as? NSSplitViewController)?.splitViewItems.first(where: { $0.behavior == .sidebar }) {
                return found
            }
            return view.subviews.lazy.compactMap(sidebarItem).first
        }
        guard let sidebar = sidebarItem(root),
              let split = (sidebar.viewController.parent as? NSSplitViewController)?.splitView,
              let column = split.arrangedSubviews.first(where: { !sidebar.viewController.view.isDescendant(of: $0) }) else { return "-1" }
        func all(_ view: NSView) -> [NSScrollView] { ((view as? NSScrollView).map { [$0] } ?? []) + view.subviews.flatMap(all) }
        guard let page = all(column).filter({ !($0.documentView is NSOutlineView) && !$0.isHidden })
            .max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else { return "-1" }
        let layer = column.layer.map { $0.animation(forKey: "paneMotion") != nil ? $0.presentation() ?? $0 : $0 }
        return String(format: "%.0f", page.convert(page.bounds, to: nil).minX + (layer?.affineTransform().tx ?? 0))
    }

    private static func paneSample(_ item: NSSplitViewItem?, in window: NSWindow) -> String {
        guard let item, let split = item.viewController.parent.flatMap({ ($0 as? NSSplitViewController)?.splitView }),
              let pane = split.arrangedSubviews.first(where: { item.viewController.view.isDescendant(of: $0) }) else { return "-" }
        let frame = pane.convert(pane.bounds, to: nil)
        // A presentation layer shows the last commit, so a placement made earlier in this turn
        // reads from the model until an animation covers it.
        let sliding = pane.layer?.animation(forKey: "paneMotion") != nil
        let layer = sliding ? pane.layer?.presentation() ?? pane.layer : pane.layer
        let shift = layer?.affineTransform().tx ?? 0
        let edge = item.behavior == .sidebar ? frame.maxX + shift : frame.minX + shift
        let shown = !pane.isHidden && pane.frame.width > 0
        return String(format: "%.0f/%.2f/%d/%d", shown ? edge : item.behavior == .sidebar ? 0 : window.frame.width,
                      layer?.opacity ?? 1, item.isCollapsed ? 1 : 0, sliding ? 1 : 0)
    }

    /// Captures one toggle at fixed points of its motion: the window's layer clock is paused and
    /// stepped, so each image shows a known time whatever the capture costs.
    private static func stepThrough(_ h: PerfHarness, name: String, to folder: String, side: String, controller: NSSplitViewController) async {
        guard let root = h.window.contentView?.superview?.layer else { return }
        await captureOwnWindow(h.window, to: "\(folder)/\(name)-a-rest.jpg")
        if side == "sidebar" { clickSidebarToggle(h.window, fallback: controller) } else { Shell.shared.inspector.toggle() }
        func sliding(_ layer: CALayer) -> Bool {
            layer.animation(forKey: "paneMotion") != nil || (layer.sublayers ?? []).contains(where: sliding)
        }
        await h.wait(upTo: 60) { sliding(root) }
        let start = root.convertTime(CACurrentMediaTime(), from: nil)
        root.speed = 0
        root.timeOffset = start
        for step in 0...6 {
            root.timeOffset = start + Double(step) * 0.035
            CATransaction.flush()
            await h.frames(2)
            await captureOwnWindow(h.window, to: "\(folder)/\(name)-b-\(step * 35)ms.jpg")
        }
        let paused = root.timeOffset
        root.speed = 1
        root.timeOffset = 0
        root.beginTime = 0
        root.beginTime = root.convertTime(CACurrentMediaTime(), from: nil) - paused
        await h.frames(40)
        await captureOwnWindow(h.window, to: "\(folder)/\(name)-c-settled.jpg")
    }

    /// The app may capture its own windows without a screen recording grant.
    static func captureOwnWindow(_ window: NSWindow, to path: String) async {
        do {
            let content = try await SCShareableContent.currentProcess
            guard let own = content.windows.first(where: { $0.windowID == window.windowNumber }) else { return }
            let config = SCStreamConfiguration()
            config.width = Int(own.frame.width * 2)
            config.height = Int(own.frame.height * 2)
            config.ignoreShadowsSingleWindow = true
            let image = try await SCScreenshotManager.captureImage(contentFilter: SCContentFilter(desktopIndependentWindow: own), configuration: config)
            try NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: 0.8])?
                .write(to: URL(fileURLWithPath: path))
        } catch {
            NSLog("perf: capture failed %@", String(describing: error))
        }
    }

    /// A private bundle has no screen recording grant, so a watcher outside the app takes the
    /// capture: it reads the window number and path from `capture.request` and writes the file.
    private static func requestCapture(_ h: PerfHarness, to path: String) async {
        let request = URL(fileURLWithPath: path).deletingLastPathComponent().appending(path: "capture.request")
        try? "\(h.window.windowNumber) \(path)".write(to: request, atomically: true, encoding: .utf8)
        await h.wait(upTo: 300) { FileManager.default.fileExists(atPath: path) && !FileManager.default.fileExists(atPath: request.path) }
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
