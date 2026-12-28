import KopuzProto
import SwiftUI

/// What a song list can do to its own rows. A row's menu offers each only where its list
/// carries it out, the way GPUI's `TrackActions` scope the list verbs.
struct RowEdits {
    var moveUp: (() -> Void)?
    var moveDown: (() -> Void)?
    var remove: (() -> Void)?
    var removeTitle: LocalizedStringKey = "Remove from Playlist"
    /// Deleting the songs' files, offered where the source deletes from disk.
    var delete = false
}

/// Local optimistic cache for catalog Like/Dislike mutations so reopened menus stay in sync.
@MainActor @Observable
final class CatalogRatings {
    static let shared = CatalogRatings()
    private var overrides: [String: Kopuz_V1_Rating] = [:]

    func rating(for actions: Kopuz_V1_CatalogActions) -> Kopuz_V1_Rating {
        if actions.hasRateRef, let cached = overrides[actions.rateRef] { return cached }
        return actions.hasRating ? actions.rating : .none
    }

    func set(_ rating: Kopuz_V1_Rating, for ref: String) {
        overrides[ref] = rating
    }
}

/// The one song menu: a row's context menu, its "more" button, the queue, the player and a
/// selection all build it, so they cannot drift apart. With more than one song it acts on all
/// of them and leaves out what only makes sense for one.
struct TrackMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var hub: Hub { .shared }
    @Environment(\.openWindow) private var openWindow
    let tracks: [Track]
    var play: (() -> Void)?
    var edits = RowEdits()
    /// A song a source's catalog listed, carrying its like, save and history refs.
    var catalog: CatalogItem?

    init(tracks: [Track], play: (() -> Void)? = nil, edits: RowEdits = RowEdits(), catalog: CatalogItem? = nil) {
        self.tracks = tracks
        self.play = play
        self.edits = edits
        self.catalog = catalog
    }

    init(track: Track, play: (() -> Void)?, edits: RowEdits = RowEdits(), catalog: CatalogItem? = nil) {
        self.init(tracks: [track], play: play, edits: edits, catalog: catalog)
    }

    var body: some View {
        let capabilities = daemon.capabilities
        let one = tracks.count == 1 ? tracks.first : nil
        let keys = tracks.map(\.key)
        if !tracks.isEmpty {
            if let play {
                Button("Play", systemImage: "play", action: play)
            }
            Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") {
                daemon.enqueue(tracks, next: true)
            }
            Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                daemon.enqueue(tracks, next: false)
            }

            Divider()
            if capabilities.playlists != .none {
                AddToPlaylistMenu { tracks }
            }
            let favorite = keys.allSatisfy(daemon.isFavorite)
            Button(favorite ? "Remove from Favorites" : "Add to Favorites", systemImage: favorite ? "heart.slash" : "heart") {
                daemon.setFavorites(keys, !favorite)
            }
            if capabilities.ratings {
                RatingMenu(keys: keys)
            }
            if let catalog {
                CatalogMarkItems(actions: catalog.actions)
                CatalogRateItems(item: catalog)
            }

            if let one {
                let hasNav = one.credits.contains(where: { !$0.key.isEmpty }) || !one.albumID.isEmpty
                Divider()
                if one.credits.contains(where: { !$0.key.isEmpty }) {
                    Button("Go to Artist", systemImage: "music.microphone") {
                        openWindow(id: "main")
                        shell.openArtist(of: one)
                    }
                }
                if !one.albumID.isEmpty {
                    Button("Go to Album", systemImage: "square.stack") {
                        openWindow(id: "main")
                        shell.openAlbum(of: one)
                    }
                }
                if hasNav { Divider() }
                if capabilities.editTags {
                    Button("Edit Info…", systemImage: "info.circle") {
                        openWindow(id: "main")
                        shell.editing = one
                    }
                } else {
                    Button("Get Info", systemImage: "info.circle") {
                        openWindow(id: "main")
                        TagSheets.shared.sheet = .info(one)
                    }
                }
            } else if tracks.count > 1, capabilities.editTags {
                Divider()
                Button("Edit Info…", systemImage: "info.circle") {
                    openWindow(id: "main")
                    TagSheets.shared.sheet = .batch(tracks)
                }
            }

            let hasRadio = one != nil && (capabilities.trackRadio || capabilities.sonicPath || capabilities.dontRecommend)
            let hasOfflineOrShare = capabilities.downloads || capabilities.ripAudio || hub.room != nil || one != nil
            if hasRadio || hasOfflineOrShare {
                Divider()
            }
            if let one, hasRadio {
                let canFinishPath = capabilities.sonicPath && SonicPathStart.shared.from != nil && SonicPathStart.shared.from != one.key
                let radioCount = (capabilities.trackRadio ? 1 : 0)
                    + (capabilities.sonicPath ? 1 : 0)
                    + (canFinishPath ? 1 : 0)
                    + (capabilities.dontRecommend ? 1 : 0)
                if radioCount == 1 {
                    if capabilities.trackRadio {
                        Button("Start Station", systemImage: "dot.radiowaves.left.and.right") {
                            daemon.play(.trackRadio(one.key))
                        }
                    } else if capabilities.sonicPath {
                        Button("Start Sonic Path Here", systemImage: "point.bottomleft.filled.forward.to.point.topright.scurvepath") {
                            SonicPathStart.shared.mark(one.key)
                        }
                    } else if capabilities.dontRecommend {
                        Button("Don't Recommend", systemImage: "hand.thumbsdown") { dontRecommend(one) }
                    }
                } else {
                    Menu("Radio & Discovery", systemImage: "dot.radiowaves.left.and.right") {
                        if capabilities.trackRadio {
                            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") {
                                daemon.play(.trackRadio(one.key))
                            }
                        }
                        if capabilities.sonicPath {
                            Button("Start Sonic Path Here", systemImage: "point.bottomleft.filled.forward.to.point.topright.scurvepath") {
                                SonicPathStart.shared.mark(one.key)
                            }
                            if canFinishPath {
                                Button("Sonic Path to Here", systemImage: "point.bottomleft.forward.to.point.topright.filled.scurvepath") {
                                    SonicPathStart.shared.finish(at: one.key)
                                }
                            }
                        }
                        if capabilities.dontRecommend {
                            if capabilities.trackRadio || capabilities.sonicPath { Divider() }
                            Button("Don't Recommend", systemImage: "hand.thumbsdown") { dontRecommend(one) }
                        }
                    }
                }
            }
            if hasOfflineOrShare {
                if capabilities.downloads || capabilities.ripAudio {
                    Menu("Offline & Files", systemImage: "arrow.down.circle") {
                        if capabilities.downloads {
                            if tracks.allSatisfy(\.offline) {
                                Button("Remove Download", systemImage: "arrow.down.circle.dotted") { daemon.removeDownloads(keys) }
                            } else {
                                Button("Download", systemImage: "arrow.down.circle") {
                                    daemon.download(tracks.filter { !$0.offline }.map(\.key))
                                }
                            }
                        }
                        if capabilities.ripAudio {
                            Button("Save Audio To…", systemImage: "square.and.arrow.down") { daemon.ripAudio(keys) }
                        }
                    }
                }
                if hub.room != nil {
                    Button("Add to Jam", systemImage: "person.2.wave.2") { hub.enqueue(keys) }
                }
                if let one {
                    Button("Copy Link", systemImage: "link") { daemon.copyTrackLink(one.key) }
                }
            }

            let pluginActions = Plugins.shared.actions(for: .track)
            if !pluginActions.isEmpty {
                Divider()
                PluginActionItems(place: .track, tracks: keys)
            }

            if edits.moveUp != nil || edits.moveDown != nil {
                Divider()
                if let moveUp = edits.moveUp {
                    Button("Move Up", systemImage: "chevron.up", action: moveUp)
                }
                if let moveDown = edits.moveDown {
                    Button("Move Down", systemImage: "chevron.down", action: moveDown)
                }
            }
            let history = catalog.map { CatalogHistoryItem.offered($0) } ?? false
            let deletes = edits.delete && capabilities.deleteFromDisk
            if edits.remove != nil || history || deletes {
                Divider()
                if let remove = edits.remove {
                    Button(edits.removeTitle, systemImage: "minus.circle", action: remove)
                }
                if let catalog, history {
                    CatalogHistoryItem(item: catalog)
                }
                if deletes {
                    Button("Delete from Disk…", systemImage: "trash", role: .destructive) {
                        daemon.confirmDelete(tracks)
                    }
                }
            }
        }
    }

    private func dontRecommend(_ track: Track) {
        let key = track.key
        Task {
            if await daemon.perform({ try await $0.dontRecommend(.with { $0.key = key }) }) != nil {
                if daemon.track?.key == key { daemon.next() }
                daemon.raise(Notice(level: .info, text: String(localized: "You'll hear less like this")))
            }
        }
    }
}

/// Add songs to one of the library's playlists, or to a new one. `tracks` is asked for only when
/// a playlist is picked, so an album or artist menu need not load its songs to open.
struct AddToPlaylistMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.openWindow) private var openWindow
    var title: LocalizedStringKey = "Add to Playlist"
    let tracks: () async -> [Track]

    var body: some View {
        Menu(title, systemImage: "text.badge.plus") {
            Button("New Playlist…", systemImage: "plus") {
                Task {
                    let picked = await tracks()
                    if !picked.isEmpty {
                        openWindow(id: "main")
                        shell.prompt = .newPlaylist(picked)
                    }
                }
            }
            if !daemon.playlists.isEmpty { Divider() }
            ForEach(daemon.playlists, id: \.id) { playlist in
                Button(playlist.name) {
                    Task {
                        let picked = await tracks()
                        if !picked.isEmpty { daemon.add(picked, to: playlist) }
                    }
                }
            }
        }
    }
}

private struct RatingMenu: View {
    private var daemon: Daemon { .shared }
    let keys: [String]

    var body: some View {
        Menu("Rating", systemImage: "star") {
            ForEach(1...5, id: \.self) { stars in
                Button(String(repeating: "\u{2605}", count: stars)) { rate(UInt32(stars)) }
            }
            Divider()
            Button("Clear Rating") { rate(0) }
        }
    }

    private func rate(_ stars: UInt32) {
        let keys = keys
        Task {
            guard let api = daemon.api else { return }
            var failed = 0
            var firstError: String?
            for key in keys {
                do {
                    _ = try await api.setStarRating(.with {
                        $0.key = key
                        $0.stars = stars
                    })
                } catch {
                    if Task.isCancelled || Daemon.cancelled(error) { return }
                    failed += 1
                    if firstError == nil { firstError = Daemon.describe(error) }
                }
            }
            if failed > 0 {
                let message = failed == keys.count
                    ? (firstError ?? String(localized: "Couldn't update rating"))
                    : String(localized: "Couldn't update \(counted(failed, "song"))")
                daemon.raise(Notice(level: .error, text: message))
            }
        }
    }
}

/// Like and dislike for a source's own item. A playlist or album whose like is its save is left
/// to the save item, so one action is not offered twice.
struct CatalogRateItems: View {
    private var daemon: Daemon { .shared }
    private var ratings: CatalogRatings { .shared }
    let item: CatalogItem
    var changed: () -> Void = {}

    @MainActor static func offered(_ actions: Kopuz_V1_CatalogActions) -> Bool {
        let capabilities = Daemon.shared.capabilities
        return actions.hasRateRef && capabilities.rate
            && !(capabilities.save && actions.hasSaveRef && actions.rateRef == actions.saveRef)
    }

    var body: some View {
        let actions = item.actions
        if Self.offered(actions) {
            let rating = ratings.rating(for: actions)
            Button(rating == .like ? "Remove Like" : "Like", systemImage: rating == .like ? "hand.thumbsup.fill" : "hand.thumbsup") {
                rate(rating == .like ? .none : .like)
            }
            Button(rating == .dislike ? "Remove Dislike" : "Dislike", systemImage: rating == .dislike ? "hand.thumbsdown.fill" : "hand.thumbsdown") {
                rate(rating == .dislike ? .none : .dislike)
            }
        }
    }

    private func rate(_ rating: Kopuz_V1_Rating) {
        let ref = item.actions.rateRef
        Task {
            if await daemon.perform({ try await $0.rate(.with {
                $0.itemRef = ref
                $0.rating = rating
            }) }) != nil {
                ratings.set(rating, for: ref)
                let text = switch rating {
                case .like: String(localized: "Added to Your Likes")
                case .dislike: String(localized: "Marked as Disliked")
                default: String(localized: "Rating Removed")
                }
                daemon.raise(Notice(level: .info, text: text))
                changed()
            }
        }
    }
}

/// Take an item out of the source's listening history.
struct CatalogHistoryItem: View {
    private var daemon: Daemon { .shared }
    let item: CatalogItem
    var changed: () -> Void = {}

    @MainActor static func offered(_ item: CatalogItem) -> Bool {
        item.actions.hasHistoryToken && Daemon.shared.capabilities.removeFromHistory
    }

    var body: some View {
        if Self.offered(item) {
            Button("Remove from History", systemImage: "clock.arrow.trianglehead.counterclockwise.rotate.90") {
                let token = item.actions.historyToken
                Task {
                    if await daemon.perform({ try await $0.removeFromHistory(.with { $0.token = token }) }) != nil {
                        daemon.raise(Notice(level: .info, text: String(localized: "Removed from History")))
                        changed()
                    }
                }
            }
        }
    }
}

/// The one album menu, for a tile and for the album page's "more" button. `tracks` is what the
/// page has loaded; a tile leaves it out and the songs are read when an item needs them.
struct AlbumMenu: View {
    private var daemon: Daemon { .shared }
    let id: String
    let title: String
    var tracks: [Track]?
    /// Off where Play and Shuffle already sit beside the menu as buttons.
    var playback = true

    var body: some View {
        let capabilities = daemon.capabilities
        let keys = (tracks ?? []).map(\.key)
        if playback {
            Button("Play", systemImage: "play") { Playback.shared.play(.album(id)) }
            Button("Shuffle", systemImage: "shuffle") { Playback.shared.play(.album(id), shuffle: true) }
        }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            Task { daemon.enqueue(await songs(), next: false) }
        }
        .disabled(tracks?.isEmpty == true)
        if capabilities.albumRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(id)) }
        }
        Divider()
        if capabilities.playlists != .none {
            AddToPlaylistMenu { await songs() }
                .disabled(tracks?.isEmpty == true)
        }
        PinItem(pin: .init(kind: .album, id: id, name: title))

        let hasDownloads = capabilities.downloads && (tracks.map { !$0.isEmpty } ?? true)
        Divider()
        if hasDownloads || capabilities.ripAudio {
            Menu("Offline & Files", systemImage: "arrow.down.circle") {
                if let tracks {
                    DownloadItems(tracks: tracks, title: "Download")
                } else if capabilities.downloads {
                    Button("Download", systemImage: "arrow.down.circle") {
                        Task {
                            guard let loaded = await daemon.albumTracks(id) else { return }
                            let missing = loaded.filter { !$0.offline }.map(\.key)
                            if missing.isEmpty {
                                daemon.raise(Notice(level: .info, text: String(localized: "Album is already downloaded")))
                            } else {
                                daemon.download(missing)
                            }
                        }
                    }
                    Button("Remove Downloads", systemImage: "arrow.down.circle.dotted") {
                        Task {
                            guard let loaded = await daemon.albumTracks(id) else { return }
                            let kept = loaded.filter(\.offline).map(\.key)
                            if kept.isEmpty {
                                daemon.raise(Notice(level: .info, text: String(localized: "No downloaded songs to remove")))
                            } else {
                                daemon.removeDownloads(kept)
                            }
                        }
                    }
                }
                if capabilities.ripAudio {
                    Button("Save Audio To…", systemImage: "square.and.arrow.down") {
                        Task { daemon.ripAudio(await songs().map(\.key)) }
                    }
                    .disabled(tracks?.isEmpty == true)
                }
            }
        }
        if capabilities.editTags {
            Menu("Artwork", systemImage: "photo") {
                ArtworkActions(target: .with { $0.album = id }, removable: true)
            }
        }
        if Hub.shared.room != nil {
            Button("Add to Jam", systemImage: "person.2.wave.2") {
                Task { Hub.shared.enqueue(await songs().map(\.key)) }
            }
            .disabled(tracks?.isEmpty == true)
        }
        Button("Copy Link", systemImage: "link") {
            Task { daemon.copyAlbumLink(id, firstSong: await songs().first?.key) }
        }
        if !Plugins.shared.actions(for: .album).isEmpty {
            Divider()
            PluginActionItems(place: .album, tracks: keys, album: id)
        }
        Divider()
        let fromDisk = capabilities.deleteFromDisk
        Button(fromDisk ? "Delete Album…" : "Remove from Cache…", systemImage: "trash", role: .destructive) {
            daemon.confirmDeleteAlbum(id: id, title: title)
        }
    }

    private func songs() async -> [Track] {
        if let tracks { return tracks }
        return await daemon.albumTracks(id) ?? []
    }
}

/// The one artist menu, for a tile and for the artist page's "more" button. `remote` is the
/// source's own profile of the artist, which the page reads for its mix and link.
struct ArtistMenu: View {
    private var daemon: Daemon { .shared }
    let key: String
    var name: String?
    var tracks: [Track]?
    var remote: Kopuz_V1_CatalogDetail?
    var playback = true

    var body: some View {
        let capabilities = daemon.capabilities
        let keys = (tracks ?? []).map(\.key)
        if playback {
            Button("Play", systemImage: "play") { Playback.shared.play(.artist(key)) }
            Button("Shuffle", systemImage: "shuffle") { Playback.shared.play(.artist(key), shuffle: true) }
        }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            Task { daemon.enqueue(await songs(), next: false) }
        }
        .disabled(tracks?.isEmpty == true)
        if capabilities.artistRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.artistRadio(key)) }
        }
        if let remote, remote.hasMixRadio {
            Button("Start Mix", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(remote.mixRadio)) }
        }
        Divider()
        PinItem(pin: .init(kind: .artist, id: key, name: name ?? fluent("artists")))
        Menu("Artwork", systemImage: "photo") {
            if capabilities.editTags {
                ArtworkActions(target: .with { $0.artistKey = key })
                Divider()
            }
            Button("Refresh Artist Artwork", systemImage: "arrow.clockwise") {
                Task {
                    if await daemon.perform({ [key] in try await $0.refreshArtistArtwork(.with { $0.keys = [key]; $0.force = true }) }) != nil {
                        daemon.raise(Notice(level: .info, text: String(localized: "Refreshing artist artwork…")))
                    }
                }
            }
        }
        if capabilities.downloads && (tracks.map { !$0.isEmpty } ?? true) {
            Divider()
            if let tracks {
                DownloadItems(tracks: tracks, title: "Download All")
            } else {
                Button("Download All", systemImage: "arrow.down.circle") {
                    Task {
                        let missing = (await songs()).filter { !$0.offline }.map(\.key)
                        if missing.isEmpty {
                            daemon.raise(Notice(level: .info, text: String(localized: "All songs are already downloaded")))
                        } else {
                            daemon.download(missing)
                        }
                    }
                }
            }
        }
        if let remote, remote.hasWebURL, let url = URL(string: remote.webURL) {
            Divider()
            ShareLink(item: url)
            Button("Copy Link", systemImage: "link") { daemon.copyLink(url.absoluteString) }
        }
        if !Plugins.shared.actions(for: .artist).isEmpty {
            Divider()
            PluginActionItems(place: .artist, tracks: keys, artist: key)
        }
    }

    private func songs() async -> [Track] {
        if let tracks { return tracks }
        return await daemon.artistTracks(key) ?? []
    }
}

/// Rename and delete for a playlist folder, on its sidebar row.
struct FolderMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let folder: Kopuz_V1_PlaylistFolderInfo

    var body: some View {
        PinItem(pin: .init(kind: .folder, id: folder.id, name: folder.name))
        Divider()
        Button("Rename Folder…", systemImage: "pencil") {
            shell.folderPrompt = .rename(folder)
        }
        Divider()
        Button("Delete Folder…", systemImage: "trash", role: .destructive) {
            let id = folder.id
            ConfirmCenter.shared.ask(
                String(localized: "Delete \u{201C}\(folder.name)\u{201D}?"),
                message: String(localized: "The playlists in it are kept."),
                confirmTitle: String(localized: "Delete"),
                destructive: true
            ) {
                Task {
                    if await daemon.perform({ try await $0.deletePlaylistFolder(.with { $0.id = id }) }) != nil {
                        Shell.shared.leavePlaylistFolder(id: id)
                    }
                    await daemon.loadPlaylists()
                }
            }
        }
    }
}

extension Daemon {
    /// An album's songs; nil after saying why when they cannot be read.
    func albumTracks(_ id: String) async -> [Track]? {
        await songs { api, page in
            let answer = try await api.getAlbumTracks(.with {
                $0.id = id
                $0.page = page
            })
            return (answer.items, answer.total)
        }
    }

    func artistTracks(_ key: String) async -> [Track]? {
        await songs { api, page in
            let answer = try await api.getArtistTracks(.with {
                $0.key = key
                $0.page = page
            })
            return (answer.items, answer.total)
        }
    }

    private func songs(_ fetch: (KopuzClient, Kopuz_V1_Page) async throws -> ([Track], UInt32)) async -> [Track]? {
        guard let api else { return nil }
        do {
            return try await readAll { page in try await fetch(api, page) }
        } catch {
            if !Task.isCancelled, !Self.cancelled(error) {
                raise(Notice(level: .error, text: Self.describe(error)))
            }
            return nil
        }
    }

    /// Update favorites for a batch of tracks in one serialized task with a single summary on error.
    func setFavorites(_ keys: [String], _ favorite: Bool) {
        guard !keys.isEmpty, api != nil else { return }
        if keys.count == 1, let key = keys.first {
            setFavorite(key, favorite)
            return
        }
        applyFavoritesOptimistic(keys, favorite)
        Task {
            guard let api else { return }
            var failed = 0
            var firstError: String?
            for key in keys {
                do {
                    _ = try await api.setFavorite(.with {
                        $0.key = key
                        $0.favorite = favorite
                    })
                } catch {
                    if Task.isCancelled || Self.cancelled(error) { return }
                    failed += 1
                    if firstError == nil { firstError = Self.describe(error) }
                }
            }
            if failed > 0 {
                let message = failed == keys.count
                    ? (firstError ?? String(localized: "Couldn't update favorites"))
                    : String(localized: "Couldn't update \(counted(failed, "song"))")
                raise(Notice(level: .error, text: message))
                await reloadFavorites()
            }
        }
    }

    func removeDownloads(_ keys: [String]) {
        guard !keys.isEmpty else { return }
        Task {
            guard let api else { return }
            var removed = 0
            var failed = 0
            var firstError: String?
            for key in keys {
                do {
                    _ = try await api.removeDownload(.with { $0.key = key })
                    removed += 1
                } catch {
                    if Task.isCancelled || Self.cancelled(error) { return }
                    failed += 1
                    if firstError == nil { firstError = Self.describe(error) }
                }
            }
            if failed == 0 {
                raise(Notice(level: .info, text: String(localized: "Removed \(counted(removed, "download"))")))
            } else if removed == 0 {
                raise(Notice(level: .error, text: firstError ?? String(localized: "Couldn't remove downloads")))
            } else {
                raise(Notice(level: .error, text: String(localized: "Removed \(counted(removed, "download")); \(counted(failed, "download")) failed")))
            }
        }
    }

    func copyTrackLink(_ key: String) {
        Task {
            guard let page = await perform({ try await $0.getTrackWebUrl(.with { $0.key = key }) }) else { return }
            if page.hasURL {
                copyLink(page.url)
            } else {
                raise(Notice(level: .error, text: fluent("share_no_page")))
            }
        }
    }

    /// Confirm via window-attached SwiftUI dialog, then delete the songs' files.
    func confirmDelete(_ tracks: [Track]) {
        guard !tracks.isEmpty else { return }
        let title = tracks.count == 1
            ? String(localized: "Delete \u{201C}\(tracks[0].title)\u{201D} from Disk?")
            : String(localized: "Delete \(counted(tracks.count, "song")) from Disk?")
        let keys = tracks.map(\.key)
        ConfirmCenter.shared.ask(
            title,
            message: String(localized: "This can't be undone."),
            confirmTitle: String(localized: "Delete"),
            destructive: true
        ) {
            Task {
                _ = await self.perform { try await $0.deleteTracks(.with {
                    $0.keys = keys
                    $0.fromDisk = true
                }) }
            }
        }
    }

    /// Confirm via window-attached SwiftUI dialog, then delete an album's files or drop it from cache.
    func confirmDeleteAlbum(id: String, title: String) {
        let fromDisk = capabilities.deleteFromDisk
        let heading = fromDisk
            ? String(localized: "Delete \u{201C}\(title)\u{201D}?")
            : String(localized: "Remove \u{201C}\(title)\u{201D} from the Cache?")
        let message = fromDisk
            ? String(localized: "Its files are deleted from disk. This can't be undone.")
            : String(localized: "It stays at the source.")
        let actionTitle = fromDisk ? String(localized: "Delete") : String(localized: "Remove")
        ConfirmCenter.shared.ask(
            heading,
            message: message,
            confirmTitle: actionTitle,
            destructive: true
        ) {
            Task {
                let done = await self.perform { try await $0.deleteAlbum(.with {
                    $0.id = id
                    $0.fromDisk = fromDisk
                }) }
                if done != nil {
                    Shell.shared.leaveAlbum(id: id)
                }
            }
        }
    }
}
