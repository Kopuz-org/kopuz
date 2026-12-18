import AppKit
import KopuzProto
import SwiftUI
import Testing
@testable import Kopuz

/// Pointer, key and drag input delivered to real views in an offscreen window, and the result read
/// back from what the window draws. The window server sends nothing to a window off every screen,
/// so the stage hands AppKit the events it would have sent. The stage stands in for the app's key
/// window and pointer, so the suite holds the shared shell and no view test runs beside it.
@MainActor
@Suite(.serialized, HoldsSharedShell())
struct InputTests {
    @Test func seekBarFloatsTheTimeUnderThePointer() async throws {
        let stage = Stage(Scrubber(duration: 200, position: 50, scrub: .constant(nil)).padding(.top, 40).padding(.horizontal, 20),
                          width: 440, height: 80)
        defer { stage.close() }
        await stage.settle()
        let above = CGRect(x: 0, y: 0, width: 440, height: 38)
        let still = stage.shot()
        stage.hover(CGPoint(x: 20 + 400 * 0.3, y: 50))
        await stage.settle(200)
        let hovered = stage.shot()
        stage.save(hovered, "player14-hover")
        // The label sits over the pointer: most of its ink lands within a capsule's width of it.
        let near = CGRect(x: 20 + 400 * 0.3 - 30, y: 0, width: 60, height: 38)
        #expect(hovered.changed(from: still, in: near) > 40)
        #expect(hovered.changed(from: still, in: above) - hovered.changed(from: still, in: near) < 10)
        stage.hover(CGPoint(x: 20 + 400 * 0.3, y: 50), exit: true)
        await stage.settle(200)
        #expect(stage.shot().changed(from: still, in: above) == 0)
    }

    @Test func aLongTitleScrollsUnderThePointer() async throws {
        let title = "Track 010 (Live at the Harbour Hall, Extended Night Version)"
        let stage = Stage(MovingTitle(title: title).font(.system(size: 13, weight: .semibold)).frame(width: 140, alignment: .leading),
                          width: 160, height: 30)
        defer { stage.close() }
        await stage.settle()
        let still = stage.shot()
        stage.hover(CGPoint(x: 80, y: 15))
        await stage.settle(400)
        let start = stage.shot()
        await stage.settle(1500)
        let moved = stage.shot()
        stage.save(moved, "player36-moved")
        #expect(moved.changed(from: start, in: stage.bounds) > 30)
        stage.hover(CGPoint(x: 80, y: 15), exit: true)
        await stage.settle(200)
        #expect(stage.shot().changed(from: still, in: stage.bounds) == 0)
    }

    @Test func artistCardsTakeTheAccentUnderThePointer() async throws {
        let artist = HomePage.Feed.Rank(id: "artist-1", name: "Winter Road", plays: 12)
        let stage = Stage(RankedArtist(rank: 1, artist: artist).padding(10), width: 320, height: 70)
        defer { stage.close() }
        await stage.settle()
        let name = CGRect(x: 80, y: 10, width: 200, height: 26)
        let plain = stage.shot().count(in: name, where: Shot.accent)
        stage.hover(CGPoint(x: 150, y: 35))
        await stage.settle(300)
        let lit = stage.shot()
        stage.save(lit, "home29-hover")
        #expect(plain == 0)
        #expect(lit.count(in: name, where: Shot.accent) > 20)
    }

    @Test func theHeroGripDragsItsHeight() async throws {
        let holder = HeroLayout()
        let stage = Stage(HeroStage(holder: holder), width: 640, height: 560)
        defer { stage.close() }
        await stage.settle()
        #expect(holder.layout.height == 300)
        let grip = CGPoint(x: 320, y: 300 - 11)
        await stage.drag(from: grip, to: CGPoint(x: 320, y: grip.y + 120))
        await stage.settle(200)
        stage.save(stage.shot(), "dnd10-taller")
        #expect(holder.layout.height == 420)
        await stage.drag(from: CGPoint(x: 320, y: 420 - 11), to: CGPoint(x: 320, y: 10))
        await stage.settle(200)
        #expect(holder.layout.height == 220)
    }

    @Test func playlistRowsDragToReorderWithAnInsertionLine() async throws {
        let tracks = (0..<3).map { index in Track.with { $0.key = "song-\(index)"; $0.title = "Song \(index)" } }
        let stage = Stage(VStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                TrackRow(track: track, index: index, inPlayingList: false, position: index, playlistID: "list-1",
                         move: { _, _ in }, play: {})
                    .frame(height: 48)
            }
        }, width: 600, height: 144)
        defer { stage.close() }
        await stage.settle()
        let board = try await stage.dragSource(from: CGPoint(x: 200, y: 24))
        let payload = try #require(board.payloads.first)
        #expect(payload.keys == ["song-0"] && payload.playlistID == "list-1" && payload.row == 0)
        let chip = NSHostingView(rootView: TrackRow.chip("Song 0", count: 1)).fittingSize
        let dragged = try #require(board.images.first)
        #expect(abs(dragged.width - chip.width) < 2 && abs(dragged.height - chip.height) < 2)

        // The half of the row under the pointer decides the slot, and the line marks it.
        let still = stage.shot()
        for (y, line) in [(48 + 12, 47), (48 + 36, 93)] {
            let point = CGPoint(x: 200, y: CGFloat(y))
            let drop = try stage.dropTarget(at: point)
            let info = FakeDrag(board.pasteboard, at: stage.location(point), in: stage.window)
            _ = drop.draggingEntered(info)
            _ = drop.draggingUpdated(info)
            await stage.settle(150)
            let lined = stage.shot()
            stage.save(lined, "dnd06-line-\(line)")
            let band = CGRect(x: 0, y: CGFloat(line), width: 600, height: 4)
            #expect(lined.count(in: band, where: Shot.accent) > 200)
            #expect(still.count(in: band, where: Shot.accent) == 0)
            drop.draggingExited(info)
            await stage.settle(100)
        }
        #expect(PlaylistDrop.move(from: 0, insertion: 2)! == (0, 1))
        #expect(PlaylistDrop.move(from: 2, insertion: 1)! == (2, 1))
        #expect(PlaylistDrop.move(from: 0, insertion: 0) == nil)
        #expect(PlaylistDrop.move(from: 1, insertion: 2) == nil)
    }

    @Test func aSelectionDragsAsOneChipCountingTheRest() {
        let tracks = (0..<3).map { index in Track.with { $0.key = "song-\(index)"; $0.title = "Song \(index)" } }
        var selection = RowSelection()
        selection.selectAll(3)
        let picking = TrackPicking(selection: selection, selected: tracks, click: { _ in }, selectAll: {}, clear: {})
        let picked = TrackRow(track: tracks[1], index: 1, picking: picking, position: 1, play: {})
        #expect(picked.drag.keys == ["song-0", "song-1", "song-2"])
        let unpicked = TrackRow(track: tracks[1], index: 1, position: 1, play: {})
        #expect(unpicked.drag.keys == ["song-1"])
        let one = NSHostingView(rootView: TrackRow.chip("Song 1", count: 1)).fittingSize
        let three = NSHostingView(rootView: TrackRow.chip("Song 1", count: 3)).fittingSize
        #expect(three.height == one.height && three.width - one.width > 12)
    }

    @Test func libraryLeadCellPlaysAndOffersTheRowMenuUnderThePointer() async throws {
        let song = LibrarySong(id: 4, track: .with { $0.key = "song-4"; $0.title = "Harbour Lights" })
        func stage(current: Bool) -> Stage {
            Stage(SongTitle(song: song, covers: false, narrow: false, current: current, starting: false,
                            play: {}) { Button("Info") {} }.padding(.horizontal, 8),
                  width: 360, height: 30)
        }
        let row = stage(current: false)
        defer { row.close() }
        await row.settle()
        let lead = CGRect(x: 8, y: 0, width: 24, height: 30)
        let trailing = CGRect(x: 300, y: 0, width: 60, height: 30)
        let still = row.shot()
        row.hover(CGPoint(x: 20, y: 15))
        await row.settle(250)
        let hovered = row.shot()
        row.save(hovered, "lib36-hover")
        #expect(hovered.changed(from: still, in: lead) > 20)
        #expect(hovered.changed(from: still, in: trailing) > 20)

        let playing = stage(current: true)
        defer { playing.close() }
        await playing.settle()
        let lit = playing.shot()
        playing.save(lit, "lib37-current")
        #expect(lit.changed(from: still, in: lead) > 20)
        #expect(lit.count(in: CGRect(x: 40, y: 0, width: 140, height: 30), where: Shot.accent) > 30)
    }

    @Test func theUploadZoneTakesAudioFilesAndLightsWhileHovered() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "kopuz-drop-\(UUID().uuidString.prefix(8))")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let song = folder.appending(path: "harbour.mp3"), notes = folder.appending(path: "notes.txt")
        try Data(repeating: 0, count: 2048).write(to: song)
        try Data("liner notes".utf8).write(to: notes)
        let source = Source.with { $0.id = "server-1"; $0.name = "Server" }
        let stage = Stage(MusicUploadSheet(source: source), width: 520, height: 420)
        defer { stage.close() }
        await stage.settle(500)
        let zone = CGPoint(x: 140, y: 85)
        let board = NSPasteboard(name: .init("kopuz-drop-\(UUID())"))
        board.clearContents()
        board.writeObjects([song as NSURL, notes as NSURL])
        let still = stage.shot()
        let drop = try stage.dropTarget(at: zone)
        let refused = NSPasteboard(name: .init("kopuz-drop-\(UUID())"))
        refused.clearContents()
        refused.writeObjects([notes as NSURL])
        let other = FakeDrag(refused, at: stage.location(zone), in: stage.window)
        _ = drop.draggingEntered(other)
        _ = drop.prepareForDragOperation(other) && drop.performDragOperation(other)
        drop.concludeDragOperation(other)
        await stage.settle(200)
        let skipped = stage.shot()
        stage.save(skipped, "dnd11-skipped")
        let red: (NSColor) -> Bool = { $0.alphaComponent > 0.5 && $0.saturationComponent > 0.5 && ($0.hueComponent < 0.04 || $0.hueComponent > 0.96) }
        #expect(skipped.count(in: stage.bounds, where: red) > still.count(in: stage.bounds, where: red) + 30)
        let info = FakeDrag(board, at: stage.location(zone), in: stage.window)
        _ = drop.draggingEntered(info)
        _ = drop.draggingUpdated(info)
        await stage.settle(150)
        let lit = stage.shot()
        stage.save(lit, "dnd11-hover")
        let band = CGRect(x: 0, y: 40, width: 520, height: 70)
        #expect(lit.count(in: band, where: Shot.accent) > still.count(in: band, where: Shot.accent) + 100)
        #expect(drop.prepareForDragOperation(info) && drop.performDragOperation(info))
        drop.concludeDragOperation(info)
        await stage.settle(300)
        let listed = stage.shot()
        stage.save(listed, "dnd11-dropped")
        #expect(listed.changed(from: still, in: CGRect(x: 0, y: 110, width: 520, height: 190)) > 400)
    }

    @Test func lyricsAreSungInTheCoverAccentHeldLegible() async throws {
        let navy = Color(red: 0.05, green: 0.1, blue: 0.45)
        let dark = try #require(ThemeColors.artworkAccent([navy], scheme: .dark))
        let light = try #require(ThemeColors.artworkAccent([Color(red: 1, green: 0.95, blue: 0.2)], scheme: .light))
        #expect(ThemeColors.luminance(dark) >= 0.419)
        #expect(ThemeColors.luminance(light) <= 0.131)
        #expect(ThemeColors.contrast(dark, on: .black) >= 4.5)
        #expect(ThemeColors.contrast(light, on: .white) >= 4.5)

        let line = Kopuz_V1_LyricLine.with {
            $0.text = "Harbour lights"
            $0.startMs = 0
            $0.endMs = 1000
            $0.chunks = [.with { $0.text = "Harbour "; $0.startMs = 0 }, .with { $0.text = "lights"; $0.startMs = 500 }]
        }
        let red = Color(red: 0.9, green: 0.1, blue: 0.1)
        func sung(current: Bool) -> LyricLineView {
            LyricLineView(line: line, large: false, scale: 1, words: true, accent: red,
                          style: .init(current: current, browsing: false, opacity: 1, blur: 0), delay: -10, seek: {})
        }
        let stage = Stage(VStack { sung(current: true); sung(current: false) }.padding(20), width: 400, height: 140)
        defer { stage.close() }
        await stage.settle()
        let shot = stage.shot()
        stage.save(shot, "np32-sung")
        let reddish: (NSColor) -> Bool = { $0.alphaComponent > 0.5 && $0.saturationComponent > 0.5 && ($0.hueComponent < 0.05 || $0.hueComponent > 0.95) }
        #expect(shot.count(in: CGRect(x: 0, y: 0, width: 400, height: 70), where: reddish) > 50)
        #expect(shot.count(in: CGRect(x: 0, y: 70, width: 400, height: 70), where: reddish) == 0)
    }

    @Test func nowPlayingCrossfadesTheSongOnATrackChange() async throws {
        func frames(reduceMotion: Bool) async -> Int {
            let song = SongSwap()
            let stage = Stage(SwapStage(song: song, reduceMotion: reduceMotion), width: 600, height: 720)
            defer { stage.close() }
            await stage.settle()
            let before = stage.shot()
            song.track = .with { $0.key = "song-2"; $0.title = "Breakwater At Night"; $0.artist = "Alba Rivers" }
            var shots: [Shot] = []
            for _ in 0..<20 {
                await stage.settle(25)
                shots.append(stage.shot())
            }
            await stage.settle(400)
            let after = stage.shot()
            let text = CGRect(x: 0, y: 360, width: 600, height: 220)
            let total = after.changed(from: before, in: text)
            if let blend = shots.first(where: { $0.changed(from: before, in: text) > total / 5 && $0.changed(from: after, in: text) > total / 5 }) {
                stage.save(blend, "np46-blend")
            }
            // A blend differs from both ends by a real share of what changed.
            return shots.filter {
                $0.changed(from: before, in: text) > total / 5 && $0.changed(from: after, in: text) > total / 5
            }.count
        }
        // Taking a shot is slower than a frame, so the quarter-second fade is caught once or twice,
        // and not at all when another suite holds the main thread through it.
        var caught = 0
        for _ in 0..<3 where caught == 0 { caught = await frames(reduceMotion: false) }
        #expect(caught >= 1)
        #expect(await frames(reduceMotion: true) == 0)
    }

    @Test(.enabled("needs a second screen") { await MainActor.run { NSScreen.screens.count >= 2 } })
    func theOtherDisplayRequestsFullScreenOnTheSecondScreen() async throws {
        let frame = try #require(PlayerWindow.otherDisplayFrame)
        let window = FullScreenLog(contentRect: NSRect(x: -4000, y: -4000, width: 300, height: 200),
                                   styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.collectionBehavior.insert(.fullScreenPrimary)
        defer {
            window.orderOut(nil)
            PlayerWindow.presentation = nil
        }
        window.orderFrontRegardless()
        window.contentView = NSHostingView(rootView: Color.black.background(OtherDisplay()))
        for _ in 0..<20 where window.requests == 0 { try await Task.sleep(for: .milliseconds(50)) }
        #expect(PlayerWindow.presentation === window)
        #expect(window.frame == frame)
        #expect(window.requests == 1)
        #expect(NSScreen.screens.contains { $0.visibleFrame == frame })
    }
}

// MARK: Stage

final class KeyWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    override var canBecomeKey: Bool { true }
}

final class FirstMouseHost: NSHostingView<AnyView> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

final class FullScreenLog: NSWindow {
    var requests = 0
    override func toggleFullScreen(_ sender: Any?) { requests += 1 }
}

@MainActor
final class Stage {
    let window: KeyWindow
    let host: FirstMouseHost
    var bounds: CGRect { host.bounds }

    init<Root: View>(_ root: Root, width: CGFloat, height: CGFloat) {
        _ = NSApplication.shared
        Pointer.install()
        // A test that failed mid-drag never reached close().
        (Pointer.location, Pointer.pressed) = (nil, false)
        host = FirstMouseHost(rootView: AnyView(root.frame(width: width, height: height, alignment: .topLeading)))
        window = KeyWindow(contentRect: NSRect(x: -4000, y: -4000, width: width, height: height),
                           styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.orderFrontRegardless()
        Pointer.window = window
    }

    func close() {
        window.orderOut(nil)
        Pointer.window = nil
        Pointer.location = nil
        Pointer.pressed = false
    }

    func settle(_ milliseconds: Int = 300) async {
        try? await Task.sleep(for: .milliseconds(milliseconds))
        host.layoutSubtreeIfNeeded()
    }

    /// Window coordinates for a point in the view's own top-left space.
    func location(_ point: CGPoint) -> NSPoint { host.convert(point, to: nil) }

    func mouse(_ type: NSEvent.EventType, _ point: CGPoint, clicks: Int = 1) {
        Pointer.location = window.convertPoint(toScreen: location(point))
        if type == .leftMouseDown { Pointer.pressed = true }
        if type == .leftMouseUp { Pointer.pressed = false }
        guard let event = NSEvent.mouseEvent(with: type, location: location(point), modifierFlags: [],
                                             timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                             context: nil, eventNumber: 0, clickCount: clicks,
                                             pressure: [.leftMouseUp, .mouseMoved].contains(type) ? 0 : 1) else { return }
        NSApp.sendEvent(event)
    }

    func click(_ point: CGPoint) {
        mouse(.leftMouseDown, point)
        mouse(.leftMouseUp, point)
    }

    func drag(from: CGPoint, to: CGPoint, steps: Int = 12) async {
        mouse(.leftMouseDown, from)
        await settle(20)
        for step in 1...steps {
            let t = CGFloat(step) / CGFloat(steps)
            mouse(.leftMouseDragged, CGPoint(x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t), clicks: 0)
            await settle(16)
        }
        mouse(.leftMouseUp, to)
    }

    /// The window server tells the owners of the tracking areas under the pointer; this does it instead.
    func hover(_ point: CGPoint, exit: Bool = false) {
        let at = location(point)
        Pointer.location = exit ? nil : window.convertPoint(toScreen: at)
        var areas: [NSTrackingArea] = []
        func collect(_ view: NSView) {
            let local = view.convert(at, from: nil)
            for area in view.trackingAreas {
                let rect = area.options.contains(.inVisibleRect) ? view.visibleRect : area.rect
                if rect.contains(local) { areas.append(area) }
            }
            view.subviews.forEach(collect)
        }
        collect(host)
        let time = ProcessInfo.processInfo.systemUptime
        for area in areas {
            guard let owner = area.owner as? NSResponder else { continue }
            if area.options.contains(.mouseEnteredAndExited),
               let event = NSEvent.enterExitEvent(with: exit ? .mouseExited : .mouseEntered, location: at, modifierFlags: [],
                                                  timestamp: time, windowNumber: window.windowNumber, context: nil, eventNumber: 0,
                                                  trackingNumber: unsafeBitCast(area, to: Int.self), userData: nil) {
                if exit { owner.mouseExited(with: event) } else { owner.mouseEntered(with: event) }
            }
            if !exit, area.options.contains(.mouseMoved),
               let event = NSEvent.mouseEvent(with: .mouseMoved, location: at, modifierFlags: [], timestamp: time,
                                              windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 0, pressure: 0) {
                owner.mouseMoved(with: event)
            }
        }
    }

    enum Arrow { case left, right }


    private func key(_ code: UInt16, _ characters: String, flags: NSEvent.ModifierFlags) {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            guard let event = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: flags,
                                               timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                               context: nil, characters: characters, charactersIgnoringModifiers: characters,
                                               isARepeat: false, keyCode: code) else { continue }
            NSApp.sendEvent(event)
        }
    }

    func arrow(_ arrow: Arrow) {
        let (code, scalar): (UInt16, Int) = arrow == .left ? (123, NSLeftArrowFunctionKey) : (124, NSRightArrowFunctionKey)
        key(code, String(Character(UnicodeScalar(scalar)!)), flags: [.numericPad, .function])
    }

    /// Presses and moves far enough to start a drag, then reads what the source put on the drag
    /// pasteboard and the image each dragged item carries. The window server never finishes a
    /// drag in a window off every screen and AppKit starts no second one, so once per process.
    func dragSource(from point: CGPoint) async throws -> DragBoard {
        let pasteboard = NSPasteboard(name: .drag)
        let before = pasteboard.changeCount
        DragCapture.items = []
        DragCapture.swap()
        defer { DragCapture.swap() }
        mouse(.leftMouseDown, point)
        for step in 1...8 {
            mouse(.leftMouseDragged, CGPoint(x: point.x + CGFloat(step * 5), y: point.y + CGFloat(step * 3)), clicks: 0)
            await settle(20)
        }
        await settle(200)
        mouse(.leftMouseUp, CGPoint(x: point.x + 40, y: point.y + 24))
        try #require(pasteboard.changeCount != before, "no drag started from \(point), sessions \(DragCapture.items.count)")
        return DragBoard(pasteboard: pasteboard, items: DragCapture.items)
    }

    /// The view SwiftUI registered for drops under a point.
    func dropTarget(at point: CGPoint) throws -> NSView {
        let at = location(point)
        func find(_ view: NSView) -> NSView? {
            for child in view.subviews.reversed() {
                if let found = find(child) { return found }
            }
            let local = view.convert(at, from: nil)
            return !view.registeredDraggedTypes.isEmpty && view.bounds.contains(local) ? view : nil
        }
        return try #require(find(host))
    }

    func shot() -> Shot {
        let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
        host.cacheDisplay(in: host.bounds, to: rep)
        return Shot(rep: rep, scale: CGFloat(rep.pixelsWide) / host.bounds.width)
    }

    func save(_ shot: Shot, _ name: String) {
        guard let folder = ProcessInfo.processInfo.environment["KOPUZ_INPUT_SHOTS"] else { return }
        try? shot.rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: folder).appending(path: "\(name).png"))
    }
}

/// Where AppKit reports the pointer. SwiftUI checks hover against it when a click arrives, and the
/// real pointer is nowhere near an offscreen window.
struct HoldsSharedShell: SuiteTrait, TestScoping {
    func provideScope(for test: Test, testCase: Test.Case?, performing function: @Sendable () async throws -> Void) async throws {
        try await SharedShell.run {
            // The stage's pointer, key window and activity end with the suite that staged them.
            do {
                try await function()
            } catch {
                await Pointer.uninstall()
                throw error
            }
            await Pointer.uninstall()
        }
    }
}

@MainActor
enum Pointer {
    static var location: NSPoint?
    static var pressed = false
    static weak var window: NSWindow?
    private static var installed = false

    static func install() {
        guard !installed else { return }
        installed = true
        // Stays for the process: a drag a test started leaves its tracking loop pending on the
        // run loop, and restoring the loop would block the next test that spins it.
        DragCapture.emptyDragLoop()
        exchange()
    }

    static func uninstall() {
        guard installed else { return }
        installed = false
        exchange()
        (location, pressed, window) = (nil, false, nil)
    }

    /// Swaps AppKit's answers for the stage's, or back.
    private static func exchange() {
        let original = class_getClassMethod(NSEvent.self, #selector(getter: NSEvent.mouseLocation))!
        let stand = class_getClassMethod(NSEvent.self, #selector(getter: NSEvent.stageMouseLocation))!
        method_exchangeImplementations(original, stand)
        method_exchangeImplementations(class_getInstanceMethod(NSApplication.self, #selector(getter: NSApplication.keyWindow))!,
                                       class_getInstanceMethod(NSApplication.self, #selector(getter: NSApplication.stageKeyWindow))!)
        method_exchangeImplementations(class_getInstanceMethod(NSApplication.self, #selector(getter: NSApplication.isActive))!,
                                       class_getInstanceMethod(NSApplication.self, #selector(getter: NSApplication.stageActive))!)
        method_exchangeImplementations(class_getClassMethod(NSEvent.self, #selector(getter: NSEvent.pressedMouseButtons))!,
                                       class_getClassMethod(NSEvent.self, #selector(getter: NSEvent.stagePressedMouseButtons))!)
    }
}

extension NSApplication {
    @objc var stageActive: Bool { Pointer.window != nil || stageActive }
    @objc var stageKeyWindow: NSWindow? { Pointer.window ?? stageKeyWindow }
}

extension NSEvent {
    @objc class var stageMouseLocation: NSPoint {
        MainActor.assumeIsolated { Pointer.location } ?? stageMouseLocation
    }

    @objc class var stagePressedMouseButtons: Int {
        MainActor.assumeIsolated { Pointer.pressed } ? 1 : stagePressedMouseButtons
    }
}

struct Shot {
    let rep: NSBitmapImageRep
    let scale: CGFloat
    private let bytes: [UInt8]
    private let width: Int, height: Int

    init(rep: NSBitmapImageRep, scale: CGFloat) {
        self.rep = rep
        self.scale = scale
        let width = rep.pixelsWide, height = rep.pixelsHigh
        self.width = width
        self.height = height
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        if let image = rep.cgImage {
            bytes.withUnsafeMutableBytes { buffer in
                let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                                        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
                context?.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            }
        }
        self.bytes = bytes
    }

    static func accent(_ color: NSColor) -> Bool {
        guard let tint = NSColor.controlAccentColor.usingColorSpace(.sRGB) else { return false }
        return color.alphaComponent > 0.2 && color.saturationComponent > 0.25 && abs(color.hueComponent - tint.hueComponent) < 0.06
    }

    /// Counts the pixels in `rect` (points, top-left origin) that pass `test`, given each one's byte offset.
    private func tally(in rect: CGRect, _ test: (Int) -> Bool) -> Int {
        let x0 = max(0, Int(rect.minX * scale)), x1 = min(width, Int(rect.maxX * scale))
        let y0 = max(0, Int(rect.minY * scale)), y1 = min(height, Int(rect.maxY * scale))
        guard x0 < x1, y0 < y1 else { return 0 }
        var count = 0
        for y in y0..<y1 {
            var i = (y * width + x0) * 4
            for _ in x0..<x1 {
                if test(i) { count += 1 }
                i += 4
            }
        }
        return count
    }

    private func color(_ i: Int) -> NSColor {
        let a = CGFloat(bytes[i + 3]) / 255
        func channel(_ value: UInt8) -> CGFloat { a > 0 ? min(1, CGFloat(value) / 255 / a) : 0 }
        return NSColor(srgbRed: channel(bytes[i]), green: channel(bytes[i + 1]), blue: channel(bytes[i + 2]), alpha: a)
    }

    func count(in rect: CGRect, where match: (NSColor) -> Bool) -> Int {
        tally(in: rect) { match(color($0)) }
    }

    func changed(from other: Shot, in rect: CGRect) -> Int {
        bytes.withUnsafeBufferPointer { a in
            other.bytes.withUnsafeBufferPointer { b in
                tally(in: rect) { i in
                    abs(Int(a[i]) - Int(b[i])) + abs(Int(a[i + 1]) - Int(b[i + 1]))
                        + abs(Int(a[i + 2]) - Int(b[i + 2])) + abs(Int(a[i + 3]) - Int(b[i + 3])) > 30
                }
            }
        }
    }
}

struct DragBoard {
    let pasteboard: NSPasteboard
    let items: [NSDraggingItem]

    var images: [CGSize] {
        items.map { item in item.imageComponents?.reduce(CGRect.null) { $0.union($1.frame) }.size ?? item.draggingFrame.size }
    }

    var payloads: [SongDragPayload] {
        let type = NSPasteboard.PasteboardType("org.kopuz.songs")
        return (pasteboard.pasteboardItems ?? []).compactMap { item in
            item.data(forType: type).flatMap { try? JSONDecoder().decode(SongDragPayload.self, from: $0) }
        }
    }
}

/// Records the items of every drag session a view starts. SwiftUI starts its sessions below
/// `beginDraggingSession`, so this sits on the session's own initializer.
@MainActor
enum DragCapture {
    static var items: [NSDraggingItem] = []
    private static let selector = NSSelectorFromString("_initWithPasteboard:draggingItems:clippingRect:source:isTouch:")

    static func swap() {
        let original = class_getInstanceMethod(NSDraggingSession.self, selector)!
        let capture = class_getInstanceMethod(NSDraggingSession.self, #selector(NSDraggingSession.capture(pasteboard:items:clip:source:touch:)))!
        method_exchangeImplementations(original, capture)
    }

    /// AppKit runs a started session's mouse-tracking loop from a run loop observer, so it waits
    /// until something spins the main run loop (a `Process.waitUntilExit` in another test), then
    /// blocks there for a mouse-up the window server never sends.
    static func emptyDragLoop() {
        guard let manager = NSClassFromString("NSCoreDragManager"),
              let method = class_getInstanceMethod(manager, NSSelectorFromString("_tryCatchDragUntilMouseUp:modifiers:")) else { return }
        let ignore: @convention(block) (AnyObject) -> Void = { _ in }
        method_setImplementation(method, imp_implementationWithBlock(ignore))
    }
}

extension NSDraggingSession {
    @objc func capture(pasteboard: NSPasteboard, items: [NSDraggingItem], clip: CGRect, source: AnyObject, touch: Bool) -> AnyObject {
        nonisolated(unsafe) let started = items
        MainActor.assumeIsolated { DragCapture.items += started }
        return capture(pasteboard: pasteboard, items: items, clip: clip, source: source, touch: touch)
    }
}

/// A drag the window server would describe, for a drop delivered by hand.
@MainActor
final class FakeDrag: NSObject, @MainActor NSDraggingInfo {
    let draggingPasteboard: NSPasteboard
    var draggingLocation: NSPoint
    weak var draggingDestinationWindow: NSWindow?
    var draggingSource: Any?
    private var last: NSDragOperation = []

    init(_ pasteboard: NSPasteboard, at point: NSPoint, in window: NSWindow) {
        draggingPasteboard = pasteboard
        draggingLocation = point
        draggingDestinationWindow = window
    }

    var draggingSourceOperationMask: NSDragOperation { [.copy, .move, .generic] }
    var draggedImageLocation: NSPoint { draggingLocation }
    var draggedImage: NSImage? { nil }
    var draggingSequenceNumber: Int { 1 }
    func slideDraggedImage(to screenPoint: NSPoint) {}
    var draggingFormation: NSDraggingFormation = .default
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    func enumerateDraggingItems(options: NSDraggingItemEnumerationOptions = [], for view: NSView?, classes: [AnyClass],
                                searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:],
                                using block: (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {}
    var springLoadingHighlight: NSSpringLoadingHighlight { .none }
    func resetSpringLoading() {}
    // AppKit's own drag info answers these, and SwiftUI's drop view asks for them.
    @objc func _lastDragDestinationOperation() -> UInt { last.rawValue }
    @objc func _setLastDragDestinationOperation(_ operation: UInt) { last = NSDragOperation(rawValue: operation) }
}

// MARK: Fixtures

@MainActor @Observable
final class HeroLayout { var layout = HomeLayout(catalog: false) }

private struct HeroStage: View {
    @Bindable var holder: HeroLayout

    var body: some View {
        FeaturedAlbum(album: nil, editing: true, layout: $holder.layout)
    }
}

@MainActor @Observable
final class SongSwap {
    var track: Track? = .with { $0.key = "song-1"; $0.title = "Harbour Lights"; $0.artist = "Winter Road" }
}

private struct SwapStage: View {
    let song: SongSwap
    let reduceMotion: Bool

    var body: some View {
        PlayerColumn(track: song.track, artwork: nil,
                     metrics: NowPlayingMetrics(size: CGSize(width: 600, height: 720), split: false, useBar: false, stacked: false, hero: 0),
                     reduceMotion: reduceMotion)
            .background(.black)
    }
}
