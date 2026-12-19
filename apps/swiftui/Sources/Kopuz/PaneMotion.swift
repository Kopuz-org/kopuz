import AppKit
import QuartzCore
import SwiftUI

/// Opens and closes the sidebar and the inspector without laying the page out inside the motion.
/// AppKit's own split animation moves the detail column's edge every frame, and every one of
/// those frames lays out the whole page. Here the pane slides as a layer transform and the page
/// is laid out once, while nothing moves: an opening pane gets its frame and slides over the page
/// at its old width, which narrows once the pane is in; a closing pane slides off the page as it
/// is, which widens once the pane is gone.
@MainActor @Observable
final class PaneMotion {
    enum Side { case sidebar, inspector }

    /// What the split views lay out. Changes only between slides, never during one.
    private(set) var sidebar = true
    private(set) var inspector: Bool
    /// Sides whose room the page lays out under, as if their pane were closed, while it opens.
    private(set) var covered: Set<Side> = []
    /// AppKit hit tests frames, not layers, so a local monitor drops presses on a pane that is
    /// moving or out of sight, and on a page drawn away from its frame.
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
    /// The sidebar's room at the page's leading edge, as the page last saw it.
    @ObservationIgnored private var room: CGFloat = 0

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
            cover(side, false)
            layOut(side, shown) {}
            return
        }
        targets[side] = shown
        if opening {
            // The divider and the shadow appear in the pass that expands the item; the split's
            // resize notice puts them with the pane before that pass is drawn.
            held[side] = (offscreen(side, pane(of: item)), 0)
            place(panel(side), x: offscreen(side, pane(of: item)), opacity: 0)
            cover(side, true)
            layOut(side, true) { [weak self] in
                guard let self, self.generation[side] == token else { return }
                self.held[side] = nil
                #if KOPUZ_PERF
                Self.unseen?(side)
                #endif
                let away = self.offscreen(side, self.pane(of: item))
                self.slide(side, from: (away, 0), to: (0, 1), distance: away, token: token)
            }
        } else if let layer = pane(of: item)?.layer {
            held[side] = nil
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
        group.timingFunction = fraction < 1 ? CAMediaTimingFunction(name: .easeOut) : CAMediaTimingFunction(controlPoints: 0.32, 0.72, 0, 1)
        let layers = panel(side)
        // The page under the sidebar travels with it. Laid out wide under an opening sidebar, it
        // is pushed over by the sidebar's room, its far side running under the window edge or the
        // inspector; at its narrow width under a closing one, it moves to where the coming layout
        // puts it.
        let page = side == .sidebar ? self.page() : nil
        let travel = CABasicAnimation(keyPath: "transform.translation.x")
        if let layer = page?.layer {
            travel.fromValue = (layer.presentation() ?? layer).affineTransform().tx
            travel.toValue = (to.1 == 0 ? -carried() : 0) + (covered.contains(.sidebar) ? carried() : 0)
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
        guard !target else {
            // The page takes its narrower width in this update, and `pageLaidOut` puts it back
            // in place under the pane before that update is drawn.
            cover(side, false)
            return
        }
        let layers = panel(side)
        #if KOPUZ_PERF
        Self.unseen?(side)
        #endif
        layOut(side, false) { [weak self] in
            // Collapsed, the pane and its divider are hidden; put them back for the next time
            // AppKit shows them, by whatever path.
            guard let self, self.generation[side] == token else { return }
            self.place(layers, x: 0, opacity: 1)
            self.cover(side, false)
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
                cover(side, false)
                if side == .sidebar { placePage(0) }
            }
        } else {
            wait.done()
        }
        if side == .inspector, !wait.shown, sidebarAfterInspector {
            sidebarAfterInspector = false
            set(.sidebar, true)
        }
    }

    private func cover(_ side: Side, _ on: Bool) {
        guard covered.contains(side) != on else { return }
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) {
            if on { covered.insert(side) } else { covered.remove(side) }
        }
    }

    /// A press on a pane that is moving or out of sight, or on a page drawn away from its frame,
    /// which the local monitor drops.
    private func lands(in window: Int, at point: NSPoint) -> Bool {
        let unseen = [Side.sidebar, .inspector].filter { targets[$0] != nil || held[$0] != nil || landing[$0] != nil }
        let carried = page()?.layer.map { $0.animation(forKey: "paneMotion") != nil || $0.affineTransform() != .identity } == true
        // The sidebar's glass runs under the toolbar, whose buttons sit above it and stay live.
        guard !unseen.isEmpty || carried,
              let hit = NSApp.window(withWindowNumber: window)?.contentView?.superview?.hitTest(point) else { return false }
        if carried, let page = page(), hit.isDescendant(of: page) { return true }
        return unseen.contains { side in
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

    /// How far the sidebar's room moves the page: rightward for a sidebar on the left.
    private func carried() -> CGFloat {
        guard let item = item(.sidebar), let pane = pane(of: item) else { return 0 }
        let room = room > 0 ? room : pane.frame.width
        return onLeft(.sidebar, pane) ? room : -room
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

    /// The page's leading safe area, the sidebar's room while it is open.
    func pageRoom(_ leading: CGFloat) {
        if leading > 0 { room = leading }
    }

    /// The page laid out at new insets, in the update that does so, before it is drawn.
    func pageLaidOut() {
        // A sidebar that has landed leaves the page at its new width, where it is drawn in place.
        if targets[.sidebar] == nil, !covered.contains(.sidebar) { placePage(0) }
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
