import AppKit
import QuartzCore
import SwiftUI

/// Opens and closes the sidebar and the inspector without laying the page out inside the motion.
/// AppKit's own split animation moves the detail column's edge every frame, and every one of
/// those frames lays out the whole page. Here a closing pane slides off as a layer transform over
/// the page as it is, and the split applies the new width in one unanimated update once the pane
/// is gone. An opening pane gets its room in one unanimated update first, then slides in.
@MainActor @Observable
final class PaneMotion {
    enum Side { case sidebar, inspector }

    /// What the split views lay out. Changes only between slides, never during one.
    private(set) var sidebar = true
    private(set) var inspector: Bool
    /// Panes that sit at their full frame but out of sight: one waiting to slide in, one slid off
    /// and waiting for its layout. AppKit hit tests frames, not layers, so a local monitor drops
    /// presses on them, and their lists are hidden from VoiceOver.
    @ObservationIgnored private var veiled: [Side: [NSView]] = [:]
    @ObservationIgnored private var clicks: Any?
    #if KOPUZ_PERF
    /// Called while a pane sits at its full frame out of sight, for the input checks.
    @ObservationIgnored static var unseen: ((Side) -> Void)?
    #endif
    /// Set while one of these unanimated updates lays out, so the page takes the new insets at once.
    var layingOut: Bool { layouts > 0 }
    /// One per unanimated update in flight; both sides can lay out at once.
    @ObservationIgnored private var layouts = 0
    @ObservationIgnored var reduceMotion = false
    /// Whether the window's state hides a side, so AppKit collapsing it is not the person's choice.
    @ObservationIgnored var overridden: (Side) -> Bool = { _ in false }
    @ObservationIgnored private weak var navigation: NSSplitViewController?
    @ObservationIgnored private weak var panes: NSSplitViewController?
    /// The state a running slide is heading for, per side.
    @ObservationIgnored private var targets: [Side: Bool] = [:]
    @ObservationIgnored private var generation: [Side: Int] = [:]
    @ObservationIgnored private var observations: [NSKeyValueObservation] = []
    @ObservationIgnored private var resizes: [NSObjectProtocol] = []
    /// Where an opening pane waits, off screen, until its slide starts.
    @ObservationIgnored private var held: [Side: (x: CGFloat, opacity: Float)] = [:]
    /// The layout a slide waits on, per side, until AppKit reports the item collapsed or expanded.
    @ObservationIgnored private var landing: [Side: (shown: Bool, id: Int, done: () -> Void)] = [:]
    @ObservationIgnored private var landings = 0
    /// A narrow window keeps the sidebar collapsed while the inspector is open; once the
    /// inspector has given its room back, the sidebar slides in as an opening.
    @ObservationIgnored private var sidebarAfterInspector = false
    /// How far the sidebar's room last moved the page's leading edge.
    @ObservationIgnored private var carry: CGFloat = 0
    /// The page lays out left to right, so its leading edge is the one the sidebar moves.
    @ObservationIgnored var pageLeftToRight = true

    static let duration: CFTimeInterval = 0.2

    init(inspector: Bool = Shell.shared.inspector) {
        self.inspector = inspector
    }

    isolated deinit {
        if let clicks { NSEvent.removeMonitor(clicks) }
    }

    func moving(_ side: Side) -> Bool { targets[side] != nil }

    /// Takes the split view controllers SwiftUI built for the window. The sidebar's comes first
    /// on the way up from the detail column, the inspector's after it.
    func attach(from view: NSView) {
        var ancestor = view.superview
        var navigation: NSSplitViewController?
        var panes: NSSplitViewController?
        while let current = ancestor {
            if let split = current as? NSSplitView, let controller = split.delegate as? NSSplitViewController {
                if controller.splitViewItems.contains(where: { $0.behavior == .sidebar }) { navigation = navigation ?? controller }
                if controller.splitViewItems.contains(where: { $0.behavior == .inspector }) { panes = panes ?? controller }
            }
            ancestor = current.superview
        }
        // AppKit's default expansion grows a minimum-size window by the pane's width, even when
        // the same update collapses the sidebar to make room.
        navigation.flatMap { item(.sidebar, in: $0) }?.collapseBehavior = .useConstraints
        panes.flatMap { item(.inspector, in: $0) }?.collapseBehavior = .useConstraints
        if clicks == nil {
            clicks = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .otherMouseDown]) { [weak self] event in
                let (window, point) = (event.windowNumber, event.locationInWindow)
                return MainActor.assumeIsolated { self?.lands(in: window, at: point) == true } ? nil : event
            }
        }
        guard navigation !== self.navigation || panes !== self.panes else { return }
        self.navigation = navigation
        self.panes = panes
        resizes.forEach(NotificationCenter.default.removeObserver)
        resizes = [navigation?.splitView, panes?.splitView].compactMap { $0 }.map { split in
            NotificationCenter.default.addObserver(forName: NSSplitView.didResizeSubviewsNotification, object: split, queue: nil) { [weak self, weak split] _ in
                MainActor.assumeIsolated { if let split { self?.splitResized(split) } }
            }
        }
        observations = [Side.sidebar, .inspector].compactMap { side in
            item(side)?.observe(\.isCollapsed, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.splitChanged(side) }
            }
        }
    }

    // MARK: Requests

    /// Asks for the sidebar in a narrow window while the inspector holds its room: it comes once
    /// the inspector has closed.
    func sidebarOnceInspectorCloses() {
        if !sidebar { sidebarAfterInspector = true }
    }

    /// What the sidebar's visibility binding received. SwiftUI's toolbar button asks through it
    /// before AppKit moves anything, and SwiftUI also reports through it what AppKit did.
    func sidebarRequested(shown: Bool) {
        guard let item = item(.sidebar) else {
            sidebar = shown
            return
        }
        // AppKit already shows this: a report of a change, not a request for one.
        if item.isCollapsed == !shown {
            // A collapse the window's state caused (a narrow window, Now Playing) is not the person's.
            if targets[.sidebar] == nil, !overridden(.sidebar), sidebar != shown { sidebar = shown }
            return
        }
        // The button reads the binding, which keeps the laid out state until a slide ends, so a
        // press during a slide always asks for the opposite of what is on screen: turn back.
        if let target = targets[.sidebar] {
            set(.sidebar, !target)
        } else {
            set(.sidebar, shown)
        }
    }

    /// The inspector follows `Shell.inspector`; this moves the split to it.
    func inspectorRequested(shown: Bool, animated: Bool) {
        if animated {
            set(.inspector, shown)
        } else {
            generation[.inspector, default: 0] += 1
            targets[.inspector] = nil
            inspector = shown
            if !shown, sidebarAfterInspector {
                sidebarAfterInspector = false
                sidebar = true
            }
        }
    }

    func set(_ side: Side, _ shown: Bool) {
        guard shown != (targets[side] ?? laidOut(side)) else { return }
        if side == .inspector, !Shell.shared.fullPlayer {
            if !shown, sidebar, overridden(.sidebar) {
                // Laid out hidden now, which changes nothing on screen, so it can slide in later.
                sidebar = false
                sidebarAfterInspector = true
            } else if shown, sidebarAfterInspector {
                sidebar = true
                sidebarAfterInspector = false
            }
        }
        generation[side, default: 0] += 1
        let token = generation[side, default: 0]
        let opening = shown && !laidOut(side)
        // An inspector that has never been shown has no pane yet; it gets one in the opening pass.
        guard !reduceMotion, !Shell.shared.fullPlayer, let item = item(side),
              (item.viewController.parent as? NSSplitViewController)?.splitView.window?.isVisible == true,
              opening || pane(of: item)?.layer != nil else {
            targets[side] = nil
            held[side] = nil
            veil(side, false)
            layOut(side, shown) {}
            return
        }
        targets[side] = shown
        if opening {
            // The divider and the shadow appear in the pass that expands the item; the split's
            // resize notice puts them with the pane before that pass is drawn.
            held[side] = (offscreen(side, pane(of: item)), 0)
            place(panel(side), x: offscreen(side, pane(of: item)), opacity: 0)
            veil(side, true)
            layOut(side, true) { [weak self] in
                guard let self, self.generation[side] == token else { return }
                self.held[side] = nil
                #if KOPUZ_PERF
                Self.unseen?(side)
                #endif
                self.veil(side, false)
                let away = self.offscreen(side, self.pane(of: item))
                self.slide(side, from: (away, 0), to: (0, 1), distance: away, token: token)
            }
        } else if let layer = pane(of: item)?.layer {
            held[side] = nil
            veil(side, false)
            let away = offscreen(side, pane(of: item))
            let current = layer.presentation() ?? layer
            slide(side, from: (current.affineTransform().tx, current.opacity), to: shown ? (0, 1) : (away, 0),
                  distance: away, token: token)
        }
    }

    // MARK: Motion

    private func slide(_ side: Side, from: (CGFloat, Float), to: (CGFloat, Float), distance: CGFloat, token: Int) {
        let fraction = distance == 0 ? 1 : min(1, abs(to.0 - from.0) / abs(distance))
        let move = CABasicAnimation(keyPath: "transform.translation.x")
        move.fromValue = from.0
        move.toValue = to.0
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = from.1
        fade.toValue = to.1
        let group = CAAnimationGroup()
        group.animations = [move, fade]
        group.duration = Self.duration * max(0.4, fraction)
        // A slide that turns back mid way is already moving, so it does not ease in again.
        group.timingFunction = CAMediaTimingFunction(name: fraction < 1 ? .easeOut : .easeInEaseOut)
        let layers = panel(side)
        // The page under the sidebar travels with it: on an open from where the layout moved it
        // back to its place, on a close to where the coming layout will put it. A layer
        // transform, so the page is not laid out on any frame of the slide.
        let page = side == .sidebar ? self.page() : nil
        let travel = CABasicAnimation(keyPath: "transform.translation.x")
        if let layer = page?.layer {
            travel.fromValue = (layer.presentation() ?? layer).affineTransform().tx
            travel.toValue = to.1 == 0 ? -carried() : 0
            travel.duration = group.duration
            travel.timingFunction = group.timingFunction
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        CATransaction.setCompletionBlock { [weak self] in
            MainActor.assumeIsolated { self?.slideEnded(side, token: token) }
        }
        place(layers, x: to.0, opacity: to.1)
        for layer in layers { layer.add(group, forKey: "paneMotion") }
        if let layer = page?.layer, let x = travel.toValue as? CGFloat {
            layer.setAffineTransform(CGAffineTransform(translationX: x, y: 0))
            layer.add(travel, forKey: "paneMotion")
        }
        CATransaction.commit()
    }

    private func slideEnded(_ side: Side, token: Int) {
        guard generation[side] == token, let target = targets[side] else { return }
        targets[side] = nil
        guard !target else { return }
        let layers = panel(side)
        veil(side, true)
        #if KOPUZ_PERF
        Self.unseen?(side)
        #endif
        layOut(side, false) { [weak self] in
            // Collapsed, the pane and its divider are hidden; put them back for the next time
            // AppKit shows them, by whatever path.
            guard let self, self.generation[side] == token else { return }
            self.place(layers, x: 0, opacity: 1)
            self.veil(side, false)
        }
    }

    /// Applies `shown` to the split without animation, then calls `done` once AppKit has laid
    /// the pane out, on the turn after the one that collapsed or expanded the item, so that pass
    /// has been committed.
    private func layOut(_ side: Side, _ shown: Bool, done: @escaping () -> Void) {
        if landing.removeValue(forKey: side) != nil { layouts -= 1 }
        layouts += 1
        landings += 1
        let id = landings
        landing[side] = (shown, id, done)
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) {
            switch side {
            case .sidebar: sidebar = shown
            case .inspector: inspector = shown
            }
        }
        // AppKit already showing it sends no change to wait for.
        if item(side).map({ $0.isCollapsed == !shown }) ?? true { afterCommit { [weak self] in self?.land(side, id) } }
        // AppKit refusing the change sends none either: put the pane back at rest, unslid.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.land(side, id, refused: true) }
    }

    private func land(_ side: Side, _ id: Int, refused: Bool = false) {
        guard let wait = landing[side], wait.id == id else { return }
        landing[side] = nil
        layouts -= 1
        // A page that reported no edge change, for one, must not stay where a close left it.
        if side == .sidebar, !wait.shown { placePage(0) }
        if refused {
            if held.removeValue(forKey: side) != nil { targets[side] = nil }
            if targets[side] == nil {
                place(panel(side), x: 0, opacity: 1)
                veil(side, false)
            }
        } else {
            wait.done()
        }
        if side == .inspector, !wait.shown, sidebarAfterInspector {
            sidebarAfterInspector = false
            set(.sidebar, true)
        }
    }

    private func veil(_ side: Side, _ on: Bool) {
        for list in veiled.removeValue(forKey: side) ?? [] { list.isHidden = false }
        guard on, let pane = item(side).flatMap(pane(of:)) else { return }
        func lists(_ view: NSView) -> [NSView] { view is NSTableView ? [view] : view.subviews.flatMap(lists) }
        let shown = lists(pane).filter { !$0.isHidden }
        for list in shown { list.isHidden = true }
        veiled[side] = shown
    }

    /// A press on a veiled pane, which the local monitor drops.
    private func lands(in window: Int, at point: NSPoint) -> Bool {
        // The sidebar's glass runs under the toolbar, whose buttons sit above it and stay live.
        guard !veiled.isEmpty, let hit = NSApp.window(withWindowNumber: window)?.contentView?.superview?.hitTest(point) else { return false }
        return veiled.keys.contains { side in
            guard let item = item(side), let pane = pane(of: item) else { return false }
            return hit.isDescendant(of: pane)
        }
    }

    /// Runs `body` once the run loop has committed the Core Animation transaction now open, so
    /// a slide starts after the layout that collapsed or expanded the pane has been drawn.
    private func afterCommit(_ body: @escaping @MainActor () -> Void) {
        // Core Animation commits in a before-waiting observer of order 2000000.
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, false, 2_000_001) { _, _ in
            MainActor.assumeIsolated { body() }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
    }

    /// AppKit collapsed or expanded an item. A pane that comes back by a path other than a slide
    /// (Now Playing closing, a divider) must not stay where the last slide left it.
    private func splitChanged(_ side: Side) {
        guard let item = item(side) else { return }
        if let wait = landing[side], item.isCollapsed == !wait.shown {
            // SwiftUI sizes the pane's contents to the new frame in the turn after AppKit's.
            afterCommit { [weak self] in self?.afterCommit { self?.land(side, wait.id) } }
        }
        if targets[side] == nil, !overridden(side), item.isCollapsed == laidOut(side) {
            // AppKit collapsed or expanded it on its own, for example a divider drag.
            let shown = !item.isCollapsed
            switch side {
            case .sidebar: sidebar = shown
            case .inspector:
                inspector = shown
                Shell.shared.inspector = shown
            }
        }
        guard targets[side] == nil else { return }
        let layers = panel(side)
        for layer in layers { layer.removeAnimation(forKey: "paneMotion") }
        place(layers, x: 0, opacity: 1)
        veil(side, false)
        if side == .sidebar { placePage(0) }
    }

    private func splitResized(_ split: NSSplitView) {
        for (side, value) in held where item(side).flatMap({ pane(of: $0)?.superview }) === split {
            place(panel(side), x: value.x, opacity: value.opacity)
        }
    }

    private func place(_ layers: [CALayer], x: CGFloat, opacity: Float) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for layer in layers {
            layer.setAffineTransform(CGAffineTransform(translationX: x, y: 0))
            layer.opacity = opacity
        }
        CATransaction.commit()
    }

    // MARK: Split items

    private func laidOut(_ side: Side) -> Bool {
        side == .sidebar ? sidebar : inspector
    }

    private func item(_ side: Side) -> NSSplitViewItem? {
        switch side {
        case .sidebar: navigation.flatMap { item(.sidebar, in: $0) }
        case .inspector: panes.flatMap { item(.inspector, in: $0) }
        }
    }

    private func item(_ side: Side, in controller: NSSplitViewController) -> NSSplitViewItem? {
        controller.splitViewItems.first { $0.behavior == (side == .sidebar ? .sidebar : .inspector) }
    }

    /// The split view's arranged subview that holds the item: the floating glass panel, shadow
    /// and all, so the whole panel moves as one.
    private func pane(of item: NSSplitViewItem) -> NSView? {
        let view = item.viewController.view
        let split = (item.viewController.parent as? NSSplitViewController)?.splitView
        return split?.arrangedSubviews.first { view.isDescendant(of: $0) }
    }

    /// The pane with the divider and the shadow AppKit draws beside it as separate views. Left
    /// behind, they would stand as a line and a shadow in open space while the pane moves.
    private func panel(_ side: Side) -> [CALayer] {
        guard let item = item(side), let pane = pane(of: item), let split = pane.superview as? NSSplitView else { return [] }
        let edge = onLeft(side, pane) ? pane.frame.maxX : pane.frame.minX
        let beside = split.subviews.filter { view in
            !split.arrangedSubviews.contains(view) && !view.isHidden
                && view.frame.height >= split.bounds.height - 1 && view.frame.width <= 16
                && view.frame.maxX >= edge - 16 && view.frame.minX <= edge + 16
        }
        return ([pane] + beside).compactMap(\.layer)
    }

    /// Far enough past the window's edge that the panel's shadow is gone too.
    private func offscreen(_ side: Side, _ pane: NSView?) -> CGFloat {
        let width = max(pane?.bounds.width ?? 0, 160) + 24
        return onLeft(side, pane) ? -width : width
    }

    /// Right-to-left puts the sidebar on the right and the inspector on the left.
    private func onLeft(_ side: Side, _ pane: NSView?) -> Bool {
        if let pane, let split = pane.superview, pane.frame.width > 0 { return pane.frame.midX < split.bounds.midX }
        return (side == .sidebar) == (pane?.userInterfaceLayoutDirection != .rightToLeft)
    }

    /// How far a close will move the page's leading edge: what the last layout measured, or the
    /// sidebar's width before one has. Only a sidebar on the left moves the leading edge.
    private func carried() -> CGFloat {
        guard pageLeftToRight, let item = item(.sidebar), let pane = pane(of: item), onLeft(.sidebar, pane) else { return 0 }
        return carry > 0 ? carry : pane.frame.width
    }

    /// The navigation split's page column. It spans the window under the sidebar's glass.
    private func page() -> NSView? {
        guard let navigation, let item = navigation.splitViewItems.first(where: { $0.behavior != .sidebar }) else { return nil }
        return pane(of: item)
    }

    private func placePage(_ x: CGFloat) {
        guard let layer = page()?.layer else { return }
        layer.removeAnimation(forKey: "paneMotion")
        place([layer], x: x, opacity: layer.opacity)
    }

    /// The page took the sidebar's new room in a pane layout. An opening sidebar holds the page
    /// where it was until its slide carries it over; a closed one leaves it where it now is.
    func pageEdgeMoved(by delta: CGFloat) {
        guard pageLeftToRight, let item = item(.sidebar), onLeft(.sidebar, pane(of: item)) else { return }
        carry = abs(delta)
        placePage(delta > 0 && targets[.sidebar] == true ? -delta : 0)
    }
}

extension FocusedValues {
    @Entry var columnRoom: ColumnRoom?
}

/// Show and Hide Sidebar in the View menu. SidebarCommands would send `toggleSidebar:` up the
/// responder chain, where the split view and the window both run AppKit's own animation.
struct SidebarCommand: View {
    @FocusedValue(\.columnRoom) private var room

    var body: some View {
        let sidebar = fluent("interface_sidebar")
        Button(room?.sidebarShown == false ? fluent("mac_show_arg1", ["v1": sidebar]) : fluent("mac_hide_arg1", ["v1": sidebar])) {
            if let room { room.requestSidebar(shown: !room.sidebarShown) }
        }
        .keyboardShortcut("s", modifiers: [.control, .command])
        .disabled(room == nil || Shell.shared.fullPlayer)
    }
}
