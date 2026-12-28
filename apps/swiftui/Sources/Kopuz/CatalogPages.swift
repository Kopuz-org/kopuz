import AppKit
import KopuzProto
import SwiftUI

typealias CatalogItem = Kopuz_V1_CatalogItem
typealias CatalogShelf = Kopuz_V1_CatalogShelf

// MARK: - Flat Scrolling Chip

/// Lightweight capsule chip for horizontal filter/category strips inside scrolling pages (zero
/// Liquid Glass overdraw and zero per-chip hover tracking areas).
struct FlatChipButton: View {
    let title: String
    var symbol: String? = nil
    var selected = false
    let action: () -> Void
    @Environment(\.themeColors) private var colors

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                if let symbol {
                    Image(systemName: symbol)
                        .font(.caption)
                }
                Text(verbatim: title)
                    .font(.callout.weight(selected ? .semibold : .medium))
                    .lineLimit(1)
            }
            .foregroundStyle(foreground)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(background, in: .capsule)
            .overlay {
                if !selected {
                    Capsule().strokeBorder(.primary.opacity(0.10), lineWidth: 0.5)
                }
            }
            .contentShape(.capsule)
        }
        .buttonStyle(TilePressStyle())
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var foreground: AnyShapeStyle {
        if selected {
            let accent = colors["accent"] ?? Color(nsColor: .controlAccentColor)
            return AnyShapeStyle(ThemeColors.scheme(accent) == .light ? Color.black : Color.white)
        }
        return AnyShapeStyle(colors["text"] ?? .primary)
    }

    private var background: AnyShapeStyle {
        if selected {
            return AnyShapeStyle(colors["accent"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.tint))
        }
        if let raised = colors["raised"] {
            return AnyShapeStyle(raised.opacity(0.78))
        }
        return AnyShapeStyle(.quaternary.opacity(0.68))
    }
}

// MARK: - Catalog Shelf

/// One shelf of a source's catalog, drawn the way the source lays it out: covers in a row or a
/// grid, songs as rows, or one large feature.
struct CatalogShelfView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let shelf: CatalogShelf
    /// A preview of the shelf in a row of others: a grid of bare links folds into chips.
    var compact = false
    /// A shelf of search results, where a song row follows the source's search behaviour.
    var searching = false
    @Environment(\.layoutDirection) private var layoutDirection
    @State private var hover = ShelfHover()
    @State private var trackHover = TrackListHover()
    @State private var containerWidth: CGFloat = 760
    @State private var gridTextHeight: CGFloat = 40

    var body: some View {
        let tracks = shelf.items.filter(\.hasTrack).map(\.track)
        let rows = (shelf.layout == .list || shelf.layout == .trackGrid) && tracks.count == shelf.items.count
        let mixed = shelf.layout == .list || shelf.layout == .trackGrid
        // Items with no picture at all (moods, genres) are links by name, not covers.
        let bare = !shelf.items.isEmpty && !shelf.items.contains(where: \.hasArtwork)

        // One view at the root so enclosing lazy stacks never open every shelf to count children.
        // Measuring on this full-width container prevents fixed-column `LazyVGrid` shrink-traps.
        VStack(alignment: .leading, spacing: 10) {
            if bare, shelf.layout == .grid, !compact {
                heading
                    .padding(.horizontal, 28)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 170, maximum: 240), spacing: 18)], alignment: .leading, spacing: 18) {
                    ForEach(Array(shelf.items.enumerated()), id: \.offset) { _, item in
                        CategoryCard(title: item.title) { shell.open(item) }
                            .contextMenu { CatalogItemMenu(item: item) }
                    }
                }
                .padding(.horizontal, 28)
            } else if bare {
                heading
                    .padding(.horizontal, 28)
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 8) {
                        ForEach(Array(shelf.items.enumerated()), id: \.offset) { _, item in
                            FlatChipButton(title: item.title) { shell.open(item) }
                                .contextMenu { CatalogItemMenu(item: item) }
                        }
                    }
                    .padding(.vertical, 2)
                }
                .scrollIndicators(.never)
                .shelfOverflow()
            } else {
                items(tracks: tracks, rows: rows, mixed: mixed)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
            if width > 0 { containerWidth = width }
        }
    }

    @ViewBuilder
    private func items(tracks: [Track], rows: Bool, mixed: Bool) -> some View {
        let isVideoShelf = !shelf.items.isEmpty && shelf.items.allSatisfy { $0.kind == .video }
        switch rows ? .list : (mixed ? .carousel : shelf.layout) {
        case .list:
            let colSpacing: CGFloat = 18
            let innerWidth = max(1, containerWidth - 36)
            let columnCount = shelf.layout == .trackGrid
                ? max(1, Int((innerWidth + colSpacing) / (340 + colSpacing)))
                : 1
            let colWidth = (innerWidth - CGFloat(columnCount - 1) * colSpacing) / CGFloat(columnCount)
            let gridColumns = Array(repeating: GridItem(.flexible(), spacing: colSpacing), count: columnCount)

            heading
                .padding(.horizontal, 28)

            LazyVGrid(columns: gridColumns, spacing: 0) {
                ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                    TrackRow(
                        track: track,
                        index: index,
                        showsAlbum: shelf.layout == .list && containerWidth >= 620,
                        separator: shelf.layout == .list && index < tracks.count - 1,
                        catalog: shelf.items[index],
                        oneClick: false,
                        listHover: trackHover
                    ) {
                        playTrack(at: index, tracks: tracks)
                    }
                }
            }
            .contentShape(.rect)
            .onContinuousHover(coordinateSpace: .local) { phase in
                switch phase {
                case .active(let point):
                    guard point.x >= 0, point.x <= innerWidth, point.y >= 0 else {
                        trackHover.end()
                        return
                    }
                    let effectiveX = layoutDirection == .rightToLeft ? (innerWidth - point.x) : point.x
                    let colStride = colWidth + colSpacing
                    let col = columnCount == 1 ? 0 : Int(effectiveX / colStride)
                    let inColumn = columnCount == 1 || (effectiveX - CGFloat(col) * colStride) <= colWidth
                    let row = Int(point.y / TrackRow.rowHeight)
                    let index = row * columnCount + col
                    if col >= 0, col < columnCount, inColumn, tracks.indices.contains(index) {
                        trackHover.update(y: CGFloat(index) * TrackRow.rowHeight + 1, count: tracks.count)
                    } else {
                        trackHover.end()
                    }
                case .ended:
                    trackHover.end()
                }
            }
            .onDisappear { trackHover.end() }
            .contextMenu {
                if let index = trackHover.contextIndex(count: tracks.count), tracks.indices.contains(index) {
                    let track = tracks[index]
                    TrackMenu(
                        track: track,
                        play: { playTrack(at: index, tracks: tracks) },
                        catalog: shelf.items[index]
                    )
                    if track.hasArtwork {
                        PictureItems(ref: track.artwork, name: "\(track.artist) - \(track.title)")
                    }
                }
            }
            .focusable()
            .onKeyPress(.downArrow) {
                guard !tracks.isEmpty else { return .ignored }
                trackHover.selectedIndex = trackHover.selectedIndex.map { min($0 + 1, tracks.count - 1) } ?? 0
                return .handled
            }
            .onKeyPress(.upArrow) {
                guard !tracks.isEmpty else { return .ignored }
                trackHover.selectedIndex = trackHover.selectedIndex.map { max($0 - 1, 0) } ?? 0
                return .handled
            }
            .onKeyPress(.return) {
                guard let index = trackHover.selectedIndex, tracks.indices.contains(index) else { return .ignored }
                playTrack(at: index, tracks: tracks)
                return .handled
            }
            .padding(.horizontal, 18)

        case .grid:
            let hasSubtitles = shelf.items.contains { $0.hasSubtitle && !$0.subtitle.isEmpty }
            let layout = GridMetrics.layout(
                in: containerWidth,
                min: isVideoShelf ? 192 : 150,
                max: isVideoShelf ? 260 : 210,
                spacing: 18
            )
            let coverHeight: CGFloat = isVideoShelf ? floor(layout.tileWidth * 9 / 16) : layout.tileWidth
            heading
                .padding(.horizontal, 28)
            LazyVGrid(columns: layout.columns, alignment: .leading, spacing: 24) {
                ForEach(Array(shelf.items.enumerated()), id: \.offset) { index, item in
                    if isVideoShelf {
                        videoTile(item, width: layout.tileWidth, height: coverHeight, uniformSubtitle: hasSubtitles, hover: hover, index: index)
                    } else {
                        tile(item, width: layout.tileWidth, uniformSubtitle: hasSubtitles, hover: hover, index: index)
                    }
                }
            }
            .frame(width: layout.totalWidth, alignment: .leading)
            .background(alignment: .topLeading) {
                TileTextHeightProbe(hasSubtitle: hasSubtitles, height: $gridTextHeight)
            }
            .gridHover(
                hover,
                columns: layout.count,
                itemWidth: layout.tileWidth,
                itemHeight: coverHeight + gridTextHeight,
                spacing: layout.spacing,
                rowSpacing: 24,
                count: shelf.items.count,
                onTap: { index in
                    guard shelf.items.indices.contains(index) else { return }
                    shell.open(shelf.items[index])
                },
                menu: { index in
                    guard shelf.items.indices.contains(index) else { return AnyView(EmptyView()) }
                    let item = shelf.items[index]
                    return AnyView(Group {
                        CatalogItemMenu(item: item)
                        if item.hasArtwork {
                            PictureItems(ref: item.artwork, name: item.title)
                        }
                    })
                }
            )
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 28)

        case .hero:
            heroShelf

        default:
            let tileWidth: CGFloat = isVideoShelf ? 192 : 150
            let coverHeight: CGFloat = isVideoShelf ? 108 : tileWidth
            Shelf(
                verbatim: shelf.title,
                strapline: shelf.hasStrapline && !shelf.strapline.isEmpty ? shelf.strapline : nil,
                tileWidth: tileWidth,
                seeAll: more,
                hover: hover,
                itemCount: shelf.items.count,
                onTap: { index in
                    guard shelf.items.indices.contains(index) else { return }
                    shell.open(shelf.items[index])
                },
                contextMenu: { index in
                    guard shelf.items.indices.contains(index) else { return (nil, nil, "") }
                    let item = shelf.items[index]
                    return (AnyView(CatalogItemMenu(item: item)), item.hasArtwork ? item.artwork : nil, item.title)
                }
            ) {
                ForEach(Array(shelf.items.enumerated()), id: \.offset) { index, item in
                    if isVideoShelf {
                        videoTile(item, width: tileWidth, height: coverHeight, uniformSubtitle: false, hover: hover, index: index)
                    } else {
                        tile(item, width: tileWidth, hover: hover, index: index)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var heroShelf: some View {
        if let first = shelf.items.first {
            let rest = Array(shelf.items.dropFirst())
            let relatedTracks = rest.filter(\.hasTrack).map(\.track)
            let relatedAreTracks = !rest.isEmpty && relatedTracks.count == rest.count
            let sideBySide = relatedAreTracks && containerWidth >= 880

            heading
                .padding(.horizontal, 28)

            if sideBySide {
                HStack(alignment: .top, spacing: 18) {
                    CatalogHeroCard(
                        item: first,
                        target: first.kind.playable ? Self.target(first) : nil,
                        play: first.kind.playable ? { play(first) } : nil,
                        open: { shell.open(first) }
                    )
                    .frame(width: 360, alignment: .leading)
                    .padding(.leading, 28)

                    TrackRows(
                        tracks: relatedTracks,
                        showsAlbum: containerWidth >= 1060,
                        separators: true
                    ) { idx in
                        playHeroTrack(at: idx, tracks: relatedTracks, items: rest)
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                    .padding(.trailing, 18)
                }
            } else {
                CatalogHeroCard(
                    item: first,
                    target: first.kind.playable ? Self.target(first) : nil,
                    play: first.kind.playable ? { play(first) } : nil,
                    open: { shell.open(first) }
                )
                .frame(maxWidth: 440, alignment: .leading)
                .padding(.horizontal, 28)

                if relatedAreTracks {
                    TrackRows(
                        tracks: relatedTracks,
                        showsAlbum: containerWidth >= 620,
                        separators: true
                    ) { idx in
                        playHeroTrack(at: idx, tracks: relatedTracks, items: rest)
                    }
                    .padding(.horizontal, 18)
                } else if !rest.isEmpty {
                    ScrollView(.horizontal) {
                        LazyHStack(alignment: .top, spacing: 18) {
                            ForEach(Array(rest.enumerated()), id: \.offset) { index, item in
                                tile(item, width: 150, hover: hover, index: index)
                            }
                        }
                        .padding(.bottom, 6)
                        .modifier(ShelfInteraction(
                            hover: hover,
                            stride: 150 + 18,
                            tileWidth: 150,
                            count: rest.count,
                            onTap: { index in
                                guard rest.indices.contains(index) else { return }
                                shell.open(rest[index])
                            },
                            contextMenu: { index in
                                guard rest.indices.contains(index) else { return (nil, nil, "") }
                                let item = rest[index]
                                return (AnyView(CatalogItemMenu(item: item)), item.hasArtwork ? item.artwork : nil, item.title)
                            }
                        ))
                    }
                    .scrollIndicators(.never)
                    .shelfOverflow()
                }
            }
        }
    }

    private func playHeroTrack(at index: Int, tracks: [Track], items: [CatalogItem]) {
        guard tracks.indices.contains(index), items.indices.contains(index) else { return }
        if searching, daemon.capabilities.searchRadio {
            Playback.shared.playSong(tracks[index], radio: true)
        } else if searching {
            Playback.shared.play(row: index, of: tracks, in: list)
        } else {
            Playback.shared.playSong(items[index])
        }
    }

    private func playTrack(at index: Int, tracks: [Track]) {
        guard tracks.indices.contains(index), shelf.items.indices.contains(index) else { return }
        if searching, daemon.capabilities.searchRadio {
            Playback.shared.playSong(tracks[index], radio: true)
        } else if searching {
            Playback.shared.play(row: index, of: tracks, in: list)
        } else {
            Playback.shared.playSong(shelf.items[index])
        }
    }

    private var heading: some View {
        VStack(alignment: .leading, spacing: 2) {
            if shelf.hasStrapline, !shelf.strapline.isEmpty {
                Text(shelf.strapline)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
                    .lineLimit(1)
            }
            SectionHeader(verbatim: shelf.title, seeAll: more)
                .lineLimit(1)
        }
    }

    private var more: (() -> Void)? {
        guard shelf.hasMoreRef, !shelf.moreRef.isEmpty, shelf.moreKind != .podcast else { return nil }
        return {
            let kind: Kopuz_V1_CatalogItemKind = switch shelf.moreKind {
            case .unknown, .track, .video, .episode: .playlist
            default: shelf.moreKind
            }
            shell.open(.catalog(kind: kind, id: shelf.moreRef, title: shelf.title))
        }
    }

    private func tile(
        _ item: CatalogItem,
        width: CGFloat,
        uniformSubtitle: Bool = false,
        hover: ShelfHover? = nil,
        index: Int? = nil
    ) -> some View {
        let rawSubtitle = item.hasSubtitle ? item.subtitle : ""
        let subtitle = uniformSubtitle && rawSubtitle.isEmpty ? " " : rawSubtitle
        return Tile(
            title: item.title,
            subtitle: subtitle,
            artwork: item.hasArtwork ? item.artwork : nil,
            symbol: item.kind.symbol,
            round: item.kind == .artist,
            target: item.kind.playable ? Self.target(item) : nil,
            play: item.kind.playable ? { play(item) } : nil,
            open: { shell.open(item) },
            width: width,
            shelfHover: hover,
            shelfIndex: index,
            lazyMenu: { AnyView(CatalogItemMenu(item: item)) }
        )
    }

    private func videoTile(
        _ item: CatalogItem,
        width: CGFloat,
        height: CGFloat,
        uniformSubtitle: Bool,
        hover: ShelfHover,
        index: Int
    ) -> some View {
        let rawSubtitle = item.hasSubtitle ? item.subtitle : ""
        let subtitle = uniformSubtitle && rawSubtitle.isEmpty ? " " : rawSubtitle
        return CatalogVideoTile(
            title: item.title,
            subtitle: subtitle,
            artwork: item.hasArtwork ? item.artwork : nil,
            width: width,
            height: height,
            target: Self.target(item),
            play: { play(item) },
            open: { shell.open(item) },
            hover: hover,
            index: index,
            lazyMenu: { AnyView(CatalogItemMenu(item: item)) }
        )
    }

    private var list: PlayTarget { .songs("shelf\u{1F}\(shelf.title)") }

    private static func target(_ item: CatalogItem) -> PlayTarget {
        item.hasTrack ? .track(item.track.key) : .catalog(item.kind, item.id)
    }

    private func play(_ item: CatalogItem) {
        if item.hasTrack {
            Playback.shared.playSong(item)
        } else {
            Playback.shared.playCatalog(kind: item.kind, id: item.id)
        }
    }
}

/// 16:9 widescreen tile for YouTube Music video shelves so landscape frames are never square-cropped.
private struct CatalogVideoTile: View {
    let title: String
    let subtitle: String
    let artwork: Kopuz_V1_ArtworkRef?
    let width: CGFloat
    let height: CGFloat
    let target: PlayTarget
    let play: () -> Void
    let open: () -> Void
    let hover: ShelfHover
    let index: Int
    let lazyMenu: () -> AnyView
    @Environment(\.themeColors) private var colors

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Artwork(ref: artwork, symbol: "play.rectangle")
                .frame(width: width, height: height)
                .clipShape(.rect(cornerRadius: 8, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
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
        .multilineTextAlignment(.leading)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { open() }
        .accessibilityAction(named: "Play") { Playback.shared.press(target, start: play) }
        .overlay(alignment: .top) {
            VideoTileOverlay(
                hover: hover,
                index: index,
                title: title,
                width: width,
                height: height,
                target: target,
                play: play,
                lazyMenu: lazyMenu
            )
        }
        .frame(width: width)
    }
}

private struct VideoTileOverlay: View {
    let hover: ShelfHover
    let index: Int
    let title: String
    let width: CGFloat
    let height: CGFloat
    let target: PlayTarget
    let play: () -> Void
    let lazyMenu: () -> AnyView

    var body: some View {
        let hovering = hover.index == index
        let state = Playback.shared.state(of: target)
        let active = state == .loading || state == .playing
        if hovering || active {
            Color.clear
                .frame(width: width, height: height)
                .overlay {
                    if hovering {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(Color.black.opacity(0.18))
                            .allowsHitTesting(false)
                    }
                }
                .overlay(alignment: .bottomLeading) {
                    Button {
                        Playback.shared.press(target, start: play)
                    } label: {
                        videoOverlayBadge { PlayGlyph(state: state) }
                    }
                    .buttonStyle(TilePressStyle())
                    .help(state.help)
                    .accessibilityLabel(state.help)
                    .padding(8)
                }
                .overlay(alignment: .bottomTrailing) {
                    if hovering {
                        Menu { lazyMenu() } label: { videoOverlayBadge { Image(systemName: "ellipsis") } }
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
    }

    private func videoOverlayBadge<Glyph: View>(@ViewBuilder _ glyph: () -> Glyph) -> some View {
        glyph()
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

/// Native Top Result feature card for `ShelfLayout.hero` shelves (e.g. YouTube Music search top hit).
private struct CatalogHeroCard: View {
    let item: CatalogItem
    let target: PlayTarget?
    let play: (() -> Void)?
    let open: () -> Void
    @State private var hovering = false
    private var playback: Playback { .shared }

    var body: some View {
        HStack(spacing: 16) {
            cover
            VStack(alignment: .leading, spacing: 4) {
                Text(item.title)
                    .font(.title3.bold())
                    .lineLimit(2)
                if item.hasSubtitle, !item.subtitle.isEmpty {
                    Text(item.subtitle)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                if let target, let play {
                    let state = playback.state(of: target)
                    Button {
                        playback.press(target, start: play)
                    } label: {
                        PlayLabel(state: state)
                    }
                    .chromeButton(prominent: true)
                    .help(state.help)
                    .padding(.top, 8)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .contentCard(radius: 14, hovered: hovering)
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .onTapGesture(perform: open)
        .contextMenu {
            CatalogItemMenu(item: item)
            if item.hasArtwork {
                PictureItems(ref: item.artwork, name: item.title)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: "Open", open)
    }

    @ViewBuilder
    private var cover: some View {
        if item.kind == .video {
            Artwork(ref: item.hasArtwork ? item.artwork : nil, symbol: item.kind.symbol)
                .frame(width: 144, height: 81)
                .clipShape(.rect(cornerRadius: 8, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
        } else {
            Artwork(ref: item.hasArtwork ? item.artwork : nil, symbol: item.kind.symbol, size: 96)
                .cover(96, radius: 8, circle: item.kind == .artist)
        }
    }
}

struct CatalogItemMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let item: CatalogItem

    var body: some View {
        if item.hasTrack {
            TrackMenu(track: item.track, play: { Playback.shared.play(.track(item.track.key), tracks: [item.track]) }, catalog: item)
        } else {
            let marks = CatalogMarks.shared
            if item.kind.playable {
                Button("Play", systemImage: "play") { Playback.shared.playCatalog(kind: item.kind, id: item.id) }
                Button("Shuffle", systemImage: "shuffle") { Playback.shared.playCatalog(kind: item.kind, id: item.id, shuffle: true) }
            } else {
                Button("Open", systemImage: "arrow.up.right") { shell.open(item) }
            }
            if item.kind == .playlist, daemon.capabilities.playlistRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(item.id)) }
            }
            if item.kind == .album, daemon.capabilities.albumRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(item.id)) }
            }
            if marks.offers(.follow, item.actions) || marks.offers(.save, item.actions) || CatalogRateItems.offered(item.actions) {
                Divider()
                CatalogMarkItems(actions: item.actions)
                CatalogRateItems(item: item)
            }
            if item.hasWebURL, let url = URL(string: item.webURL) {
                Divider()
                ShareLink(item: url)
                Button("Copy Link", systemImage: "link") { daemon.copyLink(url.absoluteString) }
            }
            if CatalogHistoryItem.offered(item) {
                Divider()
                CatalogHistoryItem(item: item)
            }
        }
    }
}

extension Kopuz_V1_CatalogItemKind {
    static let unknown = catalogItemUnknown
    static let track = catalogItemTrack
    static let album = catalogItemAlbum
    static let playlist = catalogItemPlaylist
    static let artist = catalogItemArtist
    static let mood = catalogItemMood
    static let podcast = catalogItemPodcast
    static let episode = catalogItemEpisode
    static let video = catalogItemVideo
    static let page = catalogItemPage

    var symbol: String {
        switch self {
        case .artist: "music.microphone"
        case .playlist: "music.note.list"
        case .podcast, .episode: "mic"
        case .video: "play.rectangle"
        case .mood, .page: "square.grid.2x2"
        default: "square.stack"
        }
    }

    var playable: Bool {
        switch self {
        case .album, .playlist, .track, .episode, .video: true
        default: false
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .album: "Album"
        case .playlist: "Playlist"
        case .artist: "Artist"
        case .podcast: "Podcast"
        case .episode: "Episode"
        case .video: "Video"
        default: ""
        }
    }
}

// MARK: - Catalog Detail Page

/// A source's album, playlist, artist or page, with its songs and the shelves under them.
struct CatalogDetailPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let kind: Kopuz_V1_CatalogItemKind
    let id: String
    let title: String

    @State private var detail: Kopuz_V1_CatalogDetail?
    @State private var mosaicCovers: [Kopuz_V1_ArtworkRef] = []
    @State private var summaryLine = ""
    @State private var error: String?
    @State private var chip: String?
    @State private var loadingChip = false
    @State private var loadingMore = false
    @State private var editing = false
    @State private var attempt = 0

    private var activeID: String { chip ?? id }
    private var target: PlayTarget { .catalog(kind, activeID) }

    var body: some View {
        Color.clear
            .overlay { page }
            .navigationTitle(detail?.title ?? title)
            .onChange(of: chip) {
                loadingMore = false
            }
            .task(id: "\(activeID)|\(attempt)") { await load() }
            .sheet(isPresented: $editing) {
                if let detail {
                    PlaylistDetailsSheet(
                        id: detail.id,
                        name: detail.title,
                        description: detail.hasDescription_p ? detail.description_p : "",
                        privacy: detail.privacy
                    ) {
                        attempt += 1
                    }
                }
            }
    }

    private var page: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 14) {
                    header
                    if let detail, !detail.chips.isEmpty {
                        chips(detail.chips)
                    }
                }
                Loadable(
                    value: detail,
                    error: error,
                    isEmpty: Self.isEmpty,
                    empty: ("Nothing Here", kind.symbol),
                    retry: {
                        error = nil
                        attempt += 1
                    }
                ) { detail in
                    content(detail)
                }
            }
            .padding(.bottom, 24)
        }
    }

    @ViewBuilder
    private var header: some View {
        if let detail, detail.header == .artist {
            ArtistHeader(
                name: detail.title,
                artwork: detail.hasArtwork ? detail.artwork : nil,
                facts: facts(detail),
                summary: detail.hasDescription_p ? detail.description_p : ""
            ) {
                actions(detail)
            }
        } else if let detail, detail.header == .detail {
            DetailHeader(
                title: detail.title,
                artwork: detail.hasArtwork ? detail.artwork : nil,
                mosaic: detail.hasArtwork ? [] : mosaicCovers,
                symbol: kind.symbol,
                facts: facts(detail),
                summary: detail.hasDescription_p ? detail.description_p : ""
            ) {
                if detail.hasSubtitle {
                    if detail.hasArtistKey, !detail.artistKey.isEmpty {
                        Button(detail.subtitle) {
                            shell.open(.catalog(kind: .artist, id: detail.artistKey, title: detail.subtitle))
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(.tint)
                        .help("Go to Artist")
                    } else {
                        Text(detail.subtitle).foregroundStyle(.secondary)
                    }
                }
            } actions: {
                actions(detail)
            }
        } else {
            PageHeader(verbatim: detail?.title ?? title) {
                HStack(spacing: 10) {
                    if loadingChip, detail?.chips.isEmpty ?? true {
                        ProgressView().controlSize(.small)
                    }
                    if let detail, detail.hasPlaybackID {
                        PlayButtons(target: .catalog(.playlist, detail.playbackID)) {
                            Playback.shared.playCatalog(kind: .playlist, id: detail.playbackID)
                        } shuffle: {
                            Playback.shared.playCatalog(kind: .playlist, id: detail.playbackID, shuffle: true)
                        }
                    }
                }
            }
        }
    }

    private static func isEmpty(_ detail: Kopuz_V1_CatalogDetail) -> Bool {
        detail.tracks.isEmpty && detail.shelves.isEmpty && !detail.hasContinuation
    }

    @ViewBuilder
    private func content(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        if !detail.tracks.isEmpty {
            let album = kind == Kopuz_V1_CatalogItemKind.album
            VStack(alignment: .leading, spacing: 14) {
                TrackRows(tracks: detail.tracks, numbered: album, showsAlbum: !album, separators: album) {
                    Playback.shared.play(row: $0, of: detail.tracks, in: target)
                }
                .padding(.horizontal, 18)
                if detail.header == .detail, !detail.hasContinuation, !summaryLine.isEmpty {
                    Text(summaryLine)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 28)
                }
            }
        }
        if !detail.shelves.isEmpty {
            LazyVStack(alignment: .leading, spacing: 28) {
                ForEach(Array(detail.shelves.enumerated()), id: \.offset) { _, shelf in
                    CatalogShelfView(shelf: shelf)
                }
            }
        }
        if detail.hasContinuation {
            Group {
                if loadingMore {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Button("Load More") { Task { await more() } }
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
            .whileVisible(detail.continuation) { await more() }
        }
    }

    private func actions(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        HStack(spacing: ActionMetrics.spacing) {
            if !detail.tracks.isEmpty {
                PlayButtons(target: target) {
                    if detail.hasContinuation {
                        Playback.shared.playCatalog(kind: kind, id: activeID)
                    } else {
                        Playback.shared.play(target, tracks: detail.tracks)
                    }
                } shuffle: {
                    if detail.hasShuffleRadio {
                        Playback.shared.shuffle(target, .playlistRadio(detail.shuffleRadio))
                    } else if detail.hasContinuation {
                        Playback.shared.playCatalog(kind: kind, id: activeID, shuffle: true)
                    } else {
                        Playback.shared.play(target, tracks: detail.tracks, shuffle: true)
                    }
                }
            } else if detail.hasShuffleRadio {
                let shuffling = Playback.shared.state(of: target, shuffle: true) == .loading
                ViewThatFits(in: .horizontal) {
                    shuffleRadioButton(detail.shuffleRadio, shuffling: shuffling, circle: false)
                    shuffleRadioButton(detail.shuffleRadio, shuffling: shuffling, circle: true)
                }
            } else if detail.hasPlaybackID {
                let playlist = PlayTarget.catalog(.playlist, detail.playbackID)
                let state = Playback.shared.state(of: playlist)
                ViewThatFits(in: .horizontal) {
                    playbackIDButton(playlist, id: detail.playbackID, state: state, circle: false)
                    playbackIDButton(playlist, id: detail.playbackID, state: state, circle: true)
                }
            }
            if CatalogMarks.shared.offers(.follow, detail.actions) {
                CatalogMarkButton(mark: .follow, actions: detail.actions)
            } else if CatalogMarks.shared.offers(.save, detail.actions) {
                CatalogMarkButton(mark: .save, actions: detail.actions)
            }
            MoreActionsMenu { more(detail) }
            if loadingChip && detail.chips.isEmpty {
                ProgressView().controlSize(.small)
            }
        }
    }

    private func shuffleRadioButton(_ radio: String, shuffling: Bool, circle: Bool) -> some View {
        Button {
            Playback.shared.shuffle(target, .playlistRadio(radio))
        } label: {
            if circle {
                if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
            } else {
                Label {
                    Text("Shuffle")
                } icon: {
                    if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
                }
            }
        }
        .chromeButton(prominent: true, circle: circle)
        .help("Shuffle")
        .accessibilityLabel("Shuffle")
    }

    private func playbackIDButton(_ playlist: PlayTarget, id: String, state: Playback.State, circle: Bool) -> some View {
        Button {
            Playback.shared.press(playlist) { Playback.shared.playCatalog(kind: .playlist, id: id) }
        } label: {
            if circle { PlayGlyph(state: state) } else { PlayLabel(state: state) }
        }
        .chromeButton(prominent: true, circle: circle)
        .help(state.help)
        .accessibilityLabel(state.help)
    }

    @ViewBuilder
    private func more(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        let capabilities = daemon.capabilities
        let item = CatalogItem.with { $0.actions = detail.actions }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            daemon.enqueue(detail.tracks, next: false)
        }
        .disabled(detail.tracks.isEmpty)
        if detail.hasMixRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.mixRadio)) }
        } else if kind == .playlist, capabilities.playlistRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.id)) }
        } else if kind == .album, capabilities.albumRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(detail.id)) }
        }
        if capabilities.playlists != .none, !detail.tracks.isEmpty {
            Divider()
            AddToPlaylistMenu { detail.tracks }
        }
        if capabilities.downloads, !detail.tracks.isEmpty {
            Divider()
            DownloadItems(tracks: detail.tracks, title: "Download All")
        }
        let marks = CatalogMarks.shared
        let save = marks.offers(.follow, detail.actions) && marks.offers(.save, detail.actions)
        if save || CatalogRateItems.offered(detail.actions) {
            Divider()
            if save {
                CatalogMarkItems(actions: .with {
                    $0.saveRef = detail.actions.saveRef
                    if detail.actions.hasSaved { $0.saved = detail.actions.saved }
                })
            }
            CatalogRateItems(item: item) {
                attempt += 1
            }
        }
        if detail.hasWebURL, let url = URL(string: detail.webURL) {
            Divider()
            ShareLink(item: url)
            Button("Copy Link", systemImage: "link") { daemon.copyLink(url.absoluteString) }
        }
        if CatalogHistoryItem.offered(item) {
            Divider()
            CatalogHistoryItem(item: item) {
                attempt += 1
            }
        }
        if kind == .playlist {
            let owned = detail.hasPrivacy
            if owned, capabilities.playlistDetails {
                Divider()
                Button("Edit Details…", systemImage: "pencil") { editing = true }
            }
            if capabilities.playlists != .none, owned || marks.isOn(.save, detail.actions) {
                if !(owned && capabilities.playlistDetails) { Divider() }
                Button(owned ? "Delete Playlist…" : "Remove from Library…", systemImage: "trash", role: .destructive) {
                    deleteAtSource(detail, owned: owned)
                }
            }
        }
    }

    private func deleteAtSource(_ detail: Kopuz_V1_CatalogDetail, owned: Bool) {
        let service = daemon.activeSource?.service.name.string ?? ""
        let titleText = owned
            ? String(localized: "Delete This Playlist?")
            : String(localized: "Remove from Your Library?")
        let messageText = owned
            ? String(localized: "\u{201C}\(detail.title)\u{201D} will be deleted from \(service) for good.")
            : String(localized: "\u{201C}\(detail.title)\u{201D} leaves your \(service) library. The playlist itself stays on \(service).")
        let confirmLabel = owned ? String(localized: "Delete") : String(localized: "Remove")
        let route = Route.catalog(kind: kind, id: id, title: title)

        ConfirmCenter.shared.ask(
            titleText,
            message: messageText,
            confirmTitle: confirmLabel,
            destructive: true,
            in: .main
        ) {
            guard owned else {
                CatalogMarks.shared.set(.save, detail.actions, on: false)
                Task { await Daemon.shared.loadPlaylists() }
                return
            }
            let playlistID = detail.id
            Task {
                guard await Daemon.shared.perform({ try await $0.deletePlaylist(.with { $0.id = playlistID }) }) != nil else { return }
                await Daemon.shared.loadPlaylists()
                Shell.shared.leave(route)
            }
        }
    }

    private func chips(_ chips: [Kopuz_V1_CatalogChip]) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(chips, id: \.id) { item in
                    let selected = chip == item.id || (chip == nil && item.selected)
                    FlatChipButton(title: item.label, selected: selected) {
                        if chip != item.id { chip = item.id }
                    }
                }
                if loadingChip {
                    ProgressView().controlSize(.small)
                }
            }
            .padding(.vertical, 2)
        }
        .scrollIndicators(.never)
        .shelfOverflow()
    }

    private func facts(_ detail: Kopuz_V1_CatalogDetail) -> String {
        var facts: [String] = []
        if detail.hasYear { facts.append(detail.year) }
        if detail.header != .detail, !detail.tracks.isEmpty { facts.append(counted(detail.tracks.count, "song")) }
        if detail.hasMonthlyListeners { facts.append(detail.monthlyListeners) }
        if detail.hasPlays { facts.append(detail.plays) }
        if detail.hasOwner { facts.append(detail.owner) }
        return facts.joined(separator: " · ")
    }

    private func applyDetail(_ loaded: Kopuz_V1_CatalogDetail) {
        detail = loaded
        mosaicCovers = loaded.hasArtwork ? [] : distinctCovers(loaded.tracks)
        summaryLine = loaded.tracks.isEmpty ? "" : songsAndLength(loaded.tracks)
    }

    private func load() async {
        let targetID = activeID
        let request = Kopuz_V1_CatalogDetailRequest.with {
            $0.kind = kind
            $0.id = targetID
        }
        guard let api = daemon.api else { return }
        let hadContent = detail != nil
        if hadContent { loadingChip = true }
        defer { loadingChip = false }
        do {
            let loaded = try await api.getCatalogDetail(request)
            guard !Task.isCancelled, activeID == targetID else { return }
            applyDetail(loaded)
            error = nil
        } catch {
            guard !Task.isCancelled, !Daemon.cancelled(error) else { return }
            if detail == nil {
                self.error = Daemon.describe(error)
            } else {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
        }
    }

    private func more() async {
        guard !loadingMore, let current = detail, current.hasContinuation else { return }
        let targetID = activeID
        loadingMore = true
        defer { loadingMore = false }
        let request = Kopuz_V1_CatalogDetailRequest.with {
            $0.kind = kind
            $0.id = targetID
            $0.continuation = current.continuation
        }
        guard let next = await daemon.perform({ try await $0.getCatalogDetail(request) }),
              activeID == targetID,
              detail?.continuation == current.continuation else { return }
        var updated = current
        updated.tracks += next.tracks
        updated.shelves += next.shelves
        if next.hasContinuation, !next.continuation.isEmpty, next.continuation != current.continuation {
            updated.continuation = next.continuation
        } else {
            updated.clearContinuation()
        }
        applyDetail(updated)
    }
}

// MARK: - Playlist Details Sheet

/// A source playlist's name, description, and visibility, rendered in native macOS sheet chrome.
struct PlaylistDetailsSheet: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State var name: String
    @State var description: String
    @State var privacy: Kopuz_V1_PlaylistPrivacy
    var saved: () -> Void
    @State private var saving = false
    @State private var error: String?

    var body: some View {
        SheetScaffold(
            title: "Edit Playlist Details",
            error: error,
            busy: saving,
            width: 440,
            height: 340
        ) {
            Form {
                TextField("Name", text: $name)
                TextField("Description", text: $description, prompt: Text("Add a Description"), axis: .vertical)
                    .lineLimit(3...6)
                Picker("Visibility", selection: $privacy) {
                    Text("Public").tag(Kopuz_V1_PlaylistPrivacy.public)
                    Text("Unlisted").tag(Kopuz_V1_PlaylistPrivacy.unlisted)
                    Text("Private").tag(Kopuz_V1_PlaylistPrivacy.private)
                }
                .pickerStyle(.radioGroup)
            }
            .formStyle(.grouped)
        } actions: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(saving)
            Button("Save", action: save)
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
                .disabled(saving || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }

    private func save() {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else { return }
        saving = true
        error = nil
        let (id, description, privacy) = (id, description, privacy)
        Task {
            guard let api = daemon.api else {
                saving = false
                error = String(localized: "Not connected to Kopuz.")
                return
            }
            do {
                _ = try await api.renamePlaylist(.with {
                    $0.id = id
                    $0.name = trimmedName
                    $0.description_p = description
                    $0.privacy = privacy
                })
                await daemon.loadPlaylists()
                saving = false
                saved()
                dismiss()
            } catch {
                saving = false
                self.error = Daemon.describe(error)
            }
        }
    }
}

// MARK: - Catalog Feed

/// The source's home feed, one shelf after another. The first dozen shelves load at once and stay
/// built: opening a shelf takes several frames, which a lazy stack would spend while scrolling.
/// They are built one at a time, between scrolls unless the end is in sight.
struct CatalogFeed: View {
    private var daemon: Daemon { .shared }
    @State private var shelves: [CatalogShelf] = []
    @State private var built = 0
    @State private var endVisible = false
    @State private var continuation: String?
    @State private var phase = Phase.loading
    @State private var error: String?
    @State private var loadingMore = false
    @State private var moreFailed = false
    @State private var attempt = 0
    @State private var retryID = 0

    private enum Phase { case loading, loaded, failed }
    private static let readAhead = 12
    private static let keep: TimeInterval = 15 * 60

    var body: some View {
        VStack(alignment: .leading, spacing: 28) {
            ForEach(Array(shelves.prefix(built).enumerated()), id: \.offset) { _, shelf in
                CatalogShelfView(shelf: shelf)
            }
            if built < shelves.count {
                ProgressView()
                    .controlSize(.small)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 16)
                    .onScrollVisibilityChange(threshold: 0.01) { endVisible = $0 }
                    .onDisappear { endVisible = false }
            } else if let continuation {
                if moreFailed {
                    Button("Try Again") {
                        moreFailed = false
                        retryID += 1
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
                } else {
                    ProgressView()
                        .controlSize(.small)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 16)
                        .whileVisible("\(continuation)|\(retryID)") { await load(after: continuation) }
                }
            } else if shelves.isEmpty, phase == .loading {
                ProgressView()
                    .frame(maxWidth: .infinity, minHeight: 360)
            } else if shelves.isEmpty, phase == .failed {
                ContentUnavailableView {
                    Label("Couldn't Load", systemImage: "exclamationmark.triangle")
                } description: {
                    if let error { Text(error) }
                } actions: {
                    Button("Try Again") { attempt += 1 }
                }
                .frame(maxWidth: .infinity, minHeight: 360)
            } else if shelves.isEmpty, phase == .loaded {
                ContentUnavailableView {
                    Label("Nothing Here Yet", systemImage: "music.note.house")
                } actions: {
                    Button("Try Again") { attempt += 1 }
                }
                .frame(maxWidth: .infinity, minHeight: 360)
            }
        }
        .task(id: shelves.count) {
            while built < shelves.count, !Task.isCancelled {
                if built < 2 || endVisible || !ScrollActivity.active { built += 1 }
                try? await Task.sleep(for: .milliseconds(24))
            }
        }
        .task(id: "\(daemon.activeSource?.id ?? "")|\(attempt)") {
            if shelves.isEmpty, let kept = HomeCache.current.catalog, -kept.loaded.timeIntervalSinceNow < Self.keep {
                shelves = kept.shelves
                continuation = kept.continuation
                phase = .loaded
                return
            }
            shelves = []
            built = 0
            continuation = nil
            error = nil
            loadingMore = false
            moreFailed = false
            phase = .loading
            await load(after: nil)
            while shelves.count < Self.readAhead, !moreFailed, let next = continuation, !Task.isCancelled {
                await load(after: next)
                guard continuation != next else { return }
            }
        }
    }

    private func load(after token: String?) async {
        guard let api = daemon.api else { return }
        if token != nil {
            guard !loadingMore else { return }
            loadingMore = true
        }
        defer {
            if token != nil { loadingMore = false }
        }
        let source = daemon.activeSource?.id ?? ""
        let request = Kopuz_V1_CatalogRequest.with { if let token { $0.continuation = token } }
        do {
            let page = try await api.getCatalog(request)
            guard !Task.isCancelled, token == continuation else { return }
            error = nil
            moreFailed = false
            if token == nil {
                shelves = page.shelves
            } else {
                shelves.append(contentsOf: page.shelves)
            }
            if page.hasContinuation, !page.continuation.isEmpty, page.continuation != token {
                continuation = page.continuation
            } else {
                continuation = nil
            }
            phase = .loaded
            if !shelves.isEmpty {
                HomeCache.shared.entry(for: source).catalog = .init(
                    shelves: shelves, continuation: continuation, loaded: .now
                )
            }
        } catch {
            guard !Task.isCancelled, !Daemon.cancelled(error), token == continuation else { return }
            let message = Daemon.describe(error)
            if token == nil {
                self.error = message
                phase = .failed
            } else {
                moreFailed = true
                daemon.raise(Notice(level: .error, text: message))
            }
        }
    }
}

extension View {
    /// Run `load` while this view is on screen, again each time `token` changes; an end-of-list
    /// marker uses it to read the next page for as long as the end stays in sight.
    func whileVisible(_ token: String, _ load: @escaping @MainActor () async -> Void) -> some View {
        modifier(WhileVisible(token: token, load: load))
    }
}

private struct WhileVisible: ViewModifier {
    let token: String
    let load: @MainActor () async -> Void
    @State private var visible = false

    func body(content: Content) -> some View {
        content
            .onScrollVisibilityChange(threshold: 0.01) { visible = $0 }
            .task(id: "\(visible)|\(token)") {
                if visible { await load() }
            }
    }
}

// MARK: - Discover Page

/// Mixes the source makes, albums never played, forgotten favorites, and source landing pages.
struct DiscoverPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var rows: Kopuz_V1_DiscoverRows?
    @State private var forYouTracks: [Track] = []
    @State private var error: String?
    @State private var refreshing = false
    @State private var loadingPages = false
    @State private var loadedPagesOnce = false
    @State private var pageRows: [String: CatalogShelf] = [:]
    @State private var attempt = 0
    @State private var forYouHover = ShelfHover()
    @State private var neverPlayedHover = ShelfHover()

    var body: some View {
        Color.clear
            .overlay { page }
            .navigationTitle(fluent("discover"))
            .onChange(of: daemon.activeSource?.id) {
                rows = nil
                forYouTracks = []
                error = nil
                pageRows = [:]
                loadedPagesOnce = false
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(attempt)") {
                async let discoverLoad: Void = load()
                async let pagesLoad: Void = loadPageRows()
                _ = await (discoverLoad, pagesLoad)
            }
    }

    private var page: some View {
        let landingPages = pages.filter(\.landing)
        let extraPages = pages.filter { !$0.landing }
        let chipPages = extraPages.isEmpty ? pages : extraPages
        return ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 12) {
                    PageHeader(verbatim: fluent("discover")) {
                        Button { Task { await refresh() } } label: {
                            Label {
                                Text("Refresh")
                            } icon: {
                                if refreshing { PlayGlyph(state: .loading) } else { Image(systemName: "arrow.clockwise") }
                            }
                        }
                        .labelStyle(.iconOnly)
                        .chromeButton(circle: true)
                        .disabled(refreshing)
                        .help("Refresh")
                    }
                    if !chipPages.isEmpty {
                        SourcePageChips(pages: chipPages)
                    }
                }

                if !forYouTracks.isEmpty {
                    Shelf(
                        title: "For You",
                        tileWidth: 150,
                        hover: forYouHover,
                        itemCount: forYouTracks.count,
                        onTap: { index in
                            guard forYouTracks.indices.contains(index) else { return }
                            Playback.shared.playSong(forYouTracks[index], radio: daemon.capabilities.trackRadio)
                        },
                        contextMenu: { index in
                            guard forYouTracks.indices.contains(index) else { return (nil, nil, "") }
                            let track = forYouTracks[index]
                            return (AnyView(TrackMenu(track: track, play: { Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio) })), track.hasArtwork ? track.artwork : nil, track.title)
                        }
                    ) {
                        ForEach(Array(forYouTracks.enumerated()), id: \.element.key) { index, track in
                            let play = { Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio) }
                            Tile(
                                title: track.title,
                                subtitle: track.artist,
                                artwork: track.hasArtwork ? track.artwork : nil,
                                symbol: "music.note",
                                target: .track(track.key),
                                play: play,
                                open: play,
                                width: 150,
                                shelfHover: forYouHover,
                                shelfIndex: index,
                                lazyMenu: { AnyView(TrackMenu(track: track, play: play)) }
                            )
                        }
                    }
                }

                if daemon.capabilities.discover {
                    discoverRows
                } else if (loadingPages || (!loadedPagesOnce && !landingPages.isEmpty)) && pageRows.isEmpty {
                    ProgressView()
                        .frame(maxWidth: .infinity, minHeight: 360)
                } else if pageRows.isEmpty && forYouTracks.isEmpty {
                    ContentUnavailableView {
                        Label("Nothing to Discover Yet", systemImage: "sparkles")
                    } actions: {
                        Button("Try Again") { attempt += 1 }
                    }
                    .frame(maxWidth: .infinity, minHeight: 360)
                }

                ForEach(landingPages, id: \.id) { page in
                    if let shelf = pageRows[page.id] {
                        CatalogShelfView(shelf: shelf, compact: true)
                    }
                }
            }
            .padding(.bottom, 24)
        }
    }

    /// Fetch every landing page concurrently so shelves resolve together without a sequential waterfall.
    private func loadPageRows() async {
        let landing = pages.filter(\.landing)
        guard !landing.isEmpty else {
            pageRows = [:]
            loadedPagesOnce = true
            return
        }
        guard let api = daemon.api else { return }
        loadingPages = true
        defer {
            loadingPages = false
            loadedPagesOnce = true
        }
        var collected: [String: CatalogShelf] = [:]
        var firstError: String?
        await withTaskGroup(of: (String, CatalogShelf?, String?).self) { group in
            for page in landing {
                let pageID = page.id
                let pageTitle = page.label.string
                group.addTask {
                    let request = Kopuz_V1_CatalogDetailRequest.with {
                        $0.kind = .page
                        $0.id = pageID
                    }
                    do {
                        let detail = try await api.getCatalogDetail(request)
                        guard var first = detail.shelves.first(where: { !$0.items.isEmpty }) else {
                            return (pageID, nil, nil)
                        }
                        first.title = pageTitle
                        first.clearStrapline()
                        first.moreRef = pageID
                        first.moreKind = .page
                        return (pageID, first, nil)
                    } catch {
                        let message = (!Task.isCancelled && !Daemon.cancelled(error)) ? Daemon.describe(error) : nil
                        return (pageID, nil, message)
                    }
                }
            }
            for await (pageID, shelf, errorText) in group {
                if let shelf { collected[pageID] = shelf }
                else if firstError == nil, let errorText { firstError = errorText }
            }
        }
        guard !Task.isCancelled else { return }
        if collected.isEmpty, let firstError {
            daemon.raise(Notice(level: .error, text: firstError))
        }
        pageRows = collected
    }

    private var pages: [Kopuz_V1_PageEntry] {
        daemon.capabilities.pages.filter { $0.label.value != "home" }
    }

    private var discoverRows: some View {
        Loadable(
            value: rows,
            error: error,
            isEmpty: { $0.mixes.isEmpty && $0.neverPlayed.isEmpty && $0.forgottenFavorites.isEmpty && forYouTracks.isEmpty && pageRows.isEmpty },
            empty: ("Nothing to Discover Yet", "sparkles"),
            retry: {
                error = nil
                attempt += 1
            }
        ) { rows in
            if !rows.mixes.isEmpty {
                CatalogShelfView(shelf: .with {
                    $0.title = String(localized: "Mixes for You")
                    $0.items = rows.mixes
                })
            }
            if !rows.neverPlayed.isEmpty {
                Shelf(
                    title: "Never Played",
                    tileWidth: 150,
                    hover: neverPlayedHover,
                    itemCount: rows.neverPlayed.count,
                    onTap: { index in
                        guard rows.neverPlayed.indices.contains(index) else { return }
                        let album = rows.neverPlayed[index]
                        shell.open(.album(id: album.id, title: album.title))
                    },
                    contextMenu: { index in
                        guard rows.neverPlayed.indices.contains(index) else { return (nil, nil, "") }
                        let album = rows.neverPlayed[index]
                        return (AnyView(AlbumMenu(id: album.id, title: album.title)), album.hasArtwork ? album.artwork : nil, album.title)
                    }
                ) {
                    ForEach(Array(rows.neverPlayed.enumerated()), id: \.element.id) { index, album in
                        Tile(
                            title: album.title,
                            subtitle: album.artist,
                            artwork: album.hasArtwork ? album.artwork : nil,
                            target: .album(album.id),
                            play: { Playback.shared.play(.album(album.id)) },
                            open: { shell.open(.album(id: album.id, title: album.title)) },
                            width: 150,
                            shelfHover: neverPlayedHover,
                            shelfIndex: index,
                            lazyMenu: { AnyView(AlbumMenu(id: album.id, title: album.title)) }
                        )
                    }
                }
            }
            if !rows.forgottenFavorites.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: "Forgotten Favorites")
                        .padding(.horizontal, 28)
                    TrackRows(tracks: Array(rows.forgottenFavorites.prefix(20)), oneClick: true) {
                        Playback.shared.playSong(rows.forgottenFavorites[$0], radio: daemon.capabilities.trackRadio)
                    }
                    .padding(.horizontal, 18)
                }
            }
        }
    }

    private func load() async {
        guard daemon.capabilities.discover, let api = daemon.api else {
            rows = nil
            forYouTracks = []
            error = nil
            return
        }
        async let mixTask = try? api.getForYou(.init()).outcome
        do {
            let loaded = try await api.getDiscoverRows(.init())
            let mixOutcome = await mixTask
            guard !Task.isCancelled else { return }
            rows = loaded
            if case .mix(let mix)? = mixOutcome {
                forYouTracks = mix.items
            } else {
                forYouTracks = []
            }
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), rows == nil {
                self.error = Daemon.describe(error)
            }
        }
    }

    private func refresh() async {
        refreshing = true
        defer { refreshing = false }
        if daemon.capabilities.discover {
            async let freshRows = daemon.perform { try await $0.refreshDiscoverRows(.init()) }
            async let freshMix = daemon.perform { try await $0.refreshForYou(.init()) }
            if let loaded = await freshRows { rows = loaded }
            if case .mix(let mix)? = await freshMix?.outcome {
                forYouTracks = mix.items
            }
        }
        await loadPageRows()
    }
}

/// Source pages as a flat capsule strip under Discover's header (no per-chip Liquid Glass).
private struct SourcePageChips: View {
    private var shell: Shell { .shared }
    let pages: [Kopuz_V1_PageEntry]

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(pages, id: \.id) { page in
                    FlatChipButton(title: page.label.string, symbol: page.icon.symbol) {
                        shell.open(.catalog(kind: .page, id: page.id, title: page.label.string))
                    }
                }
            }
            .padding(.vertical, 2)
        }
        .scrollIndicators(.never)
        .shelfOverflow()
    }
}
