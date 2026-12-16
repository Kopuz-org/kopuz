import KopuzProto
import SwiftUI

enum PaletteTarget {
    case track(Track)
    case album(String, String)
    case artist(String, String)
    case playlist(Playlist)
    case folder(Kopuz_V1_PlaylistFolderInfo)
    case catalog(CatalogItem)
    case addToPlaylist(String, @MainActor () async -> [Track])

    var name: String {
        switch self {
        case .track(let track): track.title
        case .album(_, let name), .artist(_, let name), .addToPlaylist(let name, _): name
        case .playlist(let playlist): playlist.name
        case .folder(let folder): folder.name
        case .catalog(let item): item.title
        }
    }

    @MainActor func actions() -> [PaletteItem] {
        let daemon = Daemon.shared
        let shell = Shell.shared
        let caps = daemon.capabilities
        var rows: [PaletteItem] = []
        func add(_ id: String, _ title: String, _ symbol: String, run: @escaping () -> Void) {
            rows.append(PaletteItem(id: "action-\(id)", section: .commands, title: title, symbol: symbol, run: run))
        }
        func pin(_ kind: Pins.Pin.Kind, _ id: String) {
            let pinned = Pins.shared.isPinned(kind, id)
            add("pin", pinned ? Strings.label("unpin_from_sidebar", "Unpin from Sidebar") : Strings.label("pin_to_sidebar", "Pin to Sidebar"), pinned ? "pin.slash" : "pin") {
                Pins.shared.toggle(.init(kind: kind, id: id, name: name))
            }
        }
        func addToPlaylist(_ songs: @escaping @MainActor () async -> [Track]) {
            guard caps.playlists != .none else { return }
            rows.append(PaletteItem(id: "action-playlist", section: .commands, title: fluent("add_to_playlist") + "…",
                                    symbol: "text.badge.plus", submenu: .addToPlaylist(name, songs)) {})
        }
        func plugins(_ place: Kopuz_V1_ActionPlace, tracks: [String] = [], album: String? = nil, artist: String? = nil) {
            for action in Plugins.shared.actions(for: place) {
                rows.append(PaletteItem(id: "plugin-\(action.plugin)-\(action.id)", section: .commands,
                                        title: action.hasAsk ? "\(action.label)…" : action.label,
                                        subtitle: action.plugin, symbol: "puzzlepiece.extension") {
                    Plugins.shared.run(action, tracks: tracks, album: album, artist: artist)
                })
            }
        }
        func station(_ source: Kopuz_V1_QueueContext) {
            add("station", fluent("mac_start_station"), "dot.radiowaves.left.and.right") { daemon.play(source) }
        }

        switch self {
        case .addToPlaylist(_, let songs):
            add("new", fluent("mac_new_playlist") + "…", "plus") {
                Task {
                    let tracks = await songs()
                    if !tracks.isEmpty { shell.prompt = .newPlaylist(tracks) }
                }
            }
            for playlist in daemon.playlists {
                add(playlist.id, "\(playlist.name)", "music.note.list") {
                    Task {
                        let tracks = await songs()
                        if !tracks.isEmpty { daemon.add(tracks, to: playlist) }
                    }
                }
            }
        case .track(let track):
            let key = track.key
            add("play", fluent("play"), "play.fill") { daemon.play(tracks: [track]) }
            add("next", fluent("play_next"), "text.line.first.and.arrowtriangle.forward") { daemon.enqueue([track], next: true) }
            add("enqueue", fluent("add_to_queue"), "text.line.last.and.arrowtriangle.forward") { daemon.enqueue([track], next: false) }
            addToPlaylist { [track] }
            let favorite = daemon.isFavorite(key)
            add("favorite", favorite ? fluent("remove_from_favorites") : fluent("add_to_favorites"), favorite ? "heart.slash" : "heart") {
                daemon.setFavorite(key, !favorite)
            }
            if caps.ratings {
                let menu = RatingMenu(keys: [key])
                for stars in 1...5 {
                    add("rate-\(stars)", fluent("mac_rate_arg1", ["v1": String(repeating: "★", count: stars)]), "star") { menu.rate(UInt32(stars)) }
                }
                add("clear", Strings.label("clear_rating", "Clear Rating"), "star.slash") { menu.rate(0) }
            }
            if caps.trackRadio { station(.trackRadio(key)) }
            if caps.sonicPath {
                let path = SonicPathStart.shared
                add("start", Strings.label("sonic_path_start", "Start Sonic Path Here"), "point.bottomleft.filled.forward.to.point.topright.scurvepath") { path.mark(key) }
                if path.from != nil {
                    add("end", Strings.label("sonic_path_end", "Sonic Path to Here"), "point.bottomleft.forward.to.point.topright.filled.scurvepath") { path.finish(at: key) }
                }
            }
            if caps.downloads {
                if track.offline { add("remove", fluent("remove_download"), "arrow.down.circle.dotted") { daemon.removeDownloads([key]) } }
                else { add("download", fluent("downloader_download"), "arrow.down.circle") { daemon.download([key]) } }
            }
            if track.credits.contains(where: { !$0.key.isEmpty }) {
                add("artist", Strings.label("go_to_artist", "Go to Artist"), "music.microphone") { shell.fullPlayer = false; shell.openArtist(of: track) }
            }
            if !track.albumID.isEmpty {
                add("album", Strings.label("go_to_album", "Go to Album"), "square.stack") { shell.fullPlayer = false; shell.openAlbum(of: track) }
            }
            add("share", fluent("mac_copy_link"), "link") { daemon.copyTrackLink(key) }
            add("info", fluent("mac_get_info"), "info.circle") { TagSheets.shared.sheet = .info(track) }
            if caps.deleteFromDisk { add("delete", fluent("delete_from_disk") + "…", "trash") { daemon.confirmDelete([track]) } }
            plugins(.track, tracks: [key])
        case .album(let id, let title):
            add("play", fluent("play"), "play.fill") { Playback.shared.play(.album(id)) }
            if caps.albumRadio { station(.albumRadio(id)) }
            add("enqueue", fluent("add_to_queue"), "text.badge.plus") { Task { daemon.enqueue(await daemon.albumTracks(id), next: false) } }
            addToPlaylist { await daemon.albumTracks(id) }
            if caps.downloads {
                add("download", fluent("downloader_download"), "arrow.down.circle") { Task { daemon.download(await daemon.albumTracks(id).filter { !$0.offline }.map(\.key)) } }
                add("remove", fluent("remove_download"), "arrow.down.circle.dotted") { Task { daemon.removeDownloads(await daemon.albumTracks(id).filter(\.offline).map(\.key)) } }
            }
            pin(.album, id)
            add("delete", caps.deleteFromDisk ? fluent("delete_album") + "…" : fluent("remove_from_cache") + "…", "trash") {
                daemon.confirmDeleteAlbum(id: id, title: title)
            }
            plugins(.album, album: id)
        case .artist(let key, _):
            add("play", fluent("play"), "play.fill") { Playback.shared.play(.artist(key)) }
            if caps.artistRadio { station(.artistRadio(key)) }
            add("enqueue", fluent("add_to_queue"), "text.badge.plus") { Task { daemon.enqueue(await daemon.artistTracks(key), next: false) } }
            pin(.artist, key)
            plugins(.artist, artist: key)
        case .playlist(let playlist):
            let menu = PlaylistActions(playlist: playlist)
            if !playlist.trackKeys.isEmpty {
                add("play", fluent("play"), "play.fill") { Playback.shared.play(.playlist(playlist.id)) }
                add("enqueue", fluent("add_to_queue"), "text.badge.plus") { Task { daemon.enqueue(await menu.songs(), next: false) } }
                add("export", fluent("export_m3u") + "…", "square.and.arrow.up") { menu.exportM3U() }
            }
            if caps.playlistRadio { station(.playlistRadio(playlist.id)) }
            pin(.playlist, playlist.id)
            if caps.folders {
                let holder = daemon.folders.first { $0.playlistIds.contains(playlist.id) }
                for folder in daemon.folders where folder.id != holder?.id {
                    add(folder.id, fluent("mac_move_to_arg1", ["v1": folder.name]), "folder") { menu.move(to: folder.id) }
                }
                add("new", fluent("mac_move_to_new_folder") + "…", "folder.badge.plus") { daemon.newFolder(moving: playlist) }
                if holder != nil { add("remove", fluent("remove_from_folder"), "folder.badge.minus") { menu.move(to: nil) } }
            }
            if caps.playlists != .none {
                add("rename", fluent("rename_playlist") + "…", "pencil") { shell.prompt = .rename(playlist) }
                add("delete", fluent("delete_playlist") + "…", "trash") { menu.confirmDelete() }
            }
        case .folder(let folder):
            let menu = FolderMenu(folder: folder)
            pin(.folder, folder.id)
            add("rename", fluent("rename_folder") + "…", "pencil") { menu.rename() }
            add("delete", fluent("delete_folder") + "…", "trash") { menu.delete() }
        case .catalog(let item):
            if item.hasTrack { rows = Self.track(item.track).actions() }
            else {
                add("open", fluent("palette_hint_open"), "arrow.up.right") { shell.open(item) }
                if item.kind.playable { add("play", fluent("play"), "play.fill") { Playback.shared.playCatalog(kind: item.kind, id: item.id) } }
            }
            let marks = CatalogMarks.shared
            let actions = item.actions
            if marks.offers(.follow, actions) {
                add("follow", marks.isOn(.follow, actions) ? fluent("mac_unsubscribe") : fluent("mac_subscribe"), "person.badge.plus") { marks.toggle(.follow, actions) }
            }
            if marks.offers(.save, actions) {
                add("save", marks.isOn(.save, actions) ? fluent("remove_from_library") : Strings.label("catalog_save", "Save to Library"), "plus.circle") { marks.toggle(.save, actions) }
            }
            if CatalogRateItems.offered(actions) {
                let menu = CatalogRateItems(item: item)
                let rating = CatalogChanges.shared.rating(item)
                let liked = rating == .like
                let disliked = rating == .dislike
                add("like", liked ? Strings.label("catalog_unlike", "Remove Like") : fluent("catalog_like"), "hand.thumbsup") { menu.rate(liked ? .none : .like) }
                add("dislike", disliked ? Strings.label("catalog_undislike", "Remove Dislike") : fluent("catalog_dislike"), "hand.thumbsdown") { menu.rate(disliked ? .none : .dislike) }
            }
            if CatalogHistoryItem.offered(item) {
                add("history", Strings.label("catalog_remove_history", "Remove from History"), "clock.arrow.circlepath") {
                    CatalogChanges.shared.remove(item)
                }
            }
        }
        return rows
    }
}
