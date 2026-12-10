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
    var numbered = false
    var showsAlbum = true
    /// Hairlines between rows, inset from the number or cover column, as Music draws album lists.
    var separators = false
    var remove: ((Int) -> Void)?
    var play: (Int) -> Void

    var body: some View {
        LazyVStack(spacing: 0) {
            ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                TrackRow(
                    track: track,
                    index: index,
                    numbered: numbered,
                    showsAlbum: showsAlbum,
                    separator: separators && index < tracks.count - 1,
                    remove: remove.map { remove in { remove(index) } }
                ) {
                    play(index)
                }
            }
        }
    }
}

struct TrackRow: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    let index: Int
    var numbered = false
    var showsAlbum = true
    var separator = false
    var remove: (() -> Void)?
    var play: () -> Void
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var current: Bool { daemon.track?.key == track.key }
    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
    /// The number column and the cover share one width so both kinds of list line up.
    private static let leadingWidth: CGFloat = 36

    var body: some View {
        HStack(spacing: 12) {
            leading
                .frame(width: Self.leadingWidth, height: Self.leadingWidth)
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .foregroundStyle(current ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    .lineLimit(1)
                Text(track.artist)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if showsAlbum {
                Text(track.album)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                .opacity(hovering || daemon.isFavorite(track.key) ? 1 : 0)
                .allowsHitTesting(hovering || daemon.isFavorite(track.key))
            Text(track.durationText)
                .font(.callout.monospacedDigit())
                .foregroundStyle(.secondary)
                .frame(minWidth: 40, alignment: .trailing)
            Menu {
                TrackMenu(track: track, play: play, remove: remove)
            } label: {
                Image(systemName: "ellipsis")
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 22, height: 22)
                    .contentShape(.rect)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("More")
            .opacity(hovering ? 1 : 0)
            .allowsHitTesting(hovering)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(hovering ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
        }
        .overlay(alignment: .bottom) {
            if separator && !hovering {
                Rectangle()
                    .fill(.separator)
                    .frame(height: 0.5)
                    .padding(.leading, 10 + Self.leadingWidth + 12)
                    .padding(.trailing, 10)
            }
        }
        .contentShape(.rect)
        .onHover { hovering = $0 }
        .onDisappear { hovering = false }
        .onTapGesture(count: 2, perform: play)
        .draggable(track.key)
        .contextMenu { TrackMenu(track: track, play: play, remove: remove) }
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: "Play", play)
    }

    private var playingNow: Bool { current && daemon.playing }

    /// Bars while this song plays, still bars while it is paused, a play or pause button on hover.
    @ViewBuilder
    private func indicator(onCover: Bool) -> some View {
        if hovering {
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
            if hovering || current {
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
                    if hovering || current {
                        Color.black.opacity(0.35)
                    }
                }
                .cover(Self.leadingWidth, radius: 5)
                .overlay { indicator(onCover: true) }
        }
    }
}

struct TrackMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    var play: () -> Void
    /// Set inside a playlist the source lets you edit, to offer removing the song from it.
    var remove: (() -> Void)?

    var body: some View {
        Button("Play", systemImage: "play", action: play)
        Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") {
            daemon.enqueue([track], next: true)
        }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            daemon.enqueue([track], next: false)
        }
        if daemon.capabilities.trackRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") {
                daemon.play(.trackRadio(track.key))
            }
        }
        Divider()
        let favorite = daemon.isFavorite(track.key)
        Button(favorite ? "Remove from Favorites" : "Add to Favorites", systemImage: favorite ? "heart.slash" : "heart") {
            daemon.setFavorite(track.key, !favorite)
        }
        if daemon.capabilities.playlists != .none {
            Menu("Add to Playlist", systemImage: "text.badge.plus") {
                Button("New Playlist…", systemImage: "plus") { shell.prompt = .newPlaylist([track]) }
                if !daemon.playlists.isEmpty { Divider() }
                ForEach(daemon.playlists, id: \.id) { playlist in
                    Button(playlist.name) { daemon.add([track], to: playlist) }
                }
            }
        }
        if let remove {
            Button("Remove from Playlist", systemImage: "minus.circle", role: .destructive, action: remove)
        }
        Divider()
        if !track.albumID.isEmpty {
            Button("Go to Album", systemImage: "square.stack") { shell.openAlbum(of: track) }
        }
        if track.credits.contains(where: { !$0.key.isEmpty }) {
            Button("Go to Artist", systemImage: "music.microphone") { shell.openArtist(of: track) }
        }
        if daemon.capabilities.editTags {
            Divider()
            Button("Edit Info…", systemImage: "info.circle") { shell.editing = track }
        }
        TrackExtras(track: track)
        PluginActionItems(place: .track, tracks: [track.key])
        Divider()
        Button("Copy Link", systemImage: "link") {
            let key = track.key
            Task {
                guard let link = await daemon.perform({ try await $0.getTrackWebUrl(.with { $0.key = key }) }) else { return }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(link.hasURL ? link.url : "\(track.artist) - \(track.title)", forType: .string)
            }
        }
    }
}

/// The caller passes `favorite` in rather than the button reading it from the daemon: a table
/// cell that observes the daemon on its own crashes SwiftUI's table coordinator when the table
/// is torn down during an update (AGGraphGetAttributeSubgraph precondition).
struct FavoriteButton: View {
    private var daemon: Daemon { .shared }
    let key: String
    let favorite: Bool

    var body: some View {
        Button {
            daemon.setFavorite(key, !favorite)
        } label: {
            Image(systemName: favorite ? "heart.fill" : "heart")
                .foregroundStyle(favorite ? AnyShapeStyle(.pink) : AnyShapeStyle(.secondary))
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
        .onHover { hovering in
            withAnimation(reduceMotion ? nil : .snappy(duration: 0.16)) { self.hovering = hovering }
        }
        .onDisappear { hovering = false }
        .modifier(TileMenu(menu: menu))
        .help(title)
    }

    private var card: some View {
        VStack(alignment: round ? .center : .leading, spacing: 2) {
            Artwork(ref: artwork, symbol: symbol)
                .overlay { Color.black.opacity(hovering ? 0.18 : 0) }
                .cover(radius: round ? 1000 : 8)
                .padding(.bottom, 6)
            Text(title)
                .font(.system(size: 13))
                .foregroundStyle(.primary)
                .lineLimit(1)
            if !subtitle.isEmpty {
                Text(subtitle)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .multilineTextAlignment(round ? .center : .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    /// The round buttons Music floats over a hovered cover: play bottom left, more bottom right.
    @ViewBuilder
    private var controls: some View {
        if hovering, !round, play != nil || menu != nil {
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .overlay(alignment: .bottomLeading) {
                    if let play {
                        Button(action: play) { CoverGlyph(symbol: "play.fill") }
                            .buttonStyle(.plain)
                            .help("Play")
                            .padding(8)
                    }
                }
                .overlay(alignment: .bottomTrailing) {
                    if let menu {
                        Menu { menu } label: { CoverGlyph(symbol: "ellipsis") }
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

/// A white glyph on a dark translucent disc, legible over any cover.
private struct CoverGlyph: View {
    let symbol: String

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: 13, weight: .bold))
            .foregroundStyle(.white)
            .frame(width: 30, height: 30)
            .background(.ultraThinMaterial, in: .circle)
            .background(.black.opacity(0.25), in: .circle)
            .environment(\.colorScheme, .dark)
            .contentShape(.circle)
    }
}

private struct TilePressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(configuration.isPressed ? 0.75 : 1)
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
    @ViewBuilder
    func shelfOverflow(margin: CGFloat = 28) -> some View {
        if #available(macOS 26.0, *) {
            contentMargins(.horizontal, margin, for: .scrollContent)
                .scrollClipDisabled()
        } else {
            contentMargins(.horizontal, margin, for: .scrollContent)
        }
    }
}

/// A titled, horizontally scrolling row of content, the way Music lays out its shelves.
struct Shelf<Content: View>: View {
    let title: LocalizedStringKey
    /// Opens the shelf's full page; the title then shows a chevron and becomes a link.
    var seeAll: (() -> Void)?
    @ViewBuilder var content: Content
    @State private var position = ScrollPosition(edge: .leading)
    @State private var metrics = Metrics()
    @State private var hovering = false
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
            header
                .padding(.horizontal, Self.margin)
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: 18) {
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
            .overlay { pager }
            .onHover { hovering = $0 }
        }
    }

    @ViewBuilder
    private var header: some View {
        if let seeAll {
            Button(action: seeAll) {
                HStack(alignment: .firstTextBaseline, spacing: 4) {
                    Text(title)
                    Image(systemName: "chevron.forward")
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .font(.title2.bold())
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(.isHeader)
        } else {
            Text(title)
                .font(.title2.bold())
                .accessibilityAddTraits(.isHeader)
        }
    }

    /// Offsets count from the resting position, so 0 is the first tile at the page margin.
    private var maxOffset: CGFloat { max(0, metrics.content + metrics.leading + metrics.trailing - metrics.visible) }
    private var canPageBack: Bool { metrics.offset > 1 }
    private var canPageForward: Bool { metrics.offset < maxOffset - 1 }

    /// Paging arrows at the shelf's edges, centred on the covers rather than the captions.
    private var pager: some View {
        HStack {
            pageButton("chevron.backward", label: "Previous Page", shown: canPageBack) { page(by: -1) }
            Spacer()
            pageButton("chevron.forward", label: "Next Page", shown: canPageForward) { page(by: 1) }
        }
        .padding(.horizontal, 6)
        .padding(.bottom, 40)
        .animation(reduceMotion ? nil : .snappy(duration: 0.18), value: hovering)
        .animation(reduceMotion ? nil : .snappy(duration: 0.18), value: canPageBack)
        .animation(reduceMotion ? nil : .snappy(duration: 0.18), value: canPageForward)
    }

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    private func pageButton(_ symbol: String, label: LocalizedStringKey, shown: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .semibold))
                .frame(width: 30, height: 30)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .glassCircle()
        .help(label)
        .accessibilityLabel(label)
        .opacity(hovering && shown ? 1 : 0)
        .allowsHitTesting(hovering && shown)
    }

    private func page(by direction: CGFloat) {
        let step = max(120, metrics.visible - metrics.leading - metrics.trailing)
        let target = min(maxOffset, max(0, metrics.offset + direction * step))
        withAnimation(reduceMotion ? nil : .smooth(duration: 0.35)) {
            position.scrollTo(x: target - metrics.leading)
        }
    }
}

/// A large page title with optional trailing controls, for pages without a header image.
struct PageHeader<Trailing: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(alignment: .center) {
            Text(title)
                .font(.largeTitle.bold())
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

/// Every button of a page's action row: one height, type, glyph size and padding. Play is the
/// one accent fill and the rest sit on glass. Prominent and tinted glass both lose their tint and
/// grey their label while the window is not key, which made Play read as disabled, so it takes a
/// solid fill and the label colours are set here.
struct ActionButtonStyle: ButtonStyle {
    static let height: CGFloat = 32
    static let spacing: CGFloat = 10
    var prominent = false
    /// An icon-only button: a circle of the row's height.
    var circle = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(ActionLabelStyle(iconOnly: circle))
            .font(.system(size: 13, weight: .semibold))
            .foregroundStyle(prominent ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .padding(.horizontal, circle ? 0 : 16)
            .frame(width: circle ? Self.height : nil, height: Self.height)
            .modifier(ActionButtonBacking(prominent: prominent))
            .contentShape(.capsule)
            .opacity(enabled ? (configuration.isPressed ? 0.75 : 1) : 0.4)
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
    let prominent: Bool

    func body(content: Content) -> some View {
        if prominent {
            content.background(Color.accentColor, in: .capsule)
        } else if #available(macOS 26.0, *) {
            content.glassEffect(.regular.interactive(), in: .capsule)
        } else {
            content.background(.quaternary, in: .capsule)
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
