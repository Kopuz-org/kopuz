import AppKit
import KopuzProto
import SwiftUI
import Synchronization
import UniformTypeIdentifiers

enum ConfirmScope: Hashable {
    case main
    case settings
}

struct ConfirmRequest: Identifiable {
    let id = UUID()
    let title: String
    let message: String?
    let confirmTitle: String
    let destructive: Bool
    let action: @MainActor () -> Void

    init(
        _ title: String,
        message: String? = nil,
        confirmTitle: String,
        destructive: Bool = true,
        action: @escaping @MainActor () -> Void
    ) {
        self.title = title
        self.message = message
        self.confirmTitle = confirmTitle
        self.destructive = destructive
        self.action = action
    }
}

/// Confirmations for actions in context menus, whose view is gone by the time the question shows.
/// The delete button is `.destructive`, so Return doesn't press it.
@MainActor
@Observable
final class ConfirmCenter {
    static let shared = ConfirmCenter()
    private var pending: [ConfirmScope: ConfirmRequest] = [:]

    func ask(
        _ title: String,
        message: String? = nil,
        confirmTitle: String,
        destructive: Bool = true,
        in scope: ConfirmScope? = nil,
        action: @escaping @MainActor () -> Void
    ) {
        let target = scope ?? Self.activeScope()
        pending[target] = ConfirmRequest(
            title,
            message: message,
            confirmTitle: confirmTitle,
            destructive: destructive,
            action: action
        )
    }

    func request(for scope: ConfirmScope) -> ConfirmRequest? {
        pending[scope]
    }

    func clear(_ scope: ConfirmScope) {
        pending[scope] = nil
    }

    private static func activeScope() -> ConfirmScope {
        if let window = NSApp.keyWindow,
           window.identifier?.rawValue.localizedCaseInsensitiveContains("settings") == true
           || window.title.localizedCaseInsensitiveContains("settings") {
            return .settings
        }
        return .main
    }
}

extension View {
    /// Shows what is posted to `ConfirmCenter.shared` for `scope`.
    func confirmHost(_ scope: ConfirmScope) -> some View {
        modifier(ConfirmHostModifier(scope: scope))
    }

    func confirmDialog(_ request: Binding<ConfirmRequest?>) -> some View {
        modifier(ConfirmDialogModifier(request: request))
    }
}

private struct ConfirmHostModifier: ViewModifier {
    let scope: ConfirmScope
    private var center: ConfirmCenter { .shared }

    func body(content: Content) -> some View {
        content.confirmDialog(Binding(
            get: { center.request(for: scope) },
            set: { if $0 == nil { center.clear(scope) } }
        ))
    }
}

private struct ConfirmDialogModifier: ViewModifier {
    @Binding var request: ConfirmRequest?

    func body(content: Content) -> some View {
        content.confirmationDialog(
            request?.title ?? "",
            isPresented: Binding(
                get: { request != nil },
                set: { if !$0 { request = nil } }
            ),
            titleVisibility: .visible,
            presenting: request
        ) { item in
            Button(item.confirmTitle, role: item.destructive ? .destructive : nil) {
                request = nil
                item.action()
            }
            Button("Cancel", role: .cancel) {
                request = nil
            }
        } message: { item in
            if let message = item.message, !message.isEmpty {
                Text(message)
            }
        }
    }
}

/// The header, inline error and footer buttons every sheet shares.
struct SheetScaffold<Content: View, Actions: View>: View {
    let title: Text
    var subtitle: String?
    var error: String?
    var busy = false
    var width: CGFloat = 460
    var height: CGFloat?
    var minHeight: CGFloat?
    @ViewBuilder var content: () -> Content
    @ViewBuilder var actions: () -> Actions

    init(
        title: LocalizedStringKey,
        subtitle: String? = nil,
        error: String? = nil,
        busy: Bool = false,
        width: CGFloat = 460,
        height: CGFloat? = nil,
        minHeight: CGFloat? = nil,
        @ViewBuilder content: @escaping () -> Content,
        @ViewBuilder actions: @escaping () -> Actions
    ) {
        self.title = Text(title)
        self.subtitle = subtitle
        self.error = error
        self.busy = busy
        self.width = width
        self.height = height
        self.minHeight = minHeight
        self.content = content
        self.actions = actions
    }

    init(
        verbatim title: String,
        subtitle: String? = nil,
        error: String? = nil,
        busy: Bool = false,
        width: CGFloat = 460,
        height: CGFloat? = nil,
        minHeight: CGFloat? = nil,
        @ViewBuilder content: @escaping () -> Content,
        @ViewBuilder actions: @escaping () -> Actions
    ) {
        self.title = Text(verbatim: title)
        self.subtitle = subtitle
        self.error = error
        self.busy = busy
        self.width = width
        self.height = height
        self.minHeight = minHeight
        self.content = content
        self.actions = actions
    }

    var body: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 2) {
                title
                    .font(.headline)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 18)
            .padding(.vertical, 14)

            Divider()

            content()
                .disabled(busy)
                .frame(maxWidth: .infinity, maxHeight: .infinity)

            Divider()

            HStack(spacing: 10) {
                if let error, !error.isEmpty {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                actions()
            }
            .padding(.horizontal, 18)
            .padding(.vertical, 12)
        }
        .frame(width: width)
        .frame(minHeight: minHeight, idealHeight: height, maxHeight: height)
        .interactiveDismissDisabled(busy)
    }
}

@MainActor
func pickFiles(types: [UTType], multiple: Bool = false, prompt: String? = nil) async -> [URL] {
    let panel = NSOpenPanel()
    panel.allowedContentTypes = types
    panel.canChooseFiles = true
    panel.canChooseDirectories = false
    panel.allowsMultipleSelection = multiple
    if let prompt { panel.prompt = prompt }
    return await presentOpenPanel(panel)
}

@MainActor
func pickFolders(multiple: Bool = false, prompt: String? = nil) async -> [URL] {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.allowsMultipleSelection = multiple
    panel.prompt = prompt ?? String(localized: "Choose")
    return await presentOpenPanel(panel)
}

@MainActor
func pickSaveLocation(types: [UTType], suggestedName: String) async -> URL? {
    let panel = NSSavePanel()
    panel.allowedContentTypes = types
    panel.nameFieldStringValue = suggestedName
    return await withCheckedContinuation { continuation in
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            continuation.resume(returning: response == .OK ? panel.url : nil)
        }
        if let window = NSApp.keyWindow {
            panel.beginSheetModal(for: window, completionHandler: finish)
        } else {
            panel.begin(completionHandler: finish)
        }
    }
}

@MainActor
private func presentOpenPanel(_ panel: NSOpenPanel) async -> [URL] {
    await withCheckedContinuation { continuation in
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            continuation.resume(returning: response == .OK ? panel.urls : [])
        }
        if let window = NSApp.keyWindow {
            panel.beginSheetModal(for: window, completionHandler: finish)
        } else {
            panel.begin(completionHandler: finish)
        }
    }
}

enum ActionMetrics {
    static let height: CGFloat = 32
    static let spacing: CGFloat = 10
}

extension View {
    /// Glass buttons on macOS 26, bordered ones before that.
    func chromeButton(prominent: Bool = false, circle: Bool = false) -> some View {
        modifier(ChromeButtonModifier(prominent: prominent, circle: circle))
    }

    /// A flat card for scrolling pages, where glass is slow.
    func contentCard(radius: CGFloat = 12, hovered: Bool = false) -> some View {
        modifier(ContentCardModifier(radius: radius, hovered: hovered))
    }
}

/// Glass fades a button's label past reading in an inactive window whatever its color, so
/// buttons are bordered ones there, which have the same metrics.
private struct ChromeButtonModifier: ViewModifier {
    let prominent: Bool
    let circle: Bool
    @Environment(\.themeColors) private var colors
    @Environment(\.appearsActive) private var active

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(macOS 26.0, *) {
            if !active {
                content
                    .buttonStyle(.bordered)
                    .buttonBorderShape(circle ? .circle : .capsule)
            } else if prominent {
                if let accent = colors["accent"] {
                    content
                        .buttonStyle(.glassProminent)
                        .buttonBorderShape(circle ? .circle : .capsule)
                        .foregroundStyle(ThemeColors.scheme(accent) == .light ? Color.black : Color.white)
                } else {
                    content
                        .buttonStyle(.glassProminent)
                        .buttonBorderShape(circle ? .circle : .capsule)
                }
            } else {
                content
                    .buttonStyle(.glass)
                    .buttonBorderShape(circle ? .circle : .capsule)
            }
        } else {
            if prominent {
                content
                    .buttonStyle(.borderedProminent)
                    .buttonBorderShape(circle ? .circle : .capsule)
            } else {
                content
                    .buttonStyle(.bordered)
                    .buttonBorderShape(circle ? .circle : .capsule)
            }
        }
    }
}

private struct ContentCardModifier: ViewModifier {
    let radius: CGFloat
    let hovered: Bool
    @Environment(\.themeColors) private var colors

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        let fill: AnyShapeStyle = if let raised = colors["raised"] {
            AnyShapeStyle(raised.opacity(hovered ? 1 : 0.72))
        } else if hovered {
            AnyShapeStyle(.quaternary)
        } else {
            AnyShapeStyle(.quaternary.opacity(0.55))
        }
        content
            .background(fill, in: shape)
            .overlay {
                shape.strokeBorder(.primary.opacity(0.06), lineWidth: 0.5)
            }
            .contentShape(shape)
    }
}

/// Hover, selection and right click for all of a `TrackRows`, tracked once instead of in every row.
@MainActor
@Observable
final class TrackListHover {
    private(set) var hoveredIndex: Int?
    var selectedIndex: Int?
    @ObservationIgnored let containerHighlight: Bool
    @ObservationIgnored private var lastIndex: Int?
    @ObservationIgnored private var pending: (y: CGFloat, count: Int)?
    @ObservationIgnored fileprivate weak var rows: NSView?

    init(containerHighlight: Bool = false) {
        self.containerHighlight = containerHighlight
    }

    static func hitIndex(y: CGFloat, count: Int) -> Int? {
        guard y >= 0, count > 0 else { return nil }
        let index = Int(y / TrackRow.rowHeight)
        return index >= 0 && index < count ? index : nil
    }

    func update(y: CGFloat, count: Int) {
        let hit = Self.hitIndex(y: y, count: count)
        lastIndex = hit
        if ScrollActivity.active {
            if hoveredIndex != nil { hoveredIndex = nil }
            pending = (y, count)
            ScrollActivity.whenIdle(for: self) { [weak self] in self?.flushPending() }
            return
        }
        pending = nil
        if hoveredIndex != hit { hoveredIndex = hit }
    }

    func end() {
        pending = nil
        if hoveredIndex != nil { hoveredIndex = nil }
    }

    func clamp(count: Int) {
        if let hovered = hoveredIndex, hovered >= count { hoveredIndex = nil }
        if let last = lastIndex, last >= count { lastIndex = nil }
        if let selected = selectedIndex, selected >= count {
            selectedIndex = count > 0 ? count - 1 : nil
        }
    }

    /// Move the selection with the arrow keys and keep it on screen.
    func step(_ by: Int, count: Int) {
        let next = selectedIndex.map { min(max($0 + by, 0), count - 1) } ?? 0
        selectedIndex = next
        rows?.scrollToVisible(NSRect(x: 0, y: CGFloat(next) * TrackRow.rowHeight, width: 1, height: TrackRow.rowHeight))
    }

    func contextIndex(count: Int) -> Int? {
        if let hovered = hoveredIndex, hovered >= 0, hovered < count { return hovered }
        if let last = lastIndex, last >= 0, last < count { return last }
        if let selected = selectedIndex, selected >= 0, selected < count { return selected }
        return nil
    }

    private func flushPending() {
        guard let pending, !ScrollActivity.active else { return }
        self.pending = nil
        let next = Self.hitIndex(y: pending.y, count: pending.count)
        lastIndex = next
        if hoveredIndex != next { hoveredIndex = next }
    }
}

/// Sits behind a list's rows so the arrow keys can scroll to one: a `ScrollViewReader` would have
/// to wrap the page's scroll view, which the list is only a part of.
struct TrackListAnchor: NSViewRepresentable {
    let hover: TrackListHover

    func makeNSView(context: Context) -> AnchorView {
        let view = AnchorView()
        hover.rows = view
        return view
    }

    func updateNSView(_ view: AnchorView, context: Context) { hover.rows = view }

    final class AnchorView: NSView {
        override var isFlipped: Bool { true }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

/// Which row of a playlist the queue is on, as a song in it twice is on two rows.
private struct QueuedRow: ViewModifier {
    private struct Key: Equatable {
        let playlist: String
        let revision: UInt64
        let index: UInt32?
        let epoch: Int
        let context: Kopuz_V1_QueueContext?
        let keys: [String]
    }

    private var daemon: Daemon { .shared }
    @Binding var row: Int?
    let playlistID: String?
    let tracks: [Track]

    private var key: Key? {
        playlistID.map {
            Key(
                playlist: $0,
                revision: daemon.queueRevision,
                index: daemon.queueIndex,
                epoch: daemon.queueEpoch,
                context: daemon.context,
                keys: tracks.map(\.key)
            )
        }
    }

    func body(content: Content) -> some View {
        content.task(id: key) {
            guard let playlistID else { return }
            row = nil
            let context = Kopuz_V1_QueueContext.playlist(playlistID)
            guard daemon.context == context,
                  let queue = try? await daemon.api?.getQueueSnapshot(.init()),
                  !Task.isCancelled, queue.matches(context, tracks: tracks) else { return }
            row = queue.physicalIndex
        }
    }
}

extension View {
    func queuedRow(_ row: Binding<Int?>, playlistID: String?, tracks: [Track]) -> some View {
        modifier(QueuedRow(row: row, playlistID: playlistID, tracks: tracks))
    }
}

/// The hover and selection background, one layer that moves instead of one per row.
struct TrackListHighlights: View {
    let hover: TrackListHover
    let count: Int
    @Environment(\.themeColors) private var colors

    var body: some View {
        ZStack(alignment: .top) {
            if let hovered = hover.hoveredIndex, hovered >= 0, hovered < count, hovered != hover.selectedIndex {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary))
                    .frame(height: TrackRow.rowHeight)
                    .offset(y: CGFloat(hovered) * TrackRow.rowHeight)
            }
            if let selected = hover.selectedIndex, selected >= 0, selected < count {
                let isHovered = hover.hoveredIndex == selected
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(.tint.opacity(isHovered ? 0.22 : 0.16))
                    .frame(height: TrackRow.rowHeight)
                    .offset(y: CGFloat(selected) * TrackRow.rowHeight)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Keeps row IDs between redraws while the tracks stay the same.
@MainActor
private final class IdentifiedRowCache {
    struct Entry: Identifiable {
        let id: String
        let index: Int
        let track: Track
    }

    private var entries: [Entry] = []

    func resolve(_ tracks: [Track]) -> [Entry] {
        if entries.count == tracks.count && tracks.elementsEqual(entries, by: { $0 == $1.track }) {
            return entries
        }
        var counts: [String: Int] = [:]
        counts.reserveCapacity(tracks.count)
        let built = tracks.enumerated().map { index, track in
            let seen = counts[track.key, default: 0]
            counts[track.key] = seen + 1
            let id = seen == 0 ? track.key : "\(track.key)#\(seen)"
            return Entry(id: id, index: index, track: track)
        }
        entries = built
        return built
    }
}

/// A list of tracks as rows: cover or number, title and artist, album, favorite and length.
/// Double-click or Return plays the selected row.
struct TrackRows: View {
    private var daemon: Daemon { .shared }
    let tracks: [Track]
    var playlistID: String?
    var numbered = false
    var showsAlbum = true
    /// Hairlines between rows, inset from the number or cover column, as Music draws album lists.
    var separators = false
    /// Set inside a playlist the source lets you edit, to offer removing a song from it.
    var remove: ((Int) -> Void)?
    /// Set inside a playlist the source reorders: move the song at the first index to the second.
    var move: ((Int, Int) -> Void)?
    /// Offer deleting the songs' files, where the page's source deletes from disk.
    var deletable = false
    var oneClick = false
    var play: (Int) -> Void

    @State private var queuedRow: Int?
    @State private var listHover = TrackListHover(containerHighlight: true)
    @State private var rowCache = IdentifiedRowCache()
    @FocusState private var listFocused: Bool

    var body: some View {
        let rows = rowCache.resolve(tracks)
        LazyVStack(spacing: 0) {
            ForEach(rows) { entry in
                TrackRow(
                    track: entry.track,
                    index: entry.index,
                    inPlayingList: playlistID == nil || queuedRow == entry.index,
                    numbered: numbered,
                    showsAlbum: showsAlbum,
                    separator: separators && entry.index < tracks.count - 1,
                    edits: edits(entry.index),
                    oneClick: oneClick,
                    listHover: listHover,
                    onSelect: { listFocused = true }
                ) {
                    play(entry.index)
                }
                .draggable(DraggedSongs.shared.begin(entry.track.key))
            }
        }
        .background(alignment: .top) {
            TrackListHighlights(hover: listHover, count: tracks.count)
        }
        .background { TrackListAnchor(hover: listHover) }
        .contentShape(.rect)
        .onContinuousHover(coordinateSpace: .local) { phase in
            switch phase {
            case .active(let point):
                listHover.update(y: point.y, count: tracks.count)
            case .ended:
                listHover.end()
            }
        }
        .onDisappear { listHover.end() }
        .onChange(of: tracks.count) { _, newCount in
            listHover.clamp(count: newCount)
        }
        .contextMenu {
            TrackRowsContextMenu(
                hover: listHover,
                tracks: tracks,
                edits: edits,
                play: play
            )
        }
        .focusable()
        .focused($listFocused)
        .focusEffectDisabled()
        .onKeyPress(.downArrow) {
            guard !tracks.isEmpty else { return .ignored }
            listHover.step(1, count: tracks.count)
            return .handled
        }
        .onKeyPress(.upArrow) {
            guard !tracks.isEmpty else { return .ignored }
            listHover.step(-1, count: tracks.count)
            return .handled
        }
        .onKeyPress(.return) {
            guard let index = listHover.selectedIndex, tracks.indices.contains(index) else { return .ignored }
            play(index)
            return .handled
        }
        .queuedRow($queuedRow, playlistID: playlistID, tracks: tracks)
    }

    private func edits(_ index: Int) -> RowEdits {
        RowEdits(
            moveUp: move.flatMap { move in index > 0 ? { move(index, index - 1) } : nil },
            moveDown: move.flatMap { move in index + 1 < tracks.count ? { move(index, index + 1) } : nil },
            remove: remove.map { remove in { remove(index) } },
            delete: deletable
        )
    }
}

private struct TrackRowsContextMenu: View {
    let hover: TrackListHover
    let tracks: [Track]
    let edits: (Int) -> RowEdits
    let play: (Int) -> Void

    var body: some View {
        if let index = hover.contextIndex(count: tracks.count), tracks.indices.contains(index) {
            let track = tracks[index]
            TrackMenu(track: track, play: { play(index) }, edits: edits(index))
            if track.hasArtwork {
                PictureItems(ref: track.artwork, name: "\(track.artist) - \(track.title)")
            }
        }
    }
}

struct TrackRow: View {
    static let leadingWidth: CGFloat = 36
    static let rowHeight: CGFloat = 48

    let track: Track
    let index: Int
    var inPlayingList = true
    var numbered = false
    var showsAlbum = true
    var separator = false
    var edits = RowEdits()
    /// The catalog item the row stands for, when a source's listing handed one.
    var catalog: CatalogItem?
    /// Play on one click, for a row that stands alone on a shelf rather than in a list to pick from.
    var oneClick = false
    /// The list's shared hover. Nil for a row on its own.
    var listHover: TrackListHover? = nil
    var onSelect: (@MainActor () -> Void)? = nil
    var play: () -> Void

    @State private var localHover = false
    @Environment(\.themeColors) private var colors

    var body: some View {
        let usesContainerHighlight = listHover?.containerHighlight == true
        let base = rowContent
            .frame(height: Self.rowHeight)
            .background {
                if !usesContainerHighlight {
                    TrackRowHighlight(
                        index: index,
                        listHover: listHover,
                        localHover: localHover,
                        separator: separator
                    )
                }
            }
            .overlay(alignment: .bottom) {
                if usesContainerHighlight && separator {
                    TrackRowSeparator(index: index, listHover: listHover)
                }
            }
            .contentShape(.rect)
            .modifier(TrackRowTapModifier(
                oneClick: oneClick,
                index: index,
                listHover: listHover,
                onSelect: onSelect,
                play: play
            ))
            .accessibilityElement(children: .combine)
            .accessibilityAction { play() }
            .accessibilityAction(named: "Play", play)
            .accessibilityAction(named: "Play Next") {
                Daemon.shared.enqueue([track], next: true)
            }
            .accessibilityAction(named: "Add to Queue") {
                Daemon.shared.enqueue([track], next: false)
            }
            .accessibilityAction(named: "Toggle Favorite") {
                let fav = Daemon.shared.isFavorite(track.key)
                Daemon.shared.setFavorite(track.key, !fav)
            }
            .modifier(TrackRowRemoveA11y(remove: edits.remove))

        if listHover != nil {
            base
        } else {
            base
                .scrollQuietHover($localHover)
                .onDisappear { localHover = false }
                .draggable(DraggedSongs.shared.begin(track.key))
                .contextMenu {
                    TrackMenu(track: track, play: play, edits: edits, catalog: catalog)
                    if track.hasArtwork {
                        PictureItems(ref: track.artwork, name: "\(track.artist) - \(track.title)")
                    }
                }
        }
    }

    /// The cover reads neither hover nor playback, so neither redraws it.
    private var rowContent: some View {
        HStack(spacing: 12) {
            Group {
                if numbered {
                    TrackRowNumberLeading(
                        track: track,
                        index: index,
                        inPlayingList: inPlayingList,
                        listHover: listHover,
                        localHover: localHover,
                        play: play
                    )
                } else {
                    Artwork(ref: track.hasArtwork ? track.artwork : nil, size: Self.leadingWidth)
                        .cover(Self.leadingWidth, radius: 5)
                        .overlay {
                            TrackRowCoverOverlay(
                                trackKey: track.key,
                                index: index,
                                inPlayingList: inPlayingList,
                                listHover: listHover,
                                localHover: localHover,
                                play: play
                            )
                        }
                }
            }
            .frame(width: Self.leadingWidth, height: Self.leadingWidth)

            TrackRowTitle(
                trackKey: track.key,
                title: track.title,
                artist: track.artist,
                inPlayingList: inPlayingList
            )
            .frame(maxWidth: .infinity, alignment: .leading)

            if showsAlbum {
                Text(track.album)
                    .font(.callout)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }

            TrackRowFavorite(
                trackKey: track.key,
                index: index,
                listHover: listHover,
                localHover: localHover
            )
            .frame(width: 28, height: 28)

            Text(track.durationText)
                .font(.callout.monospacedDigit())
                .foregroundStyle(colors["text-muted"] ?? .secondary)
                .frame(minWidth: 40, alignment: .trailing)

            TrackRowMore(
                track: track,
                index: index,
                edits: edits,
                catalog: catalog,
                listHover: listHover,
                localHover: localHover,
                play: play
            )
            .frame(width: 28, height: 28)
        }
        .padding(.horizontal, 10)
    }
}

private struct TrackRowTapModifier: ViewModifier {
    let oneClick: Bool
    let index: Int
    let listHover: TrackListHover?
    let onSelect: (@MainActor () -> Void)?
    let play: () -> Void

    @ViewBuilder
    func body(content: Content) -> some View {
        if oneClick {
            content.onTapGesture {
                listHover?.selectedIndex = index
                onSelect?()
                play()
            }
        } else if let listHover {
            content
                .onTapGesture(count: 2) {
                    listHover.selectedIndex = index
                    onSelect?()
                    play()
                }
                .onTapGesture {
                    listHover.selectedIndex = index
                    onSelect?()
                }
        } else {
            content.onTapGesture(count: 2, perform: play)
        }
    }
}

private struct TrackRowSeparator: View {
    let index: Int
    let listHover: TrackListHover?
    @Environment(\.themeColors) private var colors

    var body: some View {
        let hidden = listHover.map {
            $0.hoveredIndex == index
                || $0.hoveredIndex == index + 1
                || $0.selectedIndex == index
                || $0.selectedIndex == index + 1
        } ?? false
        if !hidden {
            let lineColor: AnyShapeStyle = colors["surface"].map { AnyShapeStyle($0.opacity(0.35)) }
                ?? AnyShapeStyle(.separator)
            Rectangle()
                .fill(lineColor)
                .frame(height: 0.5)
                .padding(.leading, 10 + TrackRow.leadingWidth + 12)
                .padding(.trailing, 10)
                .allowsHitTesting(false)
        }
    }
}

private struct TrackRowRemoveA11y: ViewModifier {
    let remove: (() -> Void)?

    func body(content: Content) -> some View {
        if let remove {
            content.accessibilityAction(named: "Remove from Playlist", remove)
        } else {
            content
        }
    }
}

private struct TrackRowHighlight: View {
    let index: Int
    let listHover: TrackListHover?
    let localHover: Bool
    let separator: Bool
    @Environment(\.themeColors) private var colors

    var body: some View {
        let hovering = listHover.map { $0.hoveredIndex == index } ?? localHover
        let selected = listHover?.selectedIndex == index
        let adjacentActive = listHover.map {
            $0.hoveredIndex == index + 1 || $0.selectedIndex == index + 1
        } ?? false
        let fill: AnyShapeStyle = if selected {
            AnyShapeStyle(.tint.opacity(hovering ? 0.22 : 0.16))
        } else if hovering {
            colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary)
        } else {
            AnyShapeStyle(.clear)
        }
        RoundedRectangle(cornerRadius: 8, style: .continuous)
            .fill(fill)
            .overlay(alignment: .bottom) {
                if separator && !hovering && !selected && !adjacentActive {
                    let lineColor: AnyShapeStyle = colors["surface"].map { AnyShapeStyle($0.opacity(0.35)) }
                        ?? AnyShapeStyle(.separator)
                    Rectangle()
                        .fill(lineColor)
                        .frame(height: 0.5)
                        .padding(.leading, 10 + TrackRow.leadingWidth + 12)
                        .padding(.trailing, 10)
                }
            }
    }
}

private struct TrackRowTitle: View {
    let trackKey: String
    let title: String
    let artist: String
    let inPlayingList: Bool
    @Environment(\.themeColors) private var colors

    var body: some View {
        let current = inPlayingList && Daemon.shared.track?.key == trackKey
        VStack(alignment: .leading, spacing: 1) {
            Text(title)
                .foregroundStyle(current ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                .lineLimit(1)
            if !artist.isEmpty {
                Text(artist)
                    .font(.callout)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
            }
        }
    }
}

private struct TrackRowFavorite: View {
    let trackKey: String
    let index: Int
    let listHover: TrackListHover?
    let localHover: Bool
    @Environment(\.themeColors) private var colors

    var body: some View {
        let hovering = listHover.map { $0.hoveredIndex == index || $0.selectedIndex == index } ?? localHover
        let favorite = Daemon.shared.isFavorite(trackKey)
        if hovering {
            FavoriteButton(key: trackKey, favorite: favorite, size: 28)
        } else if favorite {
            Image(systemName: "heart.fill")
                .foregroundStyle(colors["highlight"] ?? .pink)
                .accessibilityHidden(true)
        }
    }
}

private struct TrackRowMore: View {
    let track: Track
    let index: Int
    let edits: RowEdits
    let catalog: CatalogItem?
    let listHover: TrackListHover?
    let localHover: Bool
    let play: () -> Void
    @Environment(\.themeColors) private var colors

    var body: some View {
        let active = listHover.map { $0.hoveredIndex == index || $0.selectedIndex == index } ?? localHover
        if active {
            Menu {
                TrackMenu(track: track, play: play, edits: edits, catalog: catalog)
            } label: {
                Image(systemName: "ellipsis")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .frame(width: 28, height: 28)
                    .contentShape(.rect)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("More")
            .accessibilityLabel("More")
        }
    }
}

/// What changes on a row's cover with hover and playback, apart so the cover isn't redrawn.
private struct TrackRowCoverOverlay: View {
    let trackKey: String
    let index: Int
    let inPlayingList: Bool
    let listHover: TrackListHover?
    let localHover: Bool
    let play: () -> Void
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        let hovering = listHover.map { $0.hoveredIndex == index } ?? localHover
        let current = inPlayingList && Daemon.shared.track?.key == trackKey
        let playingNow = current && Daemon.shared.playing
        let loading = Playback.shared.state(of: .track(trackKey)) == .loading

        if hovering || current || loading {
            ZStack {
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .fill(Color.black.opacity(0.42))
                if loading {
                    PlayGlyph(state: .loading)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.white)
                } else if hovering {
                    Button {
                        if current { Daemon.shared.toggle() } else { play() }
                    } label: {
                        Image(systemName: playingNow ? "pause.fill" : "play.fill")
                            .font(.callout)
                            .foregroundStyle(.white)
                            .frame(width: TrackRow.leadingWidth, height: TrackRow.leadingWidth)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .help(playingNow ? "Pause" : "Play")
                } else if current {
                    PlayingBars(animating: playingNow && !reduceMotion)
                }
            }
        }
    }
}

private struct TrackRowNumberLeading: View {
    let track: Track
    let index: Int
    let inPlayingList: Bool
    let listHover: TrackListHover?
    let localHover: Bool
    let play: () -> Void
    @Environment(\.themeColors) private var colors
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        let hovering = listHover.map { $0.hoveredIndex == index } ?? localHover
        let current = inPlayingList && Daemon.shared.track?.key == track.key
        let playingNow = current && Daemon.shared.playing
        let loading = Playback.shared.state(of: .track(track.key)) == .loading

        if loading {
            PlayGlyph(state: .loading)
                .font(.caption.weight(.semibold))
                .foregroundStyle(colors["accent-soft"] ?? .accentColor)
        } else if hovering {
            Button {
                if current { Daemon.shared.toggle() } else { play() }
            } label: {
                Image(systemName: playingNow ? "pause.fill" : "play.fill")
                    .font(.callout)
                    .foregroundStyle(colors["text"] ?? .primary)
                    .frame(width: TrackRow.leadingWidth, height: TrackRow.leadingWidth)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help(playingNow ? "Pause" : "Play")
        } else if current {
            PlayingBars(animating: playingNow && !reduceMotion, color: colors["accent-soft"] ?? .accentColor)
        } else {
            Text(track.hasTrackNumber && track.trackNumber > 0 ? "\(track.trackNumber)" : "\(index + 1)")
                .font(.callout)
                .foregroundStyle(colors["text-muted"] ?? .secondary)
                .monospacedDigit()
        }
    }
}

/// The caller passes `favorite` in rather than the button reading it from the daemon: a table
/// cell that observes the daemon on its own crashes SwiftUI's table coordinator when the table
/// is torn down during an update (AGGraphGetAttributeSubgraph precondition).
struct FavoriteButton: View {
    @Environment(\.themeColors) private var colors
    private var daemon: Daemon { .shared }
    let key: String
    let favorite: Bool
    var size: CGFloat = 22
    var circle = false
    /// Off in a table, where every row holds one and a tooltip in each stalls the scroll.
    var tooltip = true

    var body: some View {
        let label: LocalizedStringKey = favorite ? "Remove from Favorites" : "Add to Favorites"
        let button = Button {
            daemon.setFavorite(key, !favorite)
        } label: {
            Image(systemName: favorite ? "heart.fill" : "heart")
                .foregroundStyle(
                    favorite
                        ? AnyShapeStyle(colors["highlight"] ?? .pink)
                        : AnyShapeStyle(colors["text-muted"] ?? .secondary)
                )
                .contentTransition(.symbolEffect(.replace))
                .frame(minWidth: size, minHeight: size)
                .modifier(FavoriteButtonBacking(circle: circle))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .disabled(key.isEmpty)
        if tooltip { button.help(label) } else { button }
    }
}

private struct FavoriteButtonBacking: ViewModifier {
    let circle: Bool

    func body(content: Content) -> some View {
        if circle {
            content.glassCircle().contentShape(.circle)
        } else {
            content.contentShape(.rect)
        }
    }
}

/// Which tile of a shelf or grid is under the pointer. One observer serves them all: tracking areas
/// and menus on every tile slow scrolling.
@MainActor
@Observable
final class ShelfHover {
    private(set) var index: Int?
    @ObservationIgnored private var lastIndex: Int?
    @ObservationIgnored private var pendingShelf: (x: CGFloat, stride: CGFloat, tileWidth: CGFloat, count: Int, rtl: Bool)?
    @ObservationIgnored private var pendingGrid: (
        point: CGPoint, columns: Int, itemWidth: CGFloat, itemHeight: CGFloat,
        spacing: CGFloat, rowSpacing: CGFloat, count: Int, leadingOffset: CGFloat, rtl: Bool
    )?

    static func hitIndex(
        x: CGFloat,
        stride: CGFloat,
        tileWidth: CGFloat,
        count: Int,
        layoutDirection: LayoutDirection = .leftToRight
    ) -> Int? {
        guard count > 0, stride > 0 else { return nil }
        let totalWidth = CGFloat(count - 1) * stride + tileWidth
        let effectiveX = layoutDirection == .rightToLeft ? (totalWidth - x) : x
        guard effectiveX >= 0, effectiveX <= totalWidth else { return nil }
        let i = effectiveX == totalWidth ? count - 1 : Int(effectiveX / stride)
        return i >= 0 && i < count && (effectiveX - CGFloat(i) * stride) <= tileWidth ? i : nil
    }

    static func gridHitIndex(
        point: CGPoint,
        columns: Int,
        itemWidth: CGFloat,
        itemHeight: CGFloat,
        spacing: CGFloat,
        rowSpacing: CGFloat,
        count: Int,
        leadingOffset: CGFloat = 0,
        layoutDirection: LayoutDirection = .leftToRight
    ) -> Int? {
        guard count > 0, columns > 0, itemWidth > 0, itemHeight > 0 else { return nil }
        let colStride = itemWidth + spacing
        let rowStride = itemHeight + rowSpacing
        guard colStride > 0, rowStride > 0 else { return nil }
        let gridWidth = CGFloat(columns - 1) * colStride + itemWidth
        let localX = point.x - leadingOffset
        let effectiveX = layoutDirection == .rightToLeft ? (gridWidth - localX) : localX
        guard effectiveX >= 0, effectiveX <= gridWidth, point.y >= 0 else { return nil }
        let col = effectiveX == gridWidth ? columns - 1 : Int(effectiveX / colStride)
        let row = Int(point.y / rowStride)
        guard col >= 0, col < columns,
              (effectiveX - CGFloat(col) * colStride) <= itemWidth,
              (point.y - CGFloat(row) * rowStride) <= itemHeight else { return nil }
        let i = row * columns + col
        return i >= 0 && i < count ? i : nil
    }

    func update(x: CGFloat, stride: CGFloat, tileWidth: CGFloat, count: Int, layoutDirection: LayoutDirection) {
        let hit = Self.hitIndex(x: x, stride: stride, tileWidth: tileWidth, count: count, layoutDirection: layoutDirection)
        lastIndex = hit
        let rtl = layoutDirection == .rightToLeft
        if ScrollActivity.active {
            if index != nil { index = nil }
            pendingGrid = nil
            pendingShelf = (x, stride, tileWidth, count, rtl)
            ScrollActivity.whenIdle(for: self) { [weak self] in self?.flushPending() }
            return
        }
        pendingShelf = nil
        pendingGrid = nil
        if index != hit { index = hit }
    }

    func updateGrid(
        point: CGPoint,
        columns: Int,
        itemWidth: CGFloat,
        itemHeight: CGFloat,
        spacing: CGFloat,
        rowSpacing: CGFloat,
        count: Int,
        leadingOffset: CGFloat = 0,
        layoutDirection: LayoutDirection
    ) {
        let hit = Self.gridHitIndex(
            point: point, columns: columns, itemWidth: itemWidth, itemHeight: itemHeight,
            spacing: spacing, rowSpacing: rowSpacing, count: count,
            leadingOffset: leadingOffset, layoutDirection: layoutDirection
        )
        lastIndex = hit
        let rtl = layoutDirection == .rightToLeft
        if ScrollActivity.active {
            if index != nil { index = nil }
            pendingShelf = nil
            pendingGrid = (point, columns, itemWidth, itemHeight, spacing, rowSpacing, count, leadingOffset, rtl)
            ScrollActivity.whenIdle(for: self) { [weak self] in self?.flushPending() }
            return
        }
        pendingShelf = nil
        pendingGrid = nil
        if index != hit { index = hit }
    }

    func clamp(count: Int) {
        if let index, index >= count { self.index = nil }
        if let last = lastIndex, last >= count { lastIndex = nil }
    }

    func contextIndex(count: Int) -> Int? {
        if let index, index >= 0, index < count { return index }
        if let last = lastIndex, last >= 0, last < count { return last }
        return nil
    }

    func end() {
        pendingShelf = nil
        pendingGrid = nil
        if index != nil { index = nil }
    }

    private func flushPending() {
        guard !ScrollActivity.active else { return }
        if let pending = pendingShelf {
            pendingShelf = nil
            let dir: LayoutDirection = pending.rtl ? .rightToLeft : .leftToRight
            let next = Self.hitIndex(
                x: pending.x, stride: pending.stride, tileWidth: pending.tileWidth,
                count: pending.count, layoutDirection: dir
            )
            lastIndex = next
            if index != next { index = next }
        } else if let pending = pendingGrid {
            pendingGrid = nil
            let dir: LayoutDirection = pending.rtl ? .rightToLeft : .leftToRight
            let next = Self.gridHitIndex(
                point: pending.point, columns: pending.columns, itemWidth: pending.itemWidth,
                itemHeight: pending.itemHeight, spacing: pending.spacing, rowSpacing: pending.rowSpacing,
                count: pending.count, leadingOffset: pending.leadingOffset, layoutDirection: dir
            )
            lastIndex = next
            if index != next { index = next }
        }
    }
}

/// The grid's row height and left edge as the first tile measured them. Not observed, so measuring
/// doesn't redraw the grid.
@MainActor
private final class GridLayoutTracker {
    let spaceID = UUID()
    private(set) var containerSize: CGSize = .zero
    private(set) var firstTileFrame: CGRect?
    private(set) var detectedAlignment: HorizontalAlignment = .center
    private var lastColumns = 0
    private var lastItemWidth: CGFloat = 0
    private var lastSpacing: CGFloat = 0

    func recordContainer(
        _ size: CGSize,
        columns: Int,
        itemWidth: CGFloat,
        spacing: CGFloat,
        layoutDirection: LayoutDirection
    ) {
        containerSize = size
        lastColumns = columns
        lastItemWidth = itemWidth
        lastSpacing = spacing
        recomputeAlignment(columns: columns, itemWidth: itemWidth, spacing: spacing, layoutDirection: layoutDirection)
    }

    func recordFirstTile(_ frame: CGRect, layoutDirection: LayoutDirection) {
        firstTileFrame = frame
        guard lastColumns > 0, lastItemWidth > 0 else { return }
        recomputeAlignment(
            columns: lastColumns,
            itemWidth: lastItemWidth,
            spacing: lastSpacing,
            layoutDirection: layoutDirection
        )
    }

    func recomputeAlignment(
        columns: Int,
        itemWidth: CGFloat,
        spacing: CGFloat,
        layoutDirection: LayoutDirection
    ) {
        lastColumns = columns
        lastItemWidth = itemWidth
        lastSpacing = spacing
        guard let frame = firstTileFrame, columns > 0, itemWidth > 0, containerSize.width > 0 else { return }
        let gridWidth = CGFloat(columns - 1) * (itemWidth + spacing) + itemWidth
        let extra = containerSize.width - gridWidth
        guard extra > 2 else { return }
        let leadingGap = layoutDirection == .rightToLeft ? (containerSize.width - frame.maxX) : frame.minX
        if leadingGap < 2 {
            detectedAlignment = .leading
        } else if abs(leadingGap - extra * 0.5) < 2 {
            detectedAlignment = .center
        } else if abs(leadingGap - extra) < 2 {
            detectedAlignment = .trailing
        }
    }

    func leadingOffset(
        columns: Int,
        itemWidth: CGFloat,
        spacing: CGFloat,
        layoutDirection: LayoutDirection
    ) -> CGFloat {
        guard columns > 0, itemWidth > 0, containerSize.width > 0 else { return 0 }
        let gridWidth = CGFloat(columns - 1) * (itemWidth + spacing) + itemWidth
        let extra = max(0, containerSize.width - gridWidth)
        guard extra > 0.5 else { return 0 }
        if detectedAlignment == .leading {
            return layoutDirection == .rightToLeft ? extra : 0
        }
        if detectedAlignment == .trailing {
            return layoutDirection == .rightToLeft ? 0 : extra
        }
        return extra * 0.5
    }

    func resolvedItemHeight(
        columns: Int,
        itemWidth: CGFloat,
        fallbackHeight: CGFloat,
        rowSpacing: CGFloat,
        count: Int
    ) -> CGFloat {
        let minValid = min(itemWidth, fallbackHeight) * 0.5
        let maxValid = max(itemWidth, fallbackHeight) + 160
        let rows = count > 0 && columns > 0 ? (count + columns - 1) / columns : 0
        if rows > 0, containerSize.height > 0 {
            let derived = (containerSize.height - CGFloat(rows - 1) * rowSpacing) / CGFloat(rows)
            if derived >= minValid, derived <= maxValid { return derived }
        }
        if let height = firstTileFrame?.height, height >= minValid, height <= maxValid {
            return height
        }
        return fallbackHeight
    }
}

private extension EnvironmentValues {
    @Entry var gridLayoutTracker: GridLayoutTracker? = nil
}

extension View {
    /// Hover, clicks and the context menu for a grid's tiles.
    func gridHover(
        _ hover: ShelfHover,
        columns: Int,
        itemWidth: CGFloat,
        itemHeight: CGFloat,
        spacing: CGFloat,
        rowSpacing: CGFloat = 24,
        count: Int,
        onTap: ((Int) -> Void)? = nil,
        menu: @escaping (Int) -> AnyView
    ) -> some View {
        modifier(GridHoverModifier(
            hover: hover,
            columns: columns,
            itemWidth: itemWidth,
            itemHeight: itemHeight,
            spacing: spacing,
            rowSpacing: rowSpacing,
            count: count,
            onTap: onTap,
            menu: menu
        ))
    }
}

private struct GridHoverModifier: ViewModifier {
    let hover: ShelfHover
    let columns: Int
    let itemWidth: CGFloat
    let itemHeight: CGFloat
    let spacing: CGFloat
    let rowSpacing: CGFloat
    let count: Int
    let onTap: ((Int) -> Void)?
    let menu: (Int) -> AnyView
    @State private var tracker = GridLayoutTracker()
    @Environment(\.layoutDirection) private var layoutDirection

    func body(content: Content) -> some View {
        content
            .coordinateSpace(name: tracker.spaceID)
            .environment(\.gridLayoutTracker, tracker)
            .onGeometryChange(for: CGSize.self) { $0.size } action: { size in
                tracker.recordContainer(
                    size,
                    columns: columns,
                    itemWidth: itemWidth,
                    spacing: spacing,
                    layoutDirection: layoutDirection
                )
            }
            .onChange(of: count) { _, newCount in
                hover.clamp(count: newCount)
            }
            .onChange(of: columns) {
                tracker.recomputeAlignment(
                    columns: columns,
                    itemWidth: itemWidth,
                    spacing: spacing,
                    layoutDirection: layoutDirection
                )
            }
            .onChange(of: itemWidth) {
                tracker.recomputeAlignment(
                    columns: columns,
                    itemWidth: itemWidth,
                    spacing: spacing,
                    layoutDirection: layoutDirection
                )
            }
            .onChange(of: layoutDirection) {
                tracker.recomputeAlignment(
                    columns: columns,
                    itemWidth: itemWidth,
                    spacing: spacing,
                    layoutDirection: layoutDirection
                )
            }
            .contentShape(.rect)
            .onTapGesture(coordinateSpace: .local) { point in
                let resolvedLeading = tracker.leadingOffset(
                    columns: columns,
                    itemWidth: itemWidth,
                    spacing: spacing,
                    layoutDirection: layoutDirection
                )
                let resolvedHeight = tracker.resolvedItemHeight(
                    columns: columns,
                    itemWidth: itemWidth,
                    fallbackHeight: itemHeight,
                    rowSpacing: rowSpacing,
                    count: count
                )
                if let onTap,
                   let index = ShelfHover.gridHitIndex(
                       point: point,
                       columns: columns,
                       itemWidth: itemWidth,
                       itemHeight: resolvedHeight,
                       spacing: spacing,
                       rowSpacing: rowSpacing,
                       count: count,
                       leadingOffset: resolvedLeading,
                       layoutDirection: layoutDirection
                   ) {
                    onTap(index)
                }
            }
            .onContinuousHover(coordinateSpace: .local) { phase in
                switch phase {
                case .active(let point):
                    let resolvedLeading = tracker.leadingOffset(
                        columns: columns,
                        itemWidth: itemWidth,
                        spacing: spacing,
                        layoutDirection: layoutDirection
                    )
                    let resolvedHeight = tracker.resolvedItemHeight(
                        columns: columns,
                        itemWidth: itemWidth,
                        fallbackHeight: itemHeight,
                        rowSpacing: rowSpacing,
                        count: count
                    )
                    hover.updateGrid(
                        point: point,
                        columns: columns,
                        itemWidth: itemWidth,
                        itemHeight: resolvedHeight,
                        spacing: spacing,
                        rowSpacing: rowSpacing,
                        count: count,
                        leadingOffset: resolvedLeading,
                        layoutDirection: layoutDirection
                    )
                case .ended:
                    hover.end()
                }
            }
            .contextMenu {
                GridContextMenu(hover: hover, count: count, build: menu)
            }
            .onDisappear { hover.end() }
    }
}

private struct GridContextMenu: View {
    let hover: ShelfHover
    let count: Int
    let build: (Int) -> AnyView

    var body: some View {
        if let index = hover.contextIndex(count: count) {
            build(index)
        }
    }
}

/// A cover with a title and a subtitle under it, for grids and shelves.
struct Tile: View {
    let title: String
    let subtitle: String
    let artwork: Kopuz_V1_ArtworkRef?
    var symbol = "square.stack"
    var round = false
    /// What `play` plays, so the cover's button pauses and resumes it once the player is on it.
    var target: PlayTarget?
    var play: (() -> Void)?
    let open: () -> Void
    /// Without a width the cover has to measure itself with a `GeometryReader`.
    var width: CGFloat?
    /// Hover shared with the shelf or grid around it.
    var shelfHover: ShelfHover?
    var shelfIndex: Int?
    /// Built only when the tile is hovered or right-clicked.
    var lazyMenu: (() -> AnyView)?

    @Environment(\.themeColors) private var colors
    @Environment(\.gridLayoutTracker) private var gridTracker

    init(
        title: String,
        subtitle: String,
        artwork: Kopuz_V1_ArtworkRef?,
        symbol: String = "square.stack",
        round: Bool = false,
        target: PlayTarget? = nil,
        play: (() -> Void)? = nil,
        open: @escaping () -> Void,
        width: CGFloat? = nil,
        shelfHover: ShelfHover? = nil,
        shelfIndex: Int? = nil,
        lazyMenu: (() -> AnyView)? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.artwork = artwork
        self.symbol = symbol
        self.round = round
        self.target = target
        self.play = play
        self.open = open
        self.width = width
        self.shelfHover = shelfHover
        self.shelfIndex = shelfIndex
        self.lazyMenu = lazyMenu
    }

    init<MenuContent: View>(
        title: String,
        subtitle: String,
        artwork: Kopuz_V1_ArtworkRef?,
        symbol: String = "square.stack",
        round: Bool = false,
        target: PlayTarget? = nil,
        play: (() -> Void)? = nil,
        open: @escaping () -> Void,
        width: CGFloat? = nil,
        shelfHover: ShelfHover? = nil,
        shelfIndex: Int? = nil,
        @ViewBuilder menu: @escaping () -> MenuContent
    ) {
        self.init(
            title: title,
            subtitle: subtitle,
            artwork: artwork,
            symbol: symbol,
            round: round,
            target: target,
            play: play,
            open: open,
            width: width,
            shelfHover: shelfHover,
            shelfIndex: shelfIndex,
            lazyMenu: { AnyView(menu()) }
        )
    }

    /// One view at the root: a lazy grid would open every tile just to count its children.
    var body: some View {
        if let shelfHover, let shelfIndex {
            shelfBody(hover: shelfHover, index: shelfIndex)
        } else {
            TileStandalone(
                title: title,
                artwork: artwork,
                round: round,
                target: target,
                play: play,
                open: open,
                width: width,
                lazyMenu: lazyMenu,
                card: card
            )
        }
    }

    /// Hover, clicks and the menu come from the shelf or grid around it.
    private func shelfBody(hover: ShelfHover, index: Int) -> some View {
        card
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { open() }
            .modifier(TilePlayA11y(target: target, play: play))
            .overlay(alignment: .top) {
                TileShelfControls(
                    hover: hover,
                    index: index,
                    title: title,
                    round: round,
                    width: width,
                    target: target,
                    play: play,
                    lazyMenu: lazyMenu
                )
            }
            .frame(width: width)
            .modifier(GridTileMeasure(index: index, tracker: gridTracker))
    }

    private var card: some View {
        VStack(alignment: round ? .center : .leading, spacing: 2) {
            Artwork(ref: artwork, symbol: symbol, size: width)
                .cover(width, radius: 8, circle: round)
                .padding(.bottom, 6)
            Text(title)
                .font(.callout)
                .foregroundStyle(colors["text"] ?? .primary)
                .lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle)
                    .font(.callout)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
            }
        }
        .multilineTextAlignment(round ? .center : .leading)
        .accessibilityElement(children: .combine)
    }
}

private struct GridTileMeasure: ViewModifier {
    let index: Int
    let tracker: GridLayoutTracker?
    @Environment(\.layoutDirection) private var layoutDirection

    @ViewBuilder
    func body(content: Content) -> some View {
        if index == 0, let tracker {
            let spaceID = tracker.spaceID
            content.onGeometryChange(for: CGRect.self) { proxy in
                proxy.frame(in: .named(spaceID))
            } action: { frame in
                tracker.recordFirstTile(frame, layoutDirection: layoutDirection)
            }
        } else {
            content
        }
    }
}

private struct TilePlayA11y: ViewModifier {
    let target: PlayTarget?
    let play: (() -> Void)?

    func body(content: Content) -> some View {
        if let play {
            content.accessibilityAction(named: "Play") {
                if let target { Playback.shared.press(target, start: play) } else { play() }
            }
        } else {
            content
        }
    }
}

/// The hover overlay and buttons of a tile in a shelf or grid, apart so that neither playback nor
/// the pointer rebuilds the cover.
private struct TileShelfControls: View {
    let hover: ShelfHover
    let index: Int
    let title: String
    let round: Bool
    let width: CGFloat?
    let target: PlayTarget?
    let play: (() -> Void)?
    let lazyMenu: (() -> AnyView)?

    var body: some View {
        let hovering = hover.index == index
        let state = target.map { Playback.shared.state(of: $0) } ?? .idle
        let active = state == .loading || state == .playing
        if hovering || active {
            TileCoverOverlay(
                hovering: hovering,
                state: state,
                title: title,
                round: round,
                width: width,
                target: target,
                play: play,
                lazyMenu: hovering ? lazyMenu : nil
            )
        }
    }
}

/// A tile outside a shelf or grid, with its own hover.
private struct TileStandalone<Card: View>: View {
    let title: String
    let artwork: Kopuz_V1_ArtworkRef?
    let round: Bool
    let target: PlayTarget?
    let play: (() -> Void)?
    let open: () -> Void
    let width: CGFloat?
    let lazyMenu: (() -> AnyView)?
    let card: Card
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        Button(action: open) { card.contentShape(.rect) }
            .buttonStyle(TilePressStyle())
            .overlay(alignment: .top) {
                TilePlaybackOverlay(
                    hovering: hovering,
                    title: title,
                    round: round,
                    width: width,
                    target: target,
                    play: play,
                    lazyMenu: hovering ? lazyMenu : nil
                )
            }
            .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
            .modifier(TileMenu(lazyMenu: lazyMenu, artwork: artwork, name: title))
            .modifier(TilePlayA11y(target: target, play: play))
            .tileHelp(title, $hovering)
            .frame(width: width)
    }
}

private struct TilePlaybackOverlay: View {
    let hovering: Bool
    let title: String
    let round: Bool
    let width: CGFloat?
    let target: PlayTarget?
    let play: (() -> Void)?
    let lazyMenu: (() -> AnyView)?

    var body: some View {
        let state = target.map { Playback.shared.state(of: $0) } ?? .idle
        let active = state == .loading || state == .playing
        if hovering || active {
            TileCoverOverlay(
                hovering: hovering,
                state: state,
                title: title,
                round: round,
                width: width,
                target: target,
                play: play,
                lazyMenu: lazyMenu
            )
        }
    }
}

/// Cover dim, floating play/more buttons, and tooltip rendered only while hovered or playing.
private struct TileCoverOverlay: View {
    let hovering: Bool
    let state: Playback.State
    let title: String
    let round: Bool
    let width: CGFloat?
    let target: PlayTarget?
    let play: (() -> Void)?
    let lazyMenu: (() -> AnyView)?

    var body: some View {
        coverArea
            .overlay {
                if hovering {
                    if round {
                        Circle().fill(Color.black.opacity(0.18)).allowsHitTesting(false)
                    } else {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(Color.black.opacity(0.18))
                            .allowsHitTesting(false)
                    }
                }
            }
            .overlay(alignment: round ? .center : .bottomLeading) {
                if let play {
                    Button {
                        if let target { Playback.shared.press(target, start: play) } else { play() }
                    } label: {
                        CoverGlyph { PlayGlyph(state: state) }
                    }
                    .buttonStyle(CoverGlyphStyle())
                    .help(state.help)
                    .accessibilityLabel(state.help)
                    .padding(round ? 0 : 8)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if !round, let lazyMenu, hovering {
                    Menu { lazyMenu() } label: { CoverGlyph { Image(systemName: "ellipsis") } }
                        .menuStyle(.button)
                        .buttonStyle(.plain)
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .help("More")
                        .accessibilityLabel("More")
                        .padding(8)
                }
            }
            .hoverHelp(title, hovering)
    }

    @ViewBuilder
    private var coverArea: some View {
        if let width {
            Color.clear.frame(width: width, height: width)
        } else {
            Color.clear.aspectRatio(1, contentMode: .fit)
        }
    }
}

/// A cover beside a title and a subtitle on a card, for grids of recent items. A click runs
/// `open`; the round button at the trailing edge plays `target`, and stays while it starts or plays.
struct RowCard: View {
    let title: String
    let subtitle: String
    let artwork: Kopuz_V1_ArtworkRef?
    var symbol = "square.stack"
    var coverSize: CGFloat = 44
    let target: PlayTarget
    let play: () -> Void
    let open: () -> Void
    var lazyMenu: (() -> AnyView)?
    /// The song key a drag carries, for a card that stands for one song.
    var drag: String?
    @State private var hovering = false
    @Environment(\.themeColors) private var colors
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
    private static let glyph: CGFloat = 30

    init(
        title: String,
        subtitle: String,
        artwork: Kopuz_V1_ArtworkRef?,
        symbol: String = "square.stack",
        coverSize: CGFloat = 44,
        target: PlayTarget,
        play: @escaping () -> Void,
        open: @escaping () -> Void,
        lazyMenu: (() -> AnyView)? = nil,
        drag: String? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.artwork = artwork
        self.symbol = symbol
        self.coverSize = coverSize
        self.target = target
        self.play = play
        self.open = open
        self.lazyMenu = lazyMenu
        self.drag = drag
    }

    init<MenuContent: View>(
        title: String,
        subtitle: String,
        artwork: Kopuz_V1_ArtworkRef?,
        symbol: String = "square.stack",
        coverSize: CGFloat = 44,
        target: PlayTarget,
        play: @escaping () -> Void,
        open: @escaping () -> Void,
        drag: String? = nil,
        @ViewBuilder menu: @escaping () -> MenuContent
    ) {
        self.init(
            title: title,
            subtitle: subtitle,
            artwork: artwork,
            symbol: symbol,
            coverSize: coverSize,
            target: target,
            play: play,
            open: open,
            lazyMenu: { AnyView(menu()) },
            drag: drag
        )
    }

    var body: some View {
        let state = Playback.shared.state(of: target)
        let current = state == .playing || state == .paused
        let showAction = hovering || state == .loading || state == .playing
        Button(action: open) {
            HStack(spacing: 12) {
                Artwork(ref: artwork, symbol: symbol, size: coverSize)
                    .cover(coverSize, radius: 6)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.callout.weight(.medium))
                        .foregroundStyle(current ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                    if !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.caption)
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                    }
                }
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                Color.clear.frame(width: Self.glyph, height: Self.glyph)
            }
            .padding(4)
            .padding(.trailing, 6)
            .contentCard(radius: 10, hovered: hovering)
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(TilePressStyle())
        .overlay(alignment: .trailing) {
            if showAction {
                Button {
                    Playback.shared.press(target, start: play)
                } label: {
                    CoverGlyph { PlayGlyph(state: state) }
                }
                .buttonStyle(CoverGlyphStyle())
                .help(state.help)
                .accessibilityLabel(state.help)
                .padding(.trailing, 10)
            }
        }
        .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
        .modifier(TileMenu(lazyMenu: lazyMenu, artwork: artwork, name: title))
        .modifier(SongDrag(key: drag))
        .accessibilityAction(named: "Play") { Playback.shared.press(target, start: play) }
        .tileHelp(title, $hovering)
    }
}

/// The keys of songs dragged from this app. A song a source lists need not be in the library, and
/// its bare key looks like any other text dropped from elsewhere.
final class DraggedSongs: Sendable {
    static let shared = DraggedSongs()
    private let keys = Mutex<Set<String>>([])

    func begin(_ key: String) -> String {
        keys.withLock { _ = $0.insert(key) }
        return key
    }

    /// The songs `dropped` names: those `found` in the library and, with `remote`, others of this app's.
    func tracks(_ dropped: [String], found: [Track], remote: Bool) -> [Track] {
        let library = Dictionary(found.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        let dragged = keys.withLock { $0 }
        return dropped.compactMap { key in
            library[key] ?? (remote && dragged.contains(key) ? .with { $0.key = key } : nil)
        }
    }
}

private struct SongDrag: ViewModifier {
    let key: String?

    func body(content: Content) -> some View {
        if let key {
            content.draggable(DraggedSongs.shared.begin(key))
        } else {
            content
        }
    }
}

/// A section's title, with optional controls and a "See All" link at its trailing edge.
struct SectionHeader<Trailing: View>: View {
    let title: Text
    var seeAll: (() -> Void)?
    @ViewBuilder var trailing: Trailing
    @Environment(\.themeColors) private var colors

    init(title: LocalizedStringKey, seeAll: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.init(title: Text(title), seeAll: seeAll, trailing: trailing)
    }

    init(verbatim title: String, seeAll: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.init(title: Text(verbatim: title), seeAll: seeAll, trailing: trailing)
    }

    init(title: Text, seeAll: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.title = title
        self.seeAll = seeAll
        self.trailing = trailing()
    }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            title
                .font(.title3.weight(.semibold))
                .foregroundStyle(colors["text"] ?? .primary)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            trailing
            if let seeAll {
                Button(action: seeAll) {
                    HStack(spacing: 3) {
                        Text("See All")
                        Image(systemName: "chevron.forward")
                            .font(.caption2.weight(.semibold))
                    }
                    .font(.caption)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .padding(.vertical, 4)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
    }
}

/// An arrow in a section's header that turns its pages.
struct PageButton: View {
    let symbol: String
    let label: LocalizedStringKey
    let enabled: Bool
    let action: () -> Void
    @Environment(\.themeColors) private var colors

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(colors["text-muted"] ?? .secondary)
                .frame(width: 24, height: 24)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.35)
        .help(label)
        .accessibilityLabel(label)
    }
}

extension SectionHeader where Trailing == EmptyView {
    init(title: LocalizedStringKey, seeAll: (() -> Void)? = nil) {
        self.init(title: title, seeAll: seeAll) { EmptyView() }
    }

    init(verbatim title: String, seeAll: (() -> Void)? = nil) {
        self.init(verbatim: title, seeAll: seeAll) { EmptyView() }
    }

    init(title: Text, seeAll: (() -> Void)? = nil) {
        self.init(title: title, seeAll: seeAll) { EmptyView() }
    }
}

/// A white glyph on a dark disc, to be readable on any cover.
private struct CoverGlyph<Glyph: View>: View {
    @ViewBuilder var glyph: Glyph

    var body: some View {
        glyph
            .font(.callout.weight(.bold))
            .foregroundStyle(.white)
            .frame(width: 30, height: 30)
            .background(Color.black.opacity(0.62), in: .circle)
            .overlay {
                Circle().strokeBorder(.white.opacity(0.18), lineWidth: 0.5)
            }
            .contentShape(.circle)
    }
}

struct TilePressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(configuration.isPressed ? 0.75 : 1)
    }
}

/// A cover's round button: brighter under the pointer, dimmed while pressed.
private struct CoverGlyphStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        HoverBody(configuration: configuration)
    }

    private struct HoverBody: View {
        let configuration: Configuration
        @State private var hovering = false
        @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

        var body: some View {
            let reduceMotion = Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
            configuration.label
                .brightness(hovering ? 0.12 : 0)
                .scaleEffect(configuration.isPressed && !reduceMotion ? 0.92 : 1)
                .opacity(configuration.isPressed ? 0.8 : 1)
                .animation(reduceMotion ? nil : .snappy(duration: 0.12), value: configuration.isPressed)
                .scrollQuietHover($hovering)
        }
    }
}

private struct TileMenu: ViewModifier {
    let lazyMenu: (() -> AnyView)?
    var artwork: Kopuz_V1_ArtworkRef?
    var name = ""

    func body(content: Content) -> some View {
        content.contextMenu {
            if let lazyMenu { lazyMenu() }
            if let artwork { PictureItems(ref: artwork, name: name) }
        }
    }
}

extension View {
    /// Starts the content at `margin` but lets it scroll to the edges of the column.
    func shelfOverflow(margin: CGFloat = 28) -> some View {
        modifier(ShelfMargins(margin: margin))
    }
}

private struct ShelfMargins: ViewModifier {
    @Environment(\.windowIsFullScreen) private var fullScreen
    let margin: CGFloat

    func body(content: Content) -> some View {
        content.contentMargins(.horizontal, fullScreen ? 0 : margin, for: .scrollContent)
            .padding(.horizontal, fullScreen ? margin : 0)
    }
}

/// A titled row that scrolls sideways, with paging arrows and an optional "See All".
struct Shelf<Content: View>: View {
    let title: Text
    var strapline: String? = nil
    var tileWidth: CGFloat = 170
    /// Opens the shelf's full page from the header's "See All" link.
    var seeAll: (() -> Void)?
    var refresh: (() -> Void)?
    var refreshing = false
    var hover: ShelfHover?
    var itemCount = 0
    var onTap: ((Int) -> Void)?
    var contextMenu: ((Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String))?
    @ViewBuilder var content: Content
    @State private var position = ScrollPosition(edge: .leading)
    @State private var scroll = ShelfScroll()
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.themeColors) private var colors

    private static var margin: CGFloat { 28 }

    init(
        title: LocalizedStringKey,
        strapline: String? = nil,
        tileWidth: CGFloat = 170,
        seeAll: (() -> Void)? = nil,
        refresh: (() -> Void)? = nil,
        refreshing: Bool = false,
        hover: ShelfHover? = nil,
        itemCount: Int = 0,
        onTap: ((Int) -> Void)? = nil,
        contextMenu: ((Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String))? = nil,
        @ViewBuilder content: () -> Content
    ) {
        self.title = Text(title)
        self.strapline = strapline
        self.tileWidth = tileWidth
        self.seeAll = seeAll
        self.refresh = refresh
        self.refreshing = refreshing
        self.hover = hover
        self.itemCount = itemCount
        self.onTap = onTap
        self.contextMenu = contextMenu
        self.content = content()
    }

    init(
        verbatim title: String,
        strapline: String? = nil,
        tileWidth: CGFloat = 170,
        seeAll: (() -> Void)? = nil,
        refresh: (() -> Void)? = nil,
        refreshing: Bool = false,
        hover: ShelfHover? = nil,
        itemCount: Int = 0,
        onTap: ((Int) -> Void)? = nil,
        contextMenu: ((Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String))? = nil,
        @ViewBuilder content: () -> Content
    ) {
        self.title = Text(verbatim: title)
        self.strapline = strapline
        self.tileWidth = tileWidth
        self.seeAll = seeAll
        self.refresh = refresh
        self.refreshing = refreshing
        self.hover = hover
        self.itemCount = itemCount
        self.onTap = onTap
        self.contextMenu = contextMenu
        self.content = content()
    }

    var body: some View {
        let spacing: CGFloat = fullScreen ? shelfSpacing(width: scroll.visible, tile: tileWidth) : 18
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                if let strapline, !strapline.isEmpty {
                    Text(strapline)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(colors["text-muted"] ?? .secondary)
                        .textCase(.uppercase)
                        .lineLimit(1)
                }
                SectionHeader(title: title, seeAll: seeAll) {
                    HStack(spacing: 6) {
                        if let refresh {
                            Button(action: refresh) {
                                if refreshing {
                                    ProgressView()
                                        .controlSize(.small)
                                        .frame(width: 24, height: 24)
                                } else {
                                    Image(systemName: "arrow.clockwise")
                                        .foregroundStyle(.secondary)
                                        .frame(width: 24, height: 24)
                                        .contentShape(.rect)
                                }
                            }
                            .buttonStyle(.borderless)
                            .disabled(refreshing)
                            .help(fluent("refresh"))
                            .accessibilityLabel(fluent("refresh"))
                        }
                        ShelfPager(scroll: scroll, position: $position)
                    }
                }
            }
            .padding(.horizontal, Self.margin)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: spacing) {
                    content
                }
                .padding(.bottom, 6)
                .modifier(ShelfInteraction(
                    hover: hover,
                    stride: tileWidth + spacing,
                    tileWidth: tileWidth,
                    count: itemCount,
                    onTap: onTap,
                    contextMenu: contextMenu
                ))
            }
            .scrollIndicators(.never)
            .scrollPosition($position)
            .onScrollGeometryChange(for: ShelfScroll.Snapshot.self) { ShelfScroll.Snapshot($0) } action: { _, next in
                scroll.update(next)
            }
            .onScrollPhaseChange { _, phase, context in
                if phase == .idle {
                    scroll.updateExtent(context.geometry)
                }
            }
            .shelfOverflow()
        }
    }
}

/// Hover, clicks and the context menu for a shelf's tiles.
struct ShelfInteraction: ViewModifier {
    let hover: ShelfHover?
    let stride: CGFloat
    let tileWidth: CGFloat
    let count: Int
    var onTap: ((Int) -> Void)?
    var contextMenu: ((Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String))?
    @Environment(\.layoutDirection) private var layoutDirection

    @ViewBuilder
    func body(content: Content) -> some View {
        if let hover {
            content
                .contentShape(.rect)
                .onTapGesture(coordinateSpace: .local) { point in
                    if let onTap,
                       let index = ShelfHover.hitIndex(
                           x: point.x,
                           stride: stride,
                           tileWidth: tileWidth,
                           count: count,
                           layoutDirection: layoutDirection
                       ) {
                        onTap(index)
                    }
                }
                .onContinuousHover(coordinateSpace: .local) { phase in
                    switch phase {
                    case .active(let point):
                        hover.update(
                            x: point.x,
                            stride: stride,
                            tileWidth: tileWidth,
                            count: count,
                            layoutDirection: layoutDirection
                        )
                    case .ended:
                        hover.end()
                    }
                }
                .contextMenu {
                    if let contextMenu {
                        ShelfContextMenu(hover: hover, count: count, build: contextMenu)
                    }
                }
                .onDisappear { hover.end() }
        } else {
            content
        }
    }
}

private struct ShelfContextMenu: View {
    let hover: ShelfHover
    let count: Int
    let build: (Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String)

    var body: some View {
        if let index = hover.contextIndex(count: count) {
            let entry = build(index)
            if let menu = entry.menu { menu }
            if let artwork = entry.artwork { PictureItems(ref: artwork, name: entry.name) }
        }
    }
}

/// What a shelf's arrows need of its scroll position. It leaves out the offset, which would redraw
/// the shelf on every frame.
@MainActor
@Observable
private final class ShelfScroll {
    nonisolated struct Extent {
        var visible: CGFloat = 0
        var content: CGFloat = 0
        var leading: CGFloat = 0
        var trailing: CGFloat = 0
        var offset: CGFloat = 0
        var maxOffset: CGFloat { max(0, content + leading + trailing - visible) }

        init() {}

        init(_ geometry: ScrollGeometry) {
            visible = geometry.containerSize.width
            content = geometry.contentSize.width
            leading = geometry.contentInsets.leading
            trailing = geometry.contentInsets.trailing
            offset = geometry.contentOffset.x + geometry.contentInsets.leading
        }
    }

    nonisolated struct Snapshot: Equatable {
        let visibleBucket: Int
        let overflows: Bool
        let back: Bool
        let forward: Bool
        let contentBucket: Int
        let leadingBucket: Int
        let trailingBucket: Int

        init(_ geometry: ScrollGeometry) {
            let visible = geometry.containerSize.width
            let content = geometry.contentSize.width
            let leading = geometry.contentInsets.leading
            let trailing = geometry.contentInsets.trailing
            let offset = geometry.contentOffset.x + leading
            let maxOffset = max(0, content + leading + trailing - visible)
            self.visibleBucket = Int(visible.rounded())
            self.overflows = maxOffset > 1
            self.back = offset > 1
            self.forward = offset < maxOffset - 1
            self.contentBucket = Int(content.rounded())
            self.leadingBucket = Int(leading.rounded())
            self.trailingBucket = Int(trailing.rounded())
        }
    }

    private(set) var visible: CGFloat = 0
    private(set) var overflows = false
    private(set) var back = false
    private(set) var forward = false
    @ObservationIgnored private(set) var extent = Extent()

    func update(_ next: Snapshot) {
        let nextVisible = CGFloat(next.visibleBucket)
        if visible != nextVisible { visible = nextVisible }
        if overflows != next.overflows { overflows = next.overflows }
        if back != next.back { back = next.back }
        if forward != next.forward { forward = next.forward }
        extent.visible = nextVisible
        extent.content = CGFloat(next.contentBucket)
        extent.leading = CGFloat(next.leadingBucket)
        extent.trailing = CGFloat(next.trailingBucket)
        if !next.back {
            extent.offset = 0
        } else if !next.forward {
            extent.offset = extent.maxOffset
        }
    }

    func updateExtent(_ geometry: ScrollGeometry) {
        extent = Extent(geometry)
    }

    func recordPagedOffset(_ target: CGFloat) {
        extent.offset = target
    }
}

private struct ShelfPager: View {
    let scroll: ShelfScroll
    @Binding var position: ScrollPosition
    @Environment(\.themeColors) private var colors
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        if scroll.overflows {
            HStack(spacing: 2) {
                PageButton(symbol: "chevron.backward", label: "Previous Page", enabled: scroll.back) { page(by: -1) }
                PageButton(symbol: "chevron.forward", label: "Next Page", enabled: scroll.forward) { page(by: 1) }
            }
        }
    }

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    private func page(by direction: CGFloat) {
        let extent = scroll.extent
        let step = max(120, extent.visible - extent.leading - extent.trailing)
        let target = min(extent.maxOffset, max(0, extent.offset + direction * step))
        scroll.recordPagedOffset(target)
        withAnimation(reduceMotion ? nil : .smooth(duration: 0.35)) {
            position.scrollTo(x: target - extent.leading)
        }
    }
}

/// Distribute a small remainder between covers so the last tile meets the page margin.
func shelfSpacing(width: CGFloat, tile: CGFloat) -> CGFloat {
    let count = floor((width + 14) / (tile + 14))
    guard count >= 2 else { return 18 }
    let gap = (width - count * tile) / (count - 1)
    return gap <= 34 ? gap : 18
}

/// A page title with optional trailing controls, for pages without a header image.
struct PageHeader<Trailing: View>: View {
    let title: Text
    @ViewBuilder var trailing: Trailing
    @Environment(\.themeColors) private var colors

    init(title: LocalizedStringKey, @ViewBuilder trailing: () -> Trailing) {
        self.title = Text(title)
        self.trailing = trailing()
    }

    init(verbatim title: String, @ViewBuilder trailing: () -> Trailing) {
        self.title = Text(verbatim: title)
        self.trailing = trailing()
    }

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            title
                .font(.title2.bold())
                .foregroundStyle(colors["text"] ?? .primary)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            trailing
        }
        .padding(.horizontal, 28)
        .padding(.top, 16)
    }
}

extension PageHeader where Trailing == EmptyView {
    init(_ title: LocalizedStringKey) {
        self.init(title: title) { EmptyView() }
    }

    init(verbatim title: String) {
        self.init(verbatim: title) { EmptyView() }
    }
}

/// The trailing circle of a page's action row, holding secondary actions.
struct MoreActionsMenu<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        Menu(content: content) {
            Image(systemName: "ellipsis")
                .font(.callout.weight(.semibold))
                .frame(width: 18, height: 18)
        }
        .menuStyle(.button)
        .menuIndicator(.hidden)
        .chromeButton(circle: true)
        .fixedSize()
        .help("More")
        .accessibilityLabel("More")
    }
}

@MainActor
@Observable
final class CatalogMarks {
    enum Mark: Sendable { case follow, save }

    static let shared = CatalogMarks()
    private var taken: [String: Bool] = [:]
    @ObservationIgnored private var sending: Set<String> = []
    private var daemon: Daemon { .shared }

    private func ref(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) -> String? {
        switch mark {
        case .follow: actions.hasFollowRef && daemon.capabilities.follow ? actions.followRef : nil
        case .save: actions.hasSaveRef && daemon.capabilities.save ? actions.saveRef : nil
        }
    }

    private func slot(_ mark: Mark, _ ref: String) -> String {
        "\(daemon.activeSource?.id ?? "")\u{1F}\(mark == .follow ? "f" : "s")\u{1F}\(ref)"
    }

    func offers(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) -> Bool {
        ref(mark, actions) != nil
    }

    func isOn(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) -> Bool {
        guard let ref = ref(mark, actions) else { return false }
        return taken[slot(mark, ref)] ?? (mark == .follow ? actions.followed : actions.saved)
    }

    func toggle(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions) {
        set(mark, actions, on: !isOn(mark, actions))
    }

    func set(_ mark: Mark, _ actions: Kopuz_V1_CatalogActions, on: Bool) {
        guard let ref = ref(mark, actions) else { return }
        let slot = slot(mark, ref)
        guard !sending.contains(slot) else { return }
        let before = isOn(mark, actions)
        taken[slot] = on
        sending.insert(slot)
        Task {
            let answer = await daemon.perform { api in
                switch mark {
                case .follow: try await api.follow(.with {
                    $0.artistRef = ref
                    $0.follow = on
                })
                case .save: try await api.save(.with {
                    $0.itemRef = ref
                    $0.saved = on
                })
                }
            }
            sending.remove(slot)
            if answer == nil { taken[slot] = before }
        }
    }
}

@MainActor
@Observable
final class SonicPathStart {
    static let shared = SonicPathStart()
    private(set) var from: String?

    func mark(_ key: String) {
        from = key
        Daemon.shared.raise(Notice(level: .info, text: String(localized: "Sonic path starts here. Pick \u{201C}Sonic Path to Here\u{201D} on another song.")))
    }

    func finish(at to: String) {
        guard let from else { return }
        self.from = nil
        let daemon = Daemon.shared
        daemon.raise(Notice(level: .info, text: String(localized: "Starting radio…")))
        Task {
            _ = await daemon.perform { try await $0.setQueue(.with {
                $0.mode = .replace
                $0.context = .with { $0.sonicPath = .with {
                    $0.from = from
                    $0.to = to
                } }
                $0.startIndex = 0
            }) }
        }
    }
}

/// Subscribe to an artist, or save an album or playlist, from a page's action row.
struct CatalogMarkButton: View {
    private var marks: CatalogMarks { .shared }
    let mark: CatalogMarks.Mark
    let actions: Kopuz_V1_CatalogActions

    var body: some View {
        let on = marks.isOn(mark, actions)
        ViewThatFits(in: .horizontal) {
            button(on: on, compact: false)
            button(on: on, compact: true)
        }
    }

    @ViewBuilder
    private func button(on: Bool, compact: Bool) -> some View {
        let title = labelTitle(on: on)
        let helpText = helpTitle(on: on)
        Button { marks.toggle(mark, actions) } label: {
            Label(title, systemImage: on ? "checkmark" : "plus")
                .contentTransition(.symbolEffect(.replace))
        }
        .modifier(CompactLabelModifier(compact: compact))
        .chromeButton(circle: compact)
        .accessibilityLabel(helpText)
        .help(helpText)
    }

    private func labelTitle(on: Bool) -> LocalizedStringKey {
        switch mark {
        case .follow: on ? "Subscribed" : "Subscribe"
        case .save: on ? "Saved" : "Save"
        }
    }

    private func helpTitle(on: Bool) -> LocalizedStringKey {
        switch mark {
        case .follow: on ? "Unsubscribe" : "Subscribe"
        case .save: on ? "Remove from Library" : "Save to Library"
        }
    }
}

private struct CompactLabelModifier: ViewModifier {
    let compact: Bool

    @ViewBuilder
    func body(content: Content) -> some View {
        if compact {
            content.labelStyle(.iconOnly)
        } else {
            content.labelStyle(.titleAndIcon)
        }
    }
}

/// The same marks as menu items, for a tile's or a page's menu.
struct CatalogMarkItems: View {
    private var marks: CatalogMarks { .shared }
    let actions: Kopuz_V1_CatalogActions

    var body: some View {
        if marks.offers(.follow, actions) {
            let on = marks.isOn(.follow, actions)
            Button(on ? "Unsubscribe" : "Subscribe", systemImage: on ? "person.badge.minus" : "person.badge.plus") {
                marks.toggle(.follow, actions)
            }
        }
        if marks.offers(.save, actions) {
            let on = marks.isOn(.save, actions)
            Button(on ? "Remove from Library" : "Save to Library", systemImage: on ? "minus.circle" : "plus.circle") {
                marks.toggle(.save, actions)
            }
        }
    }
}

/// Keep a page's songs offline, and let go of the ones already kept, where the source downloads.
struct DownloadItems: View {
    private var daemon: Daemon { .shared }
    let tracks: [Track]
    let title: LocalizedStringKey

    var body: some View {
        if daemon.capabilities.downloads {
            let missing = tracks.filter { !$0.offline }.map(\.key)
            let kept = tracks.filter(\.offline).map(\.key)
            if !missing.isEmpty {
                Button(title, systemImage: "arrow.down.circle") { daemon.download(missing) }
            }
            if !kept.isEmpty {
                Button("Remove Download", systemImage: "arrow.down.circle.dotted") {
                    Task {
                        for key in kept {
                            guard await daemon.perform({ try await $0.removeDownload(.with { $0.key = key }) }) != nil else { return }
                        }
                        daemon.raise(Notice(level: .info, text: String(localized: "Removed \(counted(kept.count, "download"))")))
                    }
                }
            }
        }
    }
}

extension Daemon {
    func copyLink(_ url: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(url, forType: .string)
        raise(Notice(level: .info, text: String(localized: "Link Copied")))
    }

    func copyAlbumLink(_ id: String, firstSong: String?) {
        Task {
            if let page = await perform({ try await $0.getAlbumWebUrl(.with { $0.id = id }) }), page.hasURL {
                copyLink(page.url)
            } else if let firstSong,
                      let page = await perform({ try await $0.getTrackWebUrl(.with { $0.key = firstSong }) }),
                      page.hasURL {
                copyLink(page.url)
            } else {
                raise(Notice(level: .error, text: String(localized: "This album has no page to share")))
            }
        }
    }
}

/// Loading, failed and empty states shared by every page.
struct Loadable<Value, Content: View>: View {
    let value: Value?
    let error: String?
    var isEmpty: (Value) -> Bool = { _ in false }
    var empty: (title: LocalizedStringKey, symbol: String) = ("Nothing Here", "music.note")
    var emptyDescription: LocalizedStringKey?
    var retry: (() -> Void)?
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        if let value {
            if isEmpty(value) {
                ContentUnavailableView {
                    Label(empty.title, systemImage: empty.symbol)
                } description: {
                    if let emptyDescription { Text(emptyDescription) }
                }
                .modifier(FillsVisibleArea())
            } else {
                content(value)
            }
        } else if let error {
            ContentUnavailableView {
                Label("Couldn't Load", systemImage: "exclamationmark.triangle")
            } description: {
                Text(error)
            } actions: {
                if let retry { Button("Try Again", action: retry) }
            }
            .modifier(FillsVisibleArea())
        } else {
            ProgressView()
                .controlSize(.regular)
                .modifier(FillsVisibleArea())
        }
    }
}

private struct FillsVisibleArea: ViewModifier {
    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .frame(minHeight: 360)
    }
}

/// Read every page of a paged call, `size` rows at a time.
@MainActor
func readAll<Item>(
    size: UInt32 = 500,
    _ fetch: (Kopuz_V1_Page) async throws -> (items: [Item], total: UInt32)
) async throws -> [Item] {
    var items: [Item] = []
    var offset: UInt32 = 0
    while true {
        let page = try await fetch(.with {
            $0.offset = offset
            $0.limit = size
        })
        items += page.items
        offset += UInt32(page.items.count)
        if page.items.isEmpty || offset >= page.total { return items }
    }
}

/// "1 song", "12 songs". Cached, as formatting shows up in scrolling.
func counted(_ count: some BinaryInteger, _ noun: String) -> String {
    let n = Int(count)
    let key = "\(Strings.selected)|\(n)|\(noun)"
    if let phrase = countedPhrases.withLock({ $0[key] }) { return phrase }
    let phrase = String(AttributedString(localized: "^[\(n) \(noun)](inflect: true)").characters)
    countedPhrases.withLock { store in
        if store.count >= 2048 { store.removeAll(keepingCapacity: true) }
        store[key] = phrase
    }
    return phrase
}

private let countedPhrases = Mutex<[String: String]>([:])

extension View {
    func extendedBehindChrome() -> some View {
        ignoresSafeArea(.container, edges: [.top, .horizontal])
    }
}

/// Whether a page is being scrolled, momentum included.
@MainActor
enum ScrollActivity {
    private static let activeWindow: TimeInterval = 0.12
    private static let defaultOwner = NSObject()
    private static var last: TimeInterval = 0
    private static var monitor: Any?
    private static var idleScheduled = false
    private static var idleListeners: [ObjectIdentifier: () -> Void] = [:]

    static func start() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            last = event.timestamp
            if !idleListeners.isEmpty && !idleScheduled { scheduleIdle(after: 0.14) }
            return event
        }
    }

    static var active: Bool { ProcessInfo.processInfo.systemUptime - last < activeWindow }

    static func whenIdle(for owner: AnyObject, _ action: @escaping () -> Void) {
        idleListeners[ObjectIdentifier(owner)] = action
        if !idleScheduled { scheduleIdle(after: 0.14) }
    }

    static func whenIdle(_ action: @escaping () -> Void) {
        whenIdle(for: defaultOwner, action)
    }

    private static func scheduleIdle(after delay: TimeInterval) {
        idleScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
            MainActor.assumeIsolated {
                let elapsed = ProcessInfo.processInfo.systemUptime - last
                if elapsed < activeWindow {
                    scheduleIdle(after: max(0.02, 0.14 - elapsed))
                    return
                }
                idleScheduled = false
                let callbacks = idleListeners
                idleListeners.removeAll(keepingCapacity: true)
                for callback in callbacks.values { callback() }
            }
        }
    }
}

extension View {
    /// A tooltip added only under the pointer, as building one for every row slows scrolling.
    func hoverHelp(_ text: String, _ hovering: Bool) -> some View {
        background { if hovering { Color.clear.help(text) } }
    }

    /// `hoverHelp` that also clears the hover when a lazy container removes the view.
    func tileHelp(_ text: String, _ hovering: Binding<Bool>) -> some View {
        background {
            if hovering.wrappedValue {
                Color.clear.help(text).onDisappear { hovering.wrappedValue = false }
            }
        }
    }

    /// Hover that ignores rows sliding under a still pointer.
    func scrollQuietHover(_ hovering: Binding<Bool>, animation: Animation? = nil) -> some View {
        onContinuousHover { phase in
            switch phase {
            case .active:
                guard !hovering.wrappedValue, !ScrollActivity.active else { return }
                withAnimation(animation) { hovering.wrappedValue = true }
            case .ended:
                guard hovering.wrappedValue else { return }
                withAnimation(animation) { hovering.wrappedValue = false }
            }
        }
    }
}
