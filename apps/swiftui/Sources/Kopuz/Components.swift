import AppKit
import KopuzProto
import SwiftUI
import Synchronization

/// A list of tracks as rows: cover or number, title and artist, album, favorite and length.
/// Double-click or Return plays from the row; the context menu queues, favorites and navigates.
struct TrackRows: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let tracks: [Track]
    var playlistID: String?
    @State private var queuedRow: Int?

    private struct QueueKey: Equatable {
        let playlist: String
        let revision: UInt64
        let index: UInt32?
        let epoch: Int
        let context: Kopuz_V1_QueueContext?
        let keys: [String]
    }

    private var queueKey: QueueKey? {
        playlistID.map {
            QueueKey(playlist: $0, revision: daemon.queueRevision, index: daemon.queueIndex,
                     epoch: daemon.queueEpoch, context: daemon.context, keys: tracks.map(\.key))
        }
    }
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

    var body: some View {
        LazyVStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                TrackRow(
                    track: track,
                    index: index,
                    inPlayingList: playlistID == nil || queuedRow == index,
                    numbered: numbered,
                    showsAlbum: showsAlbum,
                    separator: separators && index < tracks.count - 1,
                    edits: edits(index),
                    oneClick: oneClick
                ) {
                    play(index)
                }
            }
        }
        .task(id: queueKey) {
            guard let playlistID else { return }
            queuedRow = nil
            let context = Kopuz_V1_QueueContext.playlist(playlistID)
            guard daemon.context == context,
                  let queue = try? await daemon.api?.getQueueSnapshot(.init()),
                  !Task.isCancelled, queue.matches(context, tracks: tracks) else { return }
            queuedRow = queue.physicalIndex
        }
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

struct TrackRow: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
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
    var play: () -> Void
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    @Environment(\.themeColors) private var colors
    private var current: Bool { inPlayingList && daemon.track?.key == track.key }
    private var favorite: Bool { daemon.isFavorite(track.key) }
    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
    /// The number column and the cover share one width so both kinds of list line up.
    private static let leadingWidth: CGFloat = 36

    var body: some View {
        HStack(spacing: 12) {
            leading
                .frame(width: Self.leadingWidth, height: Self.leadingWidth)
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .foregroundStyle(current ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                    .lineLimit(1)
                Text(track.artist)
                    .font(.callout)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if showsAlbum {
                Text(track.album)
                    .font(.callout)
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            // The button only under the pointer, as with the menu: a plain heart is all the other
            // rows need, and a button with its tooltip in each stalls the scroll.
            Group {
                if hovering {
                    FavoriteButton(key: track.key, favorite: favorite)
                } else if favorite {
                    Image(systemName: "heart.fill").foregroundStyle(colors["highlight"] ?? .pink)
                }
            }
            .frame(minWidth: 22, minHeight: 22)
            Text(track.durationText)
                .font(.callout.monospacedDigit())
                .foregroundStyle(colors["text-muted"] ?? .secondary)
                .frame(minWidth: 40, alignment: .trailing)
            // Built only under the pointer: a Menu is an AppKit popup button holding the whole
            // TrackMenu, and making one for every row that scrolls in stalls the scroll.
            Group {
                if hovering {
                    Menu {
                        TrackMenu(track: track, play: play, edits: edits, catalog: catalog)
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                            .frame(width: 22, height: 22)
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
            .frame(width: 22, height: 22)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(hovering ? colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
        }
        .overlay(alignment: .bottom) {
            if separator && !hovering {
                Rectangle()
                    .fill(colors["surface"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.separator))
                    .frame(height: 0.5)
                    .padding(.leading, 10 + Self.leadingWidth + 12)
                    .padding(.trailing, 10)
            }
        }
        .contentShape(.rect)
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .onTapGesture(count: oneClick ? 1 : 2, perform: play)
        .draggable(track.key)
        .contextMenu {
            TrackMenu(track: track, play: play, edits: edits, catalog: catalog)
            if track.hasArtwork {
                PictureItems(ref: track.artwork, name: "\(track.artist) - \(track.title)")
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAction { play() }
        .accessibilityAction(named: "Play", play)
        .accessibilityAction(named: favorite ? "Remove from Favorites" : "Add to Favorites") {
            daemon.setFavorite(track.key, !favorite)
        }
    }

    private var playingNow: Bool { current && daemon.playing }
    private var loading: Bool { Playback.shared.state(of: .track(track.key)) == .loading }

    /// Bars while this song plays, still bars while it is paused, a play or pause button on hover,
    /// and a spinner from the click until the song starts.
    @ViewBuilder
    private func indicator(onCover: Bool) -> some View {
        if loading {
            PlayGlyph(state: .loading)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(onCover ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
        } else if hovering {
            Button {
                if current { daemon.toggle() } else { play() }
            } label: {
                Image(systemName: playingNow ? "pause.fill" : "play.fill")
                    .font(.system(size: onCover ? 14 : 13))
                    .foregroundStyle(onCover ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                    .frame(width: Self.leadingWidth, height: Self.leadingWidth)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help(playingNow ? "Pause" : "Play")
        } else if current {
            Image(systemName: "waveform")
                .font(.system(size: 13, weight: .semibold))
                .symbolEffect(.variableColor.iterative.dimInactiveLayers.nonReversing, isActive: playingNow && !reduceMotion)
                .foregroundStyle(onCover ? AnyShapeStyle(.white) : AnyShapeStyle(.tint))
        }
    }

    @ViewBuilder
    private var leading: some View {
        if numbered {
            if hovering || current || loading {
                indicator(onCover: false)
            } else {
                Text(track.hasTrackNumber ? "\(track.trackNumber)" : "\(index + 1)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
        } else {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .overlay {
                    if hovering || current || loading {
                        Color.black.opacity(0.35)
                    }
                }
                .cover(Self.leadingWidth, radius: 5)
                .overlay { indicator(onCover: true) }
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
                .foregroundStyle(favorite ? AnyShapeStyle(colors["highlight"] ?? .pink) : AnyShapeStyle(.secondary))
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

/// Tracks which tile in a horizontal shelf is under the pointer using a single hover observer on
/// the shelf instead of one tracking area and HoverResponder per tile.
@MainActor @Observable
final class ShelfHover {
    private(set) var index: Int?
    @ObservationIgnored private var pending: (x: CGFloat, stride: CGFloat, tileWidth: CGFloat, count: Int)?

    static func hitIndex(x: CGFloat, stride: CGFloat, tileWidth: CGFloat, count: Int) -> Int? {
        guard x >= 0, stride > 0 else { return nil }
        let i = Int(x / stride)
        return i >= 0 && i < count && (x - CGFloat(i) * stride) <= tileWidth ? i : nil
    }

    func update(x: CGFloat, stride: CGFloat, tileWidth: CGFloat, count: Int) {
        if ScrollActivity.active {
            if index != nil { index = nil }
            pending = (x, stride, tileWidth, count)
            ScrollActivity.whenIdle { [weak self] in self?.flushPending() }
            return
        }
        pending = nil
        let next = Self.hitIndex(x: x, stride: stride, tileWidth: tileWidth, count: count)
        if index != next { index = next }
    }

    func end() {
        pending = nil
        if index != nil { index = nil }
    }

    private func flushPending() {
        guard let pending, !ScrollActivity.active else { return }
        self.pending = nil
        let next = Self.hitIndex(x: pending.x, stride: pending.stride, tileWidth: pending.tileWidth, count: pending.count)
        if index != next { index = next }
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
    /// The tile's width where the caller fixes it, so its cover needs no measuring.
    var width: CGFloat?
    /// Shared hover tracker from an enclosing horizontal shelf, avoiding per-tile hover, tap, and
    /// context-menu responders.
    var shelfHover: ShelfHover?
    var shelfIndex: Int?
    /// Items for the hover "more" button and the context menu.
    var menu: AnyView?
    /// Lazy menu builder used by shelf tiles so menus are never boxed while scrolling past.
    var lazyMenu: (() -> AnyView)?

    @Environment(\.themeColors) private var colors

    var body: some View {
        // One view, not a group: a lazy grid opens each tile it passes to count what is in it
        // unless the tile's root is known to be a single view.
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
                menu: menu ?? lazyMenu?(),
                card: card
            )
        }
    }

    /// Lightweight shelf tile: hover, tap, and context menu live once on the enclosing shelf,
    /// leaving zero gesture/hover/menu responders or preference keys per tile during scroll.
    private func shelfBody(hover: ShelfHover, index: Int) -> some View {
        card
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { open() }
            .overlay(alignment: .top) {
                TileShelfControls(
                    hover: hover,
                    index: index,
                    title: title,
                    round: round,
                    width: width,
                    target: target,
                    play: play,
                    menu: menu,
                    lazyMenu: lazyMenu
                )
            }
            .frame(width: width)
    }

    private var card: some View {
        VStack(alignment: round ? .center : .leading, spacing: 2) {
            Artwork(ref: artwork, symbol: symbol, size: width)
                .cover(width, radius: round ? 1000 : 8)
                .padding(.bottom, 6)
            Text(title)
                .font(.system(size: 13))
                .foregroundStyle(colors["text"] ?? .primary)
                .lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle)
                    .font(.system(size: 13))
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
            }
        }
        .multilineTextAlignment(round ? .center : .leading)
        .accessibilityElement(children: .combine)
    }
}

/// Hover overlay + controls for a tile inside a horizontal shelf. Isolated in its own view so
/// neither playback updates nor pointer motion rebuild `Tile` or `Artwork`.
private struct TileShelfControls: View {
    let hover: ShelfHover
    let index: Int
    let title: String
    let round: Bool
    let width: CGFloat?
    let target: PlayTarget?
    let play: (() -> Void)?
    let menu: AnyView?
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
                menu: hovering ? (menu ?? lazyMenu?()) : nil
            )
        }
    }
}

/// Grid/standalone tile that manages its own hover state when not inside a horizontal shelf.
private struct TileStandalone<Card: View>: View {
    let title: String
    let artwork: Kopuz_V1_ArtworkRef?
    let round: Bool
    let target: PlayTarget?
    let play: (() -> Void)?
    let open: () -> Void
    let width: CGFloat?
    let menu: AnyView?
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
                    menu: menu
                )
            }
            .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
            .modifier(TileMenu(menu: menu, artwork: artwork, name: title))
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
    let menu: AnyView?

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
                menu: menu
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
    let menu: AnyView?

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
            .overlay(alignment: .bottomLeading) {
                if !round, let play {
                    Button {
                        if let target { Playback.shared.press(target, start: play) } else { play() }
                    } label: {
                        CoverGlyph { PlayGlyph(state: state) }
                    }
                    .buttonStyle(CoverGlyphStyle())
                    .help(state.help)
                    .accessibilityLabel(state.help)
                    .padding(8)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if !round, let menu, hovering {
                    Menu { menu } label: { CoverGlyph { Image(systemName: "ellipsis") } }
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
    var menu: AnyView?
    /// The song key a drag carries, for a card that stands for one song.
    var drag: String?
    @State private var hovering = false
    @Environment(\.themeColors) private var colors
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
    private static let glyph: CGFloat = 30

    var body: some View {
        let state = Playback.shared.state(of: target)
        let current = state == .playing || state == .paused
        Button(action: open) {
            HStack(spacing: 12) {
                Artwork(ref: artwork, symbol: symbol)
                    .cover(coverSize, radius: 5)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(current ? colors["accent-soft"] ?? .accentColor : colors["text"] ?? .primary)
                    if !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(size: 12))
                            .foregroundStyle(colors["text-muted"] ?? .secondary)
                    }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                // Room for the play button, so the title does not reflow when it appears.
                Color.clear.frame(width: Self.glyph, height: Self.glyph)
            }
            .padding(4)
            .padding(.trailing, 6)
            .background {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(hovering ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.quaternary.opacity(0.5)))
            }
            .contentShape(.rect(cornerRadius: 10, style: .continuous))
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(TilePressStyle())
        .overlay(alignment: .trailing) {
            if hovering || state == .loading || state == .playing {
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
        .modifier(TileMenu(menu: menu, artwork: artwork, name: title))
        .modifier(SongDrag(key: drag))
        .accessibilityAction(named: "Play") { Playback.shared.press(target, start: play) }
        .tileHelp(title, $hovering)
    }
}

private struct SongDrag: ViewModifier {
    let key: String?

    func body(content: Content) -> some View {
        if let key {
            content.draggable(key)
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

    init(title: LocalizedStringKey, seeAll: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing) {
        self.init(title: Text(title), seeAll: seeAll, trailing: trailing)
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
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            trailing
            if let seeAll {
                Button(action: seeAll) {
                    HStack(spacing: 3) {
                        Text("See All")
                        Image(systemName: "chevron.forward")
                            .font(.system(size: 10, weight: .semibold))
                    }
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
    }
}

extension SectionHeader where Trailing == EmptyView {
    init(title: LocalizedStringKey, seeAll: (() -> Void)? = nil) {
        self.init(title: title, seeAll: seeAll) { EmptyView() }
    }

    init(title: Text, seeAll: (() -> Void)? = nil) {
        self.init(title: title, seeAll: seeAll) { EmptyView() }
    }
}

/// A white glyph on a dark translucent disc, legible over any cover.
private struct CoverGlyph<Glyph: View>: View {
    @ViewBuilder var glyph: Glyph

    var body: some View {
        glyph
            .font(.system(size: 13, weight: .bold))
            .foregroundStyle(.primary)
            .frame(width: 30, height: 30)
            .glassCircle()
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
    let menu: AnyView?
    var artwork: Kopuz_V1_ArtworkRef?
    var name = ""

    func body(content: Content) -> some View {
        content.contextMenu {
            if let menu { menu }
            if let artwork { PictureItems(ref: artwork, name: name) }
        }
    }
}

extension View {
    /// Let a horizontal scroll view run on under the floating sidebar and inspector, the way
    /// Music's shelves slide beneath the glass, while at rest its content starts `margin` inside
    /// the column. Apply it to the ScrollView itself; it sets the horizontal content margins.
    /// The scroll view stays inside the column and only stops clipping: extending it into the
    /// side safe areas makes the page as wide as the window, and opening the inspector then
    /// pushes the split view past the window's edges.
    func shelfOverflow(margin: CGFloat = 28) -> some View {
        modifier(ShelfMargins(margin: margin))
    }
}

private struct ShelfMargins: ViewModifier {
    @Environment(\.windowIsFullScreen) private var fullScreen
    let margin: CGFloat

    func body(content: Content) -> some View {
        // In full screen the gutter belongs outside the scroll view, even halfway through a row.
        content.contentMargins(.horizontal, fullScreen ? 0 : margin, for: .scrollContent)
            .scrollClipDisabled(overflow)
            .padding(.horizontal, fullScreen ? margin : 0)
            .onAppear { ShelfSwipes.start() }
    }

    private var overflow: Bool {
        if #available(macOS 26.0, *) { return !fullScreen }
        return false
    }
}

/// A titled, horizontally scrolling row of content, the way Music lays out its shelves. The
/// header carries the paging arrows while the row overflows, and a "See All" link.
struct Shelf<Content: View>: View {
    let title: LocalizedStringKey
    var tileWidth: CGFloat = 170
    /// Opens the shelf's full page from the header's "See All" link.
    var seeAll: (() -> Void)?
    /// When set, the shelf owns hover, tap, and context menu handling via one observer instead of
    /// one per tile.
    var hover: ShelfHover?
    var itemCount = 0
    var onTap: ((Int) -> Void)?
    var contextMenu: ((Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String))?
    @ViewBuilder var content: Content
    @State private var position = ScrollPosition(edge: .leading)
    @State private var scroll = ShelfScroll()
    @Environment(\.windowIsFullScreen) private var fullScreen

    private static var margin: CGFloat { 28 }

    var body: some View {
        let spacing: CGFloat = fullScreen ? shelfSpacing(width: scroll.visible, tile: tileWidth) : 18
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: title, seeAll: seeAll) {
                ShelfPager(scroll: scroll, position: $position)
            }
            .padding(.horizontal, Self.margin)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: spacing) {
                    content
                }
                .scrollTargetLayout()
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
            .scrollTargetBehavior(.viewAligned(limitBehavior: .never))
            .onScrollGeometryChange(for: ShelfScroll.Extent.self) { ShelfScroll.Extent($0) } action: { _, extent in
                scroll.update(extent)
            }
            .shelfOverflow()
        }
    }
}

/// Attaches a single hover observer, tap handler, and context menu to a shelf's horizontal stack.
struct ShelfInteraction: ViewModifier {
    let hover: ShelfHover?
    let stride: CGFloat
    let tileWidth: CGFloat
    let count: Int
    var onTap: ((Int) -> Void)?
    var contextMenu: ((Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String))?

    @ViewBuilder
    func body(content: Content) -> some View {
        if let hover {
            content
                .contentShape(.rect)
                .onTapGesture(coordinateSpace: .local) { point in
                    if let onTap, let index = ShelfHover.hitIndex(x: point.x, stride: stride, tileWidth: tileWidth, count: count) {
                        onTap(index)
                    }
                }
                .onContinuousHover { phase in
                    switch phase {
                    case .active(let point):
                        hover.update(x: point.x, stride: stride, tileWidth: tileWidth, count: count)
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

/// Isolated view so only the context menu updates when the pointer moves between shelf tiles.
private struct ShelfContextMenu: View {
    let hover: ShelfHover
    let count: Int
    let build: (Int) -> (menu: AnyView?, artwork: Kopuz_V1_ArtworkRef?, name: String)

    var body: some View {
        if let index = hover.index, index >= 0, index < count {
            let entry = build(index)
            if let menu = entry.menu { menu }
            if let artwork = entry.artwork { PictureItems(ref: artwork, name: entry.name) }
        }
    }
}

/// Where a shelf has scrolled to. Its tiles do not depend on it, so only the pager redraws, and
/// only when an arrow turns on or off.
@MainActor @Observable
private final class ShelfScroll {
    /// The sideways part of the scroll geometry, which stays equal while the page scrolls past.
    nonisolated struct Extent: Equatable {
        var visible: CGFloat = 0
        var content: CGFloat = 0
        var leading: CGFloat = 0
        var trailing: CGFloat = 0
        /// Counted from the resting position, so 0 is the first tile at the page margin.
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

    private(set) var visible: CGFloat = 0
    private(set) var overflows = false
    private(set) var back = false
    private(set) var forward = false
    @ObservationIgnored private(set) var extent = Extent()

    func update(_ next: Extent) {
        extent = next
        if visible != next.visible { visible = next.visible }
        if overflows != (next.maxOffset > 1) { overflows.toggle() }
        if back != (next.offset > 1) { back.toggle() }
        if forward != (next.offset < next.maxOffset - 1) { forward.toggle() }
    }
}

private struct ShelfPager: View {
    let scroll: ShelfScroll
    @Binding var position: ScrollPosition
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        // The room is kept even without arrows: they appear once the row is measured, and a
        // header growing then would lay out the whole page again.
        Color.clear.frame(width: 46, height: 22).overlay {
            if scroll.overflows {
                HStack(spacing: 2) {
                    pageButton("chevron.backward", label: "Previous Page", enabled: scroll.back) { page(by: -1) }
                    pageButton("chevron.forward", label: "Next Page", enabled: scroll.forward) { page(by: 1) }
                }
            }
        }
    }

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    private func pageButton(_ symbol: String, label: LocalizedStringKey, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.secondary)
                .frame(width: 22, height: 22)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.4)
        .help(label)
        .accessibilityLabel(label)
    }

    private func page(by direction: CGFloat) {
        let extent = scroll.extent
        let step = max(120, extent.visible - extent.leading - extent.trailing)
        let target = min(extent.maxOffset, max(0, extent.offset + direction * step))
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
                .font(.system(size: 24, weight: .bold))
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

struct ActionButtonStyle: ButtonStyle {
    static let height: CGFloat = 32
    static let spacing: CGFloat = 10
    var prominent = false
    /// An icon-only button: a circle of the row's height.
    var circle = false

    func makeBody(configuration: Configuration) -> some View {
        ActionButtonBody(configuration: configuration, prominent: prominent, circle: circle)
    }
}

private struct ActionButtonBody: View {
    @Environment(\.playerAccent) private var accent

    private var labelColor: Color {
        if #available(macOS 26.0, *) { return accent ?? .accentColor }
        guard let accent else { return .white }
        return ThemeColors.scheme(accent) == .light ? .black : .white
    }

    let configuration: ButtonStyleConfiguration
    let prominent: Bool
    let circle: Bool
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        configuration.label
            .labelStyle(ActionLabelStyle(iconOnly: circle))
            .font(.system(size: 13, weight: .semibold))
            .foregroundStyle(prominent ? AnyShapeStyle(labelColor) : AnyShapeStyle(.primary))
            .padding(.horizontal, circle ? 0 : 16)
            .frame(width: circle ? ActionButtonStyle.height : nil, height: ActionButtonStyle.height)
            .modifier(ActionButtonBacking(prominent: prominent))
            .brightness(prominent && hovering && enabled && !configuration.isPressed ? 0.06 : 0)
            .contentShape(.capsule)
            .opacity(enabled ? (configuration.isPressed ? 0.75 : 1) : 0.4)
            .scrollQuietHover($hovering)
    }
}

private struct ActionLabelStyle: LabelStyle {
    let iconOnly: Bool

    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) {
            configuration.icon
            if !iconOnly { configuration.title }
        }
    }
}

private struct ActionButtonBacking: ViewModifier {
    @Environment(\.playerAccent) private var accent
    let prominent: Bool

    func body(content: Content) -> some View {
        if #available(macOS 26.0, *) {
            content.modifier(ThemedGlass(glass: .regular.interactive(), shape: .capsule))
        } else if prominent {
            content.background(accent ?? Color.accentColor, in: .capsule)
        } else {
            content.background(.quaternary, in: .capsule)
        }
    }
}

/// The trailing circle of a page's action row, holding the actions used less than the buttons.
struct MoreActionsMenu<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        Menu(content: content) {
            Image(systemName: "ellipsis")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.primary)
                .frame(width: ActionButtonStyle.height, height: ActionButtonStyle.height)
                .modifier(ActionButtonBacking(prominent: false))
                .contentShape(.circle)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("More")
        .accessibilityLabel("More")
    }
}

/// Subscribed artists and saved albums and playlists as this session changed them, over what the
/// listings said, so a page and a menu showing the same item agree until the source is read again.
/// Refs belong to the source that issued them, so each mark is kept under that source.
@MainActor @Observable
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

    /// Whether the source lets `actions`' item take `mark`.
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

    /// Show the mark at once, and put it back with the daemon's notice when the source refuses.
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

/// The song a sonic path starts from, held between "Start Sonic Path Here" and "Sonic Path to Here".
@MainActor @Observable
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

    private func button(on: Bool, compact: Bool) -> some View {
        Button { marks.toggle(mark, actions) } label: {
            Label(title, systemImage: on ? "checkmark" : "plus")
                .contentTransition(.symbolEffect(.replace))
        }
        .buttonStyle(ActionButtonStyle(circle: compact))
        .accessibilityLabel(help)
        .help(help)
    }

    private var title: LocalizedStringKey {
        let on = marks.isOn(mark, actions)
        return switch mark {
        case .follow: on ? "Subscribed" : "Subscribe"
        case .save: on ? "Saved" : "Save"
        }
    }

    private var help: LocalizedStringKey {
        let on = marks.isOn(mark, actions)
        return switch mark {
        case .follow: on ? "Unsubscribe" : "Subscribe"
        case .save: on ? "Remove from Library" : "Save to Library"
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

    /// Copy the source's page for a library album, or for its first song when the album has none.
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

/// Fill what is left of the page around a state. A scroll view gives no height to fill, so the
/// minimum keeps the state near the middle of the visible area above the player bar. Measuring
/// the container instead (`containerRelativeFrame`) crashes AppKit layout around the Songs table.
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

/// "1 song", "12 songs": the count with its noun inflected for the user's language.
/// Inflecting takes about a millisecond, which a grid of tiles pays on every redraw, so each
/// phrase is made once.
func counted(_ count: some BinaryInteger, _ noun: String) -> String {
    let n = Int(count)
    let key = "\(n) \(noun)"
    if let phrase = countedPhrases.withLock({ $0[key] }) { return phrase }
    let phrase = String(AttributedString(localized: "^[\(n) \(noun)](inflect: true)").characters)
    countedPhrases.withLock { $0[key] = phrase }
    return phrase
}

private let countedPhrases = Mutex<[String: String]>([:])

extension View {
    /// Let a header wash run under the toolbar and on under a floating sidebar and inspector. The
    /// wash itself is drawn into those safe areas, so the strip above the sidebar shows the same
    /// colours as the page rather than a mirrored copy.
    func extendedBehindChrome() -> some View {
        ignoresSafeArea(.container, edges: [.top, .horizontal])
    }
}

/// Whether the pointer is over a page that is scrolling, judged by how recently a scroll-wheel or
/// trackpad event arrived. Momentum scrolling keeps sending events, so this holds until it stops.
@MainActor
enum ScrollActivity {
    private static var last: TimeInterval = 0
    private static var monitor: Any?
    private static var idleWork: DispatchWorkItem?
    private static var onIdle: (() -> Void)?

    static func start() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            last = event.timestamp
            if onIdle != nil { scheduleIdle() }
            return event
        }
    }

    static var active: Bool { ProcessInfo.processInfo.systemUptime - last < 0.12 }

    static func whenIdle(_ action: @escaping () -> Void) {
        onIdle = action
        scheduleIdle()
    }

    private static func scheduleIdle() {
        idleWork?.cancel()
        let work = DispatchWorkItem {
            MainActor.assumeIsolated {
                guard !active else {
                    scheduleIdle()
                    return
                }
                let action = onIdle
                onIdle = nil
                action?()
            }
        }
        idleWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.14, execute: work)
    }
}

/// AppKit picks a nested scroll view's axis from the first event of a trackpad swipe, which
/// carries almost no movement and can be level or lean vertical: over a shelf that hands a
/// sideways swipe to the page, which then scrolls vertically. A swipe that starts over a
/// sideways-only scroll view inside another one holds its first event back until the fingers
/// have moved a few points, then sends it on carrying that movement, so the axis follows it.
@MainActor
enum ShelfSwipes {
    private static var monitor: Any?
    private static var held: CGEvent?
    private static var moved = CGVector.zero
    private static let decisive: CGFloat = 4

    static func start() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            filter(event)
        }
    }

    private static func filter(_ event: NSEvent) -> NSEvent? {
        if event.phase == .began {
            held = nil
            guard event.hasPreciseScrollingDeltas, !isDecisive(event.scrollingDeltaX, event.scrollingDeltaY),
                  overSideways(event), let copy = event.cgEvent?.copy() else { return event }
            held = copy
            moved = CGVector(dx: event.scrollingDeltaX, dy: event.scrollingDeltaY)
            return nil
        }
        guard let began = held else { return event }
        guard event.phase == .changed else {
            held = nil
            return event
        }
        moved.dx += event.scrollingDeltaX
        moved.dy += event.scrollingDeltaY
        guard isDecisive(moved.dx, moved.dy) else { return nil }
        held = nil
        began.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1, value: moved.dy)
        began.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: moved.dx)
        began.setIntegerValueField(.scrollWheelEventPointDeltaAxis1, value: Int64(moved.dy.rounded()))
        began.setIntegerValueField(.scrollWheelEventPointDeltaAxis2, value: Int64(moved.dx.rounded()))
        return NSEvent(cgEvent: began) ?? event
    }

    /// Far enough, and leaning one way; a swipe that stays diagonal goes on once it is far enough
    /// that holding it back would show.
    private static func isDecisive(_ dx: CGFloat, _ dy: CGFloat) -> Bool {
        let far = max(abs(dx), abs(dy))
        return far >= decisive * 3 || (far >= decisive && abs(abs(dx) - abs(dy)) >= decisive / 2)
    }

    private static func overSideways(_ event: NSEvent) -> Bool {
        var hit = event.window?.contentView?.superview?.hitTest(event.locationInWindow)
        while let view = hit, !(view is NSScrollView) { hit = view.superview }
        guard let scroll = hit as? NSScrollView, scroll.enclosingScrollView != nil,
              let document = scroll.documentView else { return false }
        let visible = scroll.contentView.bounds.size
        return document.frame.width > visible.width && document.frame.height <= visible.height + 1
    }
}

extension View {
    /// A tooltip that exists only under the pointer. `help` backs its view with an AppKit one of
    /// its own, and one per row or tile is most of what a list costs to scroll.
    func hoverHelp(_ text: String, _ hovering: Bool) -> some View {
        background { if hovering { Color.clear.help(text) } }
    }

    /// `hoverHelp` that also clears the hover when a lazy stack drops the tile under the pointer.
    func tileHelp(_ text: String, _ hovering: Binding<Bool>) -> some View {
        background {
            if hovering.wrappedValue {
                Color.clear.help(text).onDisappear { hovering.wrappedValue = false }
            }
        }
    }
}

extension View {
    /// Hover for views inside a scrolling page. Content sliding under a still pointer does not
    /// light up: on a fast scroll that would restyle, rebuild and animate every row it crosses on
    /// each frame. Leaving always clears, and the first pointer move after the scroll lights the
    /// view under it.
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
