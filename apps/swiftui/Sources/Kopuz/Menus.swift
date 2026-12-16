import AppKit
import KopuzProto
import SwiftUI

/// What a song list can do to its own rows. A row's menu offers each only where its list
/// carries it out, the way GPUI's `TrackActions` scope the list verbs.
struct RowEdits {
    var moveUp: (() -> Void)?
    var moveDown: (() -> Void)?
    var remove: (() -> Void)?
    var removeTitle: String = fluent("remove_from_playlist")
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
            if tracks.count > 1 { Text("\(tracks[0].title) +\(tracks.count - 1)") }
            if let play {
                Button(fluent("play"), systemImage: "play", action: play)
            }
            Button(fluent("play_next"), systemImage: "text.line.first.and.arrowtriangle.forward") {
                daemon.enqueue(tracks, next: true)
            }
            Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
                daemon.enqueue(tracks, next: false)
            }
            if let one, capabilities.trackRadio {
                Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") {
                    daemon.play(.trackRadio(one.key))
                }
            }
            if let one, capabilities.sonicPath {
                Button(Strings.label("sonic_path_start", "Start Sonic Path Here"), systemImage: "point.bottomleft.filled.forward.to.point.topright.scurvepath") {
                    SonicPathStart.shared.mark(one.key)
                }
                if SonicPathStart.shared.from != nil {
                    Button(Strings.label("sonic_path_end", "Sonic Path to Here"), systemImage: "point.bottomleft.forward.to.point.topright.filled.scurvepath") {
                        SonicPathStart.shared.finish(at: one.key)
                    }
                }
            }

            Divider()
            if capabilities.playlists != .none {
                AddToPlaylistMenu { tracks }
            }
            let favorite = keys.allSatisfy(daemon.isFavorite)
            Button(favorite ? fluent("remove_from_favorites") : fluent("add_to_favorites"), systemImage: favorite ? "heart.slash" : "heart") {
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
                Button(fluent("dont_recommend"), systemImage: "hand.thumbsdown") { dontRecommend(one) }
            }

            if capabilities.downloads || capabilities.ripAudio || hub.room != nil {
                Divider()
            }
            if capabilities.downloads {
                if tracks.allSatisfy(\.offline) {
                    Button(fluent("remove_download"), systemImage: "arrow.down.circle.dotted") { daemon.removeDownloads(keys) }
                } else {
                    DownloadButton(keys: tracks.filter { !$0.offline }.map(\.key))
                }
            }
            if capabilities.ripAudio {
                Button(fluent("cd_rip_flac") + "…", systemImage: "opticaldisc") { daemon.ripAudio(keys) }
            }
            if hub.room != nil {
                Button(fluent("mac_add_to_jam"), systemImage: "person.2.wave.2") { hub.enqueue(keys) }
            }

            if let one {
                Divider()
                if one.credits.contains(where: { !$0.key.isEmpty }) {
                    Button(Strings.label("go_to_artist", "Go to Artist"), systemImage: "music.microphone") { shell.openArtist(of: one) }
                }
                if !one.albumID.isEmpty {
                    Button(Strings.label("go_to_album", "Go to Album"), systemImage: "square.stack") { shell.openAlbum(of: one) }
                }
                Button(fluent("mac_copy_link"), systemImage: "link") { daemon.copyTrackLink(one.key) }
                Button(fluent("mac_get_info"), systemImage: "info.circle") { TagSheets.shared.sheet = .info(one) }
            } else if tracks.count > 1, capabilities.editTags {
                Divider()
                Button(fluent("mac_edit_info") + "…", systemImage: "info.circle") { TagSheets.shared.sheet = .batch(tracks) }
            }
            PluginActionItems(place: .track, tracks: keys)

            if edits.moveUp != nil || edits.moveDown != nil {
                Divider()
                if let moveUp = edits.moveUp {
                    Button(Strings.label("move_up", "Move Up"), systemImage: "chevron.up", action: moveUp)
                }
                if let moveDown = edits.moveDown {
                    Button(Strings.label("move_down", "Move Down"), systemImage: "chevron.down", action: moveDown)
                }
            }
            let history = catalog.map { CatalogHistoryItem.offered($0) } ?? false
            let deletes = edits.delete
            if edits.remove != nil || history || deletes {
                Divider()
                if let remove = edits.remove {
                    Button(edits.removeTitle, systemImage: "minus.circle", action: remove)
                }
                if let catalog, history {
                    CatalogHistoryItem(item: catalog)
                }
                if deletes {
                    Button(capabilities.deleteTitle + "…",
                           systemImage: "trash", role: .destructive) {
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
                daemon.raise(Notice(level: .info, text: fluent("mac_you_ll_hear_less_like_this")))
            }
        }
    }
}

/// Add songs to one of the library's playlists, or to a new one. `tracks` is asked for only when
/// a playlist is picked, so an album or artist menu need not load its songs to open.
struct AddToPlaylistMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    var title: String = fluent("add_to_playlist")
    let tracks: () async -> [Track]

    var body: some View {
        Menu(title, systemImage: "text.badge.plus") {
            Button(fluent("mac_new_playlist") + "…", systemImage: "plus") {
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

struct RatingMenu: View {
    private var daemon: Daemon { .shared }
    let keys: [String]

    var body: some View {
        Menu(fluent("library_column_rating"), systemImage: "star") {
            ForEach(1...5, id: \.self) { stars in
                Button(String(repeating: "\u{2605}", count: stars)) { rate(UInt32(stars)) }
            }
            Divider()
            Button(Strings.label("clear_rating", "Clear Rating")) { rate(0) }
        }
    }

    func rate(_ stars: UInt32) {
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
            let rating = CatalogChanges.shared.rating(item)
            Button(rating == .like ? Strings.label("catalog_unlike", "Remove Like") : fluent("catalog_like"), systemImage: rating == .like ? "hand.thumbsup.fill" : "hand.thumbsup") {
                rate(rating == .like ? .none : .like)
            }
            Button(rating == .dislike ? Strings.label("catalog_undislike", "Remove Dislike") : fluent("catalog_dislike"), systemImage: rating == .dislike ? "hand.thumbsdown.fill" : "hand.thumbsdown") {
                rate(rating == .dislike ? .none : .dislike)
            }
        }
    }

    func rate(_ rating: Kopuz_V1_Rating) {
        CatalogChanges.shared.rate(item, to: rating, changed: changed)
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
            Button(Strings.label("catalog_remove_history", "Remove from History"), systemImage: "clock.arrow.trianglehead.counterclockwise.rotate.90") {
                CatalogChanges.shared.remove(item, changed: changed)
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
            Button(fluent("play"), systemImage: "play") { Playback.shared.play(.album(id)) }
            Button(fluent("shuffle"), systemImage: "shuffle") { Playback.shared.play(.album(id), shuffle: true) }
        }
        Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
            Task { daemon.enqueue(await songs(), next: false) }
        }
        .disabled(tracks?.isEmpty == true)
        if capabilities.albumRadio {
            Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(id)) }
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
        if capabilities.downloads || capabilities.ripAudio || Hub.shared.room != nil {
            Divider()
        }
        if let tracks {
            DownloadItems(tracks: tracks, title: fluent("downloader_download"))
        } else if capabilities.downloads {
            Button(fluent("downloader_download"), systemImage: "arrow.down.circle") {
                Task { daemon.download(await songs().filter { !$0.offline }.map(\.key)) }
            }
            Button(fluent("remove_download"), systemImage: "arrow.down.circle.dotted") {
                Task { daemon.removeDownloads(await songs().filter(\.offline).map(\.key)) }
            }
        }
        if capabilities.ripAudio {
            Button(fluent("cd_rip_flac") + "…", systemImage: "opticaldisc") {
                Task { daemon.ripAudio(await songs().map(\.key)) }
            }
            .disabled(tracks?.isEmpty == true)
        }
        if Hub.shared.room != nil {
            Button(fluent("mac_add_to_jam"), systemImage: "person.2.wave.2") {
                Task { Hub.shared.enqueue(await songs().map(\.key)) }
            }
            .disabled(tracks?.isEmpty == true)
        }
        PluginActionItems(place: .album, tracks: keys, album: id)
        Divider()
        Button(fluent("mac_copy_link"), systemImage: "link") {
            Task { daemon.copyAlbumLink(id, firstSong: await songs().first?.key) }
        }
        Divider()
        let fromDisk = capabilities.deleteFromDisk
        Button(fromDisk ? fluent("delete_album") + "…" : fluent("remove_from_cache") + "…", systemImage: "trash", role: .destructive) {
            daemon.confirmDeleteAlbum(id: id, title: title)
        }
    }

    private func songs() async -> [Track] {
        if let tracks { return tracks }
        return await daemon.albumTracks(id)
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
            Button(fluent("play"), systemImage: "play") { Playback.shared.play(.artist(key)) }
            Button(fluent("shuffle"), systemImage: "shuffle") { Playback.shared.play(.artist(key), shuffle: true) }
        }
        Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
            Task { daemon.enqueue(await songs(), next: false) }
        }
        .disabled(tracks?.isEmpty == true)
        if capabilities.artistRadio {
            Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.artistRadio(key)) }
        }
        if let remote, remote.hasMixRadio {
            Button(fluent("mac_start_mix"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(remote.mixRadio)) }
        }
        PinItem(pin: .init(kind: .artist, id: key, name: name ?? key))
        if capabilities.editTags {
            ArtworkActions(target: .with { $0.artistKey = key })
        }
        Button(fluent("mac_refresh_artist_artwork"), systemImage: "arrow.clockwise") {
            Task { _ = await daemon.perform { [key] in try await $0.refreshArtistArtwork(.with { $0.keys = [key] }) } }
        }
        if let tracks, capabilities.downloads {
            Divider()
            DownloadItems(tracks: tracks, title: fluent("mac_download_all"))
        }
        if let remote, remote.hasWebURL, let url = URL(string: remote.webURL) {
            Divider()
            ShareLink(item: url)
            Button(fluent("mac_copy_link"), systemImage: "link") { daemon.copyLink(url.absoluteString) }
        }
        PluginActionItems(place: .artist, tracks: keys, artist: key)
    }

    private func songs() async -> [Track] {
        if let tracks { return tracks }
        return await daemon.artistTracks(key)
    }
}

/// Rename and delete for a playlist folder, on its sidebar row.
struct FolderMenu: View {
    private var daemon: Daemon { .shared }
    let folder: Kopuz_V1_PlaylistFolderInfo

    var body: some View {
        PinItem(pin: .init(kind: .folder, id: folder.id, name: folder.name))
        Divider()
        Button(fluent("rename_folder") + "…", systemImage: "pencil", action: rename)
        Divider()
        Button(fluent("delete_folder") + "…", systemImage: "trash", role: .destructive, action: delete)
    }

    func rename() {
        let alert = NSAlert()
        alert.messageText = fluent("rename_folder")
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 240, height: 24))
        field.stringValue = folder.name
        field.placeholderString = fluent("mac_folder_name")
        alert.accessoryView = field
        alert.addButton(withTitle: fluent("mac_rename"))
        alert.addButton(withTitle: fluent("cancel"))
        alert.window.initialFirstResponder = field
        let id = folder.id, current = folder.name
        Task {
            guard await alert.confirmed() else { return }
            let name = field.stringValue.trimmingCharacters(in: .whitespaces)
            guard !name.isEmpty, name != current else { return }
            _ = await daemon.perform { try await $0.renamePlaylistFolder(.with {
                $0.id = id
                $0.name = name
            }) }
            await daemon.loadPlaylists()
        }
    }

    func delete() {
        let alert = NSAlert()
        alert.messageText = fluent("mac_delete_named_arg1_question", ["v1": folder.name])
        alert.informativeText = fluent("mac_the_playlists_in_it_are_kept")
        alert.addButton(withTitle: fluent("delete"))
        alert.addButton(withTitle: fluent("cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        let id = folder.id
        Task {
            guard await alert.confirmed() else { return }
            guard await daemon.perform({ try await $0.deletePlaylistFolder(.with { $0.id = id }) }) != nil else { return }
            let shell = Shell.shared
            if let open = shell.path.firstIndex(of: .playlistFolder(id)) { shell.path = Array(shell.path.prefix(open)) }
            await daemon.loadPlaylists()
        }
    }
}

extension Daemon {
    func albumTracks(_ id: String) async -> [Track] {
        guard let api else { return [] }
        return (try? await readAll { page in
            let answer = try await api.getAlbumTracks(.with {
                $0.id = id
                $0.page = page
            })
            return (answer.items, answer.total)
        }) ?? []
    }

    func artistTracks(_ key: String) async -> [Track] {
        guard let api else { return [] }
        return (try? await readAll { page in
            let answer = try await api.getArtistTracks(.with {
                $0.key = key
                $0.page = page
            })
            return (answer.items, answer.total)
        }) ?? []
    }

    func removeDownloads(_ keys: [String]) {
        guard !keys.isEmpty else { return }
        Task {
            for key in keys {
                guard await perform({ try await $0.removeDownload(.with { $0.key = key }) }) != nil else { return }
            }
            raise(Notice(level: .info, text: fluent("mac_removed_arg1", ["v1": counted(keys.count, .download)])))
        }
    }

    func copyTrackLink(_ key: String) {
        Task {
            if let page = await perform({ try await $0.getTrackWebUrl(.with { $0.key = key }) }), page.hasURL {
                copyLink(page.url)
            } else {
                raise(Notice(level: .error, text: fluent("share_no_page")))
            }
        }
    }

    /// Ask, then delete the songs' files, or drop them from the library where the source cannot
    /// delete files.
    func confirmDelete(_ tracks: [Track]) {
        guard !tracks.isEmpty else { return }
        let fromDisk = capabilities.deleteFromDisk
        let alert = NSAlert()
        alert.messageText = capabilities.deleteTitle
        alert.informativeText = fluent(fromDisk ? "delete_tracks_disk_body" : "delete_tracks_library_body",
                                       ["count": String(tracks.count), "name": tracks[0].title])
        alert.addButton(withTitle: fluent(fromDisk ? "delete" : "remove"))
        alert.addButton(withTitle: fluent("cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        let keys = tracks.map(\.key)
        Task {
            guard await alert.confirmed() else { return }
            _ = await perform { try await $0.deleteTracks(.with {
                $0.keys = keys
                $0.fromDisk = fromDisk
            }) }
        }
    }

    /// Ask, then delete an album's files, or drop it from the cache where the source cannot
    /// delete; leave its page once it is gone.
    func confirmDeleteAlbum(id: String, title: String) {
        let fromDisk = capabilities.deleteFromDisk
        let alert = NSAlert()
        alert.messageText = fromDisk
            ? fluent("mac_delete_named_arg1_question", ["v1": "\(title)"])
            : fluent("mac_remove_named_arg1_from_the_cache_question", ["v1": "\(title)"])
        alert.informativeText = fromDisk
            ? fluent("mac_its_files_are_deleted_from_disk")
            : fluent("mac_it_stays_at_the_source")
        alert.addButton(withTitle: fromDisk ? fluent("delete") : fluent("remove"))
        alert.addButton(withTitle: fluent("cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        Task {
            guard await alert.confirmed() else { return }
            let done = await perform { try await $0.deleteAlbum(.with {
                $0.id = id
                $0.fromDisk = fromDisk
            }) }
            let shell = Shell.shared
            if done != nil, case .album(let shown, _)? = shell.path.last, shown == id { shell.path.removeLast() }
        }
    }
}

extension Kopuz_V1_SourceCapabilities {
    /// What deleting a song does here: its files go where the source can delete them, otherwise
    /// only the library entry.
    var deleteTitle: String { fluent(deleteFromDisk ? "delete_from_disk" : "remove_from_library") }
}
