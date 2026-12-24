import AppKit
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

/// The one song menu: a row's context menu, its "more" button, the queue, the player and a
/// selection all build it, so they cannot drift apart. With more than one song it acts on all
/// of them and leaves out what only makes sense for one.
struct TrackMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var hub: Hub { .shared }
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
            if let one, capabilities.trackRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") {
                    daemon.play(.trackRadio(one.key))
                }
            }
            if let one, capabilities.sonicPath {
                Button("Start Sonic Path Here", systemImage: "point.bottomleft.filled.forward.to.point.topright.scurvepath") {
                    SonicPathStart.shared.mark(one.key)
                }
                if SonicPathStart.shared.from != nil {
                    Button("Sonic Path to Here", systemImage: "point.bottomleft.forward.to.point.topright.filled.scurvepath") {
                        SonicPathStart.shared.finish(at: one.key)
                    }
                }
            }

            Divider()
            if capabilities.playlists != .none {
                AddToPlaylistMenu { tracks }
            }
            let favorite = keys.allSatisfy(daemon.isFavorite)
            Button(favorite ? "Remove from Favorites" : "Add to Favorites", systemImage: favorite ? "heart.slash" : "heart") {
                for key in keys { daemon.setFavorite(key, !favorite) }
            }
            if capabilities.ratings {
                RatingMenu(keys: keys)
            }
            if let catalog {
                CatalogMarkItems(actions: catalog.actions)
                CatalogRateItems(item: catalog)
            }
            if let one, capabilities.dontRecommend {
                Button("Don't Recommend", systemImage: "hand.thumbsdown") { dontRecommend(one) }
            }

            if capabilities.downloads || capabilities.ripAudio || hub.room != nil {
                Divider()
            }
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
            if hub.room != nil {
                Button("Add to Jam", systemImage: "person.2.wave.2") { hub.enqueue(keys) }
            }

            if let one {
                Divider()
                if one.credits.contains(where: { !$0.key.isEmpty }) {
                    Button("Go to Artist", systemImage: "music.microphone") { shell.openArtist(of: one) }
                }
                if !one.albumID.isEmpty {
                    Button("Go to Album", systemImage: "square.stack") { shell.openAlbum(of: one) }
                }
                Button("Copy Link", systemImage: "link") { daemon.copyTrackLink(one.key) }
                if capabilities.editTags {
                    Button("Edit Info…", systemImage: "info.circle") { shell.editing = one }
                } else {
                    Button("Get Info", systemImage: "info.circle") { TagSheets.shared.sheet = .info(one) }
                }
            } else if tracks.count > 1, capabilities.editTags {
                Divider()
                Button("Edit Info…", systemImage: "info.circle") { TagSheets.shared.sheet = .batch(tracks) }
            }
            PluginActionItems(place: .track, tracks: keys)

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
    var title: LocalizedStringKey = "Add to Playlist"
    let tracks: () async -> [Track]

    var body: some View {
        Menu(title, systemImage: "text.badge.plus") {
            Button("New Playlist…", systemImage: "plus") {
                Task {
                    let picked = await tracks()
                    if !picked.isEmpty { shell.prompt = .newPlaylist(picked) }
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
            for key in keys {
                guard await daemon.perform({ try await $0.setStarRating(.with {
                    $0.key = key
                    $0.stars = stars
                }) }) != nil else { return }
            }
        }
    }
}

/// Like and dislike for a source's own item. A playlist or album whose like is its save is left
/// to the save item, so one action is not offered twice.
struct CatalogRateItems: View {
    private var daemon: Daemon { .shared }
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
            let rating = actions.hasRating ? actions.rating : .none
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
    private var shell: Shell { .shared }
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
        PinItem(pin: .init(kind: .album, id: id, name: title))
        if capabilities.editTags {
            ArtworkActions(target: .with { $0.album = id }, removable: true)
        }
        if capabilities.playlists != .none {
            Divider()
            AddToPlaylistMenu { await songs() }
                .disabled(tracks?.isEmpty == true)
        }
        let hasDownloads = capabilities.downloads && (tracks.map { !$0.isEmpty } ?? true)
        if hasDownloads || capabilities.ripAudio || Hub.shared.room != nil {
            Divider()
        }
        if let tracks {
            DownloadItems(tracks: tracks, title: "Download")
        } else if capabilities.downloads {
            Button("Download", systemImage: "arrow.down.circle") {
                Task { daemon.download(await songs().filter { !$0.offline }.map(\.key)) }
            }
            Button("Remove Download", systemImage: "arrow.down.circle.dotted") {
                Task {
                    guard let songs = await daemon.albumTracks(id) else { return }
                    let kept = songs.filter(\.offline).map(\.key)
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
        if Hub.shared.room != nil {
            Button("Add to Jam", systemImage: "person.2.wave.2") {
                Task { Hub.shared.enqueue(await songs().map(\.key)) }
            }
            .disabled(tracks?.isEmpty == true)
        }
        PluginActionItems(place: .album, tracks: keys, album: id)
        Divider()
        Button("Copy Link", systemImage: "link") {
            Task { daemon.copyAlbumLink(id, firstSong: await songs().first?.key) }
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
        PinItem(pin: .init(kind: .artist, id: key, name: name ?? key))
        if capabilities.editTags {
            ArtworkActions(target: .with { $0.artistKey = key })
        }
        Button("Refresh Artist Artwork", systemImage: "arrow.clockwise") {
            Task { _ = await daemon.perform { [key] in try await $0.refreshArtistArtwork(.with { $0.keys = [key]; $0.force = true }) } }
        }
        if let tracks, !tracks.isEmpty, capabilities.downloads {
            Divider()
            DownloadItems(tracks: tracks, title: "Download All")
        }
        if let remote, remote.hasWebURL, let url = URL(string: remote.webURL) {
            Divider()
            ShareLink(item: url)
            Button("Copy Link", systemImage: "link") { daemon.copyLink(url.absoluteString) }
        }
        PluginActionItems(place: .artist, tracks: keys, artist: key)
    }

    private func songs() async -> [Track] {
        if let tracks { return tracks }
        return await daemon.artistTracks(key) ?? []
    }
}

/// Rename and delete for a playlist folder, on its sidebar row.
struct FolderMenu: View {
    private var daemon: Daemon { .shared }
    let folder: Kopuz_V1_PlaylistFolderInfo

    var body: some View {
        PinItem(pin: .init(kind: .folder, id: folder.id, name: folder.name))
        Divider()
        Button("Rename Folder…", systemImage: "pencil", action: rename)
        Divider()
        Button("Delete Folder…", systemImage: "trash", role: .destructive, action: delete)
    }

    private func rename() {
        let alert = NSAlert()
        alert.messageText = String(localized: "Rename Folder")
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 240, height: 24))
        field.stringValue = folder.name
        field.placeholderString = String(localized: "Folder Name")
        alert.accessoryView = field
        alert.addButton(withTitle: String(localized: "Rename"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let name = field.stringValue.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, name != folder.name else { return }
        let id = folder.id
        Task {
            _ = await daemon.perform { try await $0.renamePlaylistFolder(.with {
                $0.id = id
                $0.name = name
            }) }
            await daemon.loadPlaylists()
        }
    }

    private func delete() {
        let alert = NSAlert()
        alert.messageText = String(localized: "Delete \u{201C}\(folder.name)\u{201D}?")
        alert.informativeText = String(localized: "The playlists in it are kept.")
        alert.addButton(withTitle: String(localized: "Delete"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let id = folder.id
        Task {
            if await daemon.perform({ try await $0.deletePlaylistFolder(.with { $0.id = id }) }) != nil {
                Shell.shared.leave(.playlistFolder(id))
            }
            await daemon.loadPlaylists()
        }
    }
}

extension Shell {
    /// Take a page off the stack once what it showed is deleted.
    func leave(_ route: Route) {
        path = path.filter { $0 != route }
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

    func removeDownloads(_ keys: [String]) {
        guard !keys.isEmpty else { return }
        Task {
            for key in keys {
                guard await perform({ try await $0.removeDownload(.with { $0.key = key }) }) != nil else { return }
            }
            raise(Notice(level: .info, text: String(localized: "Removed \(counted(keys.count, "download"))")))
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

    /// Ask, then delete the songs' files; a single song is named, several are counted.
    func confirmDelete(_ tracks: [Track]) {
        guard !tracks.isEmpty else { return }
        let alert = NSAlert()
        alert.messageText = tracks.count == 1
            ? String(localized: "Delete \u{201C}\(tracks[0].title)\u{201D} from Disk?")
            : String(localized: "Delete \(counted(tracks.count, "song")) from Disk?")
        alert.informativeText = String(localized: "This can't be undone.")
        alert.addButton(withTitle: String(localized: "Delete"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let keys = tracks.map(\.key)
        Task {
            _ = await perform { try await $0.deleteTracks(.with {
                $0.keys = keys
                $0.fromDisk = true
            }) }
        }
    }

    /// Ask, then delete an album's files, or drop it from the cache where the source cannot
    /// delete; leave its page once it is gone.
    func confirmDeleteAlbum(id: String, title: String) {
        let fromDisk = capabilities.deleteFromDisk
        let alert = NSAlert()
        alert.messageText = fromDisk
            ? String(localized: "Delete \u{201C}\(title)\u{201D}?")
            : String(localized: "Remove \u{201C}\(title)\u{201D} from the Cache?")
        alert.informativeText = fromDisk
            ? String(localized: "Its files are deleted from disk. This can't be undone.")
            : String(localized: "It stays at the source.")
        alert.addButton(withTitle: fromDisk ? String(localized: "Delete") : String(localized: "Remove"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        Task {
            let done = await perform { try await $0.deleteAlbum(.with {
                $0.id = id
                $0.fromDisk = fromDisk
            }) }
            let shell = Shell.shared
            if done != nil, case .album(let shown, _)? = shell.path.last, shown == id { shell.path.removeLast() }
        }
    }
}
