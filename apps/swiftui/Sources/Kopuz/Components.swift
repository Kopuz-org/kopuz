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
    var positions: [Int]?
    var offset = 0
    @Environment(\.trackPicking) private var picking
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
    var remove: ((IndexSet) -> Void)?
    /// Set inside a playlist the source reorders: move the song at the first index to the second.
    var move: ((Int, Int) -> Void)?
    /// Offer deleting the songs' files, where the page's source deletes from disk.
    var deletable = false
    var oneClick = false
    var play: (Int) -> Void

    var body: some View {
        let numbers = numbered || !Preferences.shared.config.showRowImages
        LazyVStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                let position = positions?[index] ?? offset + index
                TrackRow(
                    track: track,
                    index: index,
                    inPlayingList: playlistID == nil || queuedRow == index,
                    numbered: numbers,
                    showsAlbum: showsAlbum,
                    separator: separators && index < tracks.count - 1,
                    edits: edits(index),
                    picking: picking,
                    position: position,
                    playlistID: playlistID,
                    move: move,
                    oneClick: oneClick
                ) {
                    play(index)
                }
                .id(position)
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
            remove: remove.map { remove in { remove(IndexSet(integer: index)) } },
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
    var picking: TrackPicking?
    var position = 0
    var playlistID: String?
    var move: ((Int, Int) -> Void)?
    private var selected: Bool { picking?.selection.picked.contains(position) == true }

    private var drag: SongDragPayload {
        SongDragPayload(keys: selected ? picking?.selected.map(\.key) ?? [] : [track.key],
                        playlistID: playlistID, row: position)
    }

    @ViewBuilder private var actions: some View {
        if selected, let picking {
            let songs = picking.selected
            TrackMenu(tracks: songs, play: { daemon.play(tracks: songs) },
                      edits: RowEdits(remove: picking.remove, delete: edits.delete))
        } else {
            TrackMenu(track: track, play: play, edits: edits, catalog: catalog)
        }
    }

    /// The catalog item the row stands for, when a source's listing handed one.
    var catalog: CatalogItem?
    /// Play on one click, for a row that stands alone on a shelf rather than in a list to pick from.
    var oneClick = false
    var play: () -> Void
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    @Environment(\.themeColors) private var colors
    private var current: Bool { inPlayingList && daemon.track?.key == track.key }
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
            if track.offline {
                Image(systemName: "checkmark.circle.fill").font(.caption).foregroundStyle(.secondary)
                    .accessibilityLabel("Downloaded").help("Downloaded")
            }
            Group {
                if hovering || daemon.isFavorite(track.key) {
                    FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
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
                        actions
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
                }
            }
            .frame(width: 22, height: 22)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(selected ? AnyShapeStyle(Color.accentColor.opacity(0.18)) : hovering ? colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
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
        .overlay {
            if picking?.selection.cursor == position {
                RoundedRectangle(cornerRadius: 8).strokeBorder(.tint, lineWidth: 1.5)
            }
        }
        .onTapGesture(count: oneClick ? 1 : 2, perform: play)
        .simultaneousGesture(TapGesture().onEnded { picking?.click(position) })
        .draggable(drag) {
            let count = selected ? picking?.selected.count ?? 1 : 1
            Text(count > 1 ? "\(track.title) +\(count - 1)" : track.title)
                .lineLimit(1).padding(8).glassCapsule()
        }
        .modifier(PlaylistDrop(id: playlistID, index: position, move: move))
        .contextMenu { actions }
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: "Play", play)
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
        if let picking, !picking.selection.picked.isEmpty {
            Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                .foregroundStyle(.tint)
                .accessibilityLabel(selected ? "Selected" : "Not Selected")
        } else if numbered {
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
                .pictureMenu(track.hasArtwork ? track.artwork : nil, name: "\(track.artist) - \(track.title)") {
                    actions
                }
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

    var body: some View {
        Button {
            daemon.setFavorite(key, !favorite)
        } label: {
            Image(systemName: favorite ? "heart.fill" : "heart")
                .foregroundStyle(favorite ? AnyShapeStyle(colors["highlight"] ?? .pink) : AnyShapeStyle(.secondary))
                .contentTransition(.symbolEffect(.replace))
                .frame(minWidth: 22, minHeight: 22)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(favorite ? "Remove from Favorites" : "Add to Favorites")
        .disabled(key.isEmpty)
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
    /// What a click on the tile does. Given, the tile is a real button; left out, the caller's own
    /// tap gesture opens it.
    var open: (() -> Void)?
    /// Items for the hover "more" button and the context menu.
    var menu: AnyView?
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        Group {
            if let open {
                Button(action: open) { card }
                    .buttonStyle(TilePressStyle())
            } else {
                card
                    .accessibilityAddTraits(.isButton)
            }
        }
        .overlay(alignment: .top) { controls }
        .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
        .onDisappear { hovering = false }
        .modifier(TileMenu(menu: menu))
        .help(title)
    }

    @Environment(\.themeColors) private var colors

    private var card: some View {
        VStack(alignment: round ? .center : .leading, spacing: 2) {
            Artwork(ref: artwork, symbol: symbol)
                .overlay { Color.black.opacity(hovering ? 0.18 : 0) }
                .cover(radius: round ? 1000 : 8)
                .pictureMenu(artwork, name: title) { menu }
                .padding(.bottom, 6)
            Text(title)
                .font(.system(size: 13))
                .foregroundStyle(hovering && (round || symbol == "music.note.list") ? Color.accentColor : colors["text"] ?? .primary)
                .lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle)
                    .font(.system(size: 13))
                    .foregroundStyle(colors["text-muted"] ?? .secondary)
                    .lineLimit(1)
            }
        }
        .multilineTextAlignment(round ? .center : .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var playState: Playback.State {
        target.map { Playback.shared.state(of: $0) } ?? .idle
    }

    /// The round buttons Music floats over a hovered cover: play bottom left, more bottom right.
    /// The play button stays while its item starts or plays, so the cover shows what it is doing.
    @ViewBuilder
    private var controls: some View {
        let state = playState
        let active = state == .loading || state == .playing
        if hovering || active, !round, play != nil || menu != nil {
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .overlay(alignment: .bottomLeading) {
                    if let play {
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
                    if let menu, hovering {
                        Menu { menu } label: { CoverGlyph { Image(systemName: "ellipsis") } }
                            .menuStyle(.button)
                            .buttonStyle(.plain)
                            .menuIndicator(.hidden)
                            .fixedSize()
                            .help("More")
                            .padding(8)
                    }
                }
                .transition(.opacity)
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
                    .pictureMenu(artwork, name: title) { menu }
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
                .transition(.opacity)
            }
        }
        .scrollQuietHover($hovering, animation: reduceMotion ? nil : .snappy(duration: 0.16))
        .onDisappear { hovering = false }
        .modifier(TileMenu(menu: menu))
        .modifier(SongDrag(key: drag))
        .accessibilityAction(named: "Play") { Playback.shared.press(target, start: play) }
        .help(title)
    }
}

private struct SongDrag: ViewModifier {
    let key: String?

    func body(content: Content) -> some View {
        if let key {
            content.draggable(SongDragPayload(keys: [key]))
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

    func body(content: Content) -> some View {
        if let menu {
            content.contextMenu { menu }
        } else {
            content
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
    var refresh: (() -> Void)?
    @ViewBuilder var content: Content
    @State private var position = ScrollPosition(edge: .leading)
    @State private var metrics = Metrics()
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private struct Metrics: Equatable {
        var offset: CGFloat = 0
        var visible: CGFloat = 0
        var content: CGFloat = 0
        var leading: CGFloat = 0
        var trailing: CGFloat = 0
    }

    private static var margin: CGFloat { 28 }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: title, seeAll: seeAll) {
                if let refresh { Button("Refresh", action: refresh).buttonStyle(.link) }
                if maxOffset > 1 { pager }
            }
            .padding(.horizontal, Self.margin)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: fullScreen ? shelfSpacing(width: metrics.visible, tile: tileWidth) : 18) {
                    content
                }
                .scrollTargetLayout()
                .padding(.bottom, 6)
            }
            .scrollIndicators(.never)
            .scrollPosition($position)
            .scrollTargetBehavior(.viewAligned(limitBehavior: .never))
            .onScrollGeometryChange(for: Metrics.self) { geometry in
                Metrics(
                    offset: geometry.contentOffset.x + geometry.contentInsets.leading,
                    visible: geometry.containerSize.width,
                    content: geometry.contentSize.width,
                    leading: geometry.contentInsets.leading,
                    trailing: geometry.contentInsets.trailing
                )
            } action: { _, new in
                metrics = new
            }
            .shelfOverflow()
        }
    }

    /// Offsets count from the resting position, so 0 is the first tile at the page margin.
    private var maxOffset: CGFloat { max(0, metrics.content + metrics.leading + metrics.trailing - metrics.visible) }
    private var canPageBack: Bool { metrics.offset > 1 }
    private var canPageForward: Bool { metrics.offset < maxOffset - 1 }

    private var pager: some View {
        HStack(spacing: 2) {
            pageButton("chevron.backward", label: "Previous Page", enabled: canPageBack) { page(by: -1) }
            pageButton("chevron.forward", label: "Next Page", enabled: canPageForward) { page(by: 1) }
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
        let step = max(120, metrics.visible - metrics.leading - metrics.trailing)
        let target = min(maxOffset, max(0, metrics.offset + direction * step))
        withAnimation(reduceMotion ? nil : .smooth(duration: 0.35)) {
            position.scrollTo(x: target - metrics.leading)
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
    let title: LocalizedStringKey
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(alignment: .center) {
            Text(title)
                .font(.system(size: 24, weight: .bold))
                .accessibilityAddTraits(.isHeader)
            Spacer()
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
                DownloadButton(keys: missing, title: title)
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

private extension EnvironmentValues {
    @Entry var retryLoad: Binding<Int>?
}

private struct RetryableLoad<ID: Equatable>: ViewModifier {
    let id: ID
    let load: @MainActor @Sendable () async -> Void
    @State private var attempt = 0

    struct Request: Equatable {
        let id: ID
        let attempt: Int
        let refresh: Int
    }

    func body(content: Content) -> some View {
        content
            .environment(\.retryLoad, $attempt)
            .task(id: Request(id: id, attempt: attempt, refresh: Daemon.shared.queueEpoch)) { await load() }
    }
}

extension View {
    func retryableLoad<ID: Equatable>(id: ID, load: @escaping @MainActor @Sendable () async -> Void) -> some View {
        modifier(RetryableLoad(id: id, load: load))
    }
}

/// Loading, failed and empty states shared by every page.
struct Loadable<Value, Content: View>: View {
    let value: Value?
    let error: String?
    var isEmpty: (Value) -> Bool = { _ in false }
    var empty: (title: LocalizedStringKey, symbol: String) = ("Nothing Here", "music.note")
    var emptyDescription: LocalizedStringKey?
    var emptyAction: (title: LocalizedStringKey, perform: () -> Void)?
    @Environment(\.retryLoad) private var retry
    @ViewBuilder var content: (Value) -> Content

    var body: some View {
        if let value {
            if isEmpty(value) {
                ContentUnavailableView {
                    Label(empty.title, systemImage: empty.symbol)
                } description: {
                    if let emptyDescription { Text(emptyDescription) }
                } actions: {
                    if let emptyAction { Button(emptyAction.title, action: emptyAction.perform) }
                }
                .modifier(FillsVisibleArea())
            } else {
                content(value)
            }
        } else if let error {
            ContentUnavailableView {
                Label("Couldn't Load", systemImage: "exclamationmark.triangle")
            } description: {
                Text(error).textSelection(.enabled)
            } actions: {
                if let retry { Button("Retry Now") { retry.wrappedValue += 1 } }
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

    static func start() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { event in
            last = event.timestamp
            return event
        }
    }

    static var active: Bool { ProcessInfo.processInfo.systemUptime - last < 0.12 }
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
