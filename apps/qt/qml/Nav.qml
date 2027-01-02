pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: nav
    property string section: "home"
    property string query: ""
    property string pane: ""
    property string manualUpdateVersion: ""
    property int manualUpdateCheck: 0
    property real floatingInset: 0
    property int openPopups: 0
    property Wheel scroller: null
    onOpenPopupsChanged: if (openPopups > 0) scroller = null
    property bool canPair: false
    property bool paired: false
    onPaneChanged: {
        if (!pane || pane === "panels")
            paired = false
        if (pane && pane !== UiPrefs.values.dockTab)
            UiPrefs.set("dockTab", pane)
    }
    function openDock(name = UiPrefs.values.dockTab) {
        paired = false
        pane = name === "panels" && !Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length ? "queue" : name
    }

    function playerPaneOpen(name) {
        return nowPlaying ? !UiPrefs.values.sheetFolded && UiPrefs.values.sheetTab === name : paneOpen(name)
    }
    function paneOpen(name) {
        return pane === name || (paired && canPair && (name === "queue" || name === "lyrics"))
    }
    property string settings: "general"
    property string libraryTab: "playlists"
    property var libraryFilters: ({})
    property var lastLibrary: ({ tab: "playlists", filters: {} })
    signal focusLibraryFilter()

    function libraryView(tab, filters, push = true) {
        if (push && section === "library" && !trail.length)
            rememberSection()
        if (push)
            ahead = []
        libraryFilters = filters
        libraryTab = tab
        if (tab !== "favorites" && !(tab === "playlists" && !UiPrefs.values.hiddenNav.includes("playlists"))) {
            lastLibrary = { tab, filters }
            UiPrefs.set("libraryView", lastLibrary)
        }
    }

    function openLibrary(tab) {
        if (section === "library" && !trail.length)
            rememberSection()
        go("library")
        libraryView(tab, {}, false)
    }

    function restoreLibrary(view) {
        if (!view || !["playlists", "songs", "albums", "artists", "genres", "folders"].includes(view.tab)
                || !view.filters || typeof view.filters !== "object")
            return
        lastLibrary = view
        if (libraryTab === "playlists" && !(Daemon.page || "").includes("library:")) {
            libraryTab = view.tab
            libraryFilters = view.filters
        }
    }

    property var librarySort: ({ playlists: { field: "name", descending: false }, songs: { sort: "TRACK_SORT_DATE_ADDED", reverse: false }, favorites: { sort: "TRACK_SORT_UNSPECIFIED", reverse: false }, albums: { field: "ALBUM_ORDER_FIELD_ARTIST", descending: false }, artists: { field: "ARTIST_ORDER_FIELD_NAME", descending: false } })
    function setLibrarySort(tab, value) {
        const next = Object.assign({}, librarySort)
        next[tab] = value
        librarySort = next
        UiPrefs.write([{ key: "library_sort", value: JSON.stringify(next) }])
    }
    property var statsExpanded: null
    property bool nowPlaying: false
    property string position: UiPrefs.defaults.navPosition || (Theme.material ? "left" : "top")
    readonly property string preferredPosition: (Daemon.page || "").includes("nav:") ? position : UiPrefs.config.values?.navPosition || position
    readonly property string effectivePosition: Theme.sectioned ? "left" : preferredPosition
    readonly property bool hasBar: effectivePosition === "top" || Store.materialTopBar || (Desktop.gnome && Desktop.titlebar === "custom")
    readonly property bool railVisible: effectivePosition === "left" && (!hasBar || !sidebarHidden)
    property bool sidebarHidden: false
    readonly property var destinations: UiPrefs.ordered([
        { id: "home", icon: "home", label: Api.t("home") },
        { id: "library", icon: "library", label: Api.t("library") },
        { id: "discover", icon: "sparkle", label: Api.t("discover") },
        { id: "search", icon: "search", label: Api.t("search") },
        { id: "radio", icon: "radio", label: Api.t("radio") },
        { id: "stats", icon: "stats", label: Api.t("mac_listening") },
        { id: "downloads", icon: "download", label: Api.t("downloads") },
        { id: "playlists", icon: "playlist", label: Api.t("playlists") },
        { id: "favorites", icon: "favorite", label: Api.t("favorites") }
    ], UiPrefs.values.navOrder)
    readonly property var sourcePages: (Store.capabilities.pages || []).filter(page => page.label?.value !== "home")
    readonly property var visibleDestinations: destinations.filter(item =>
        !UiPrefs.values.hiddenNav.includes(item.id) && (item.id !== "discover" || Store.canDiscover))

    function selected(id) {
        const current = trail[trail.length - 1]
        if (Theme.sectioned) {
            if (section !== "library") return id === section
            const facet = { AlbumPage:"albums", ArtistPage:"artists", PlaylistPage:"playlists", PlaylistFolderPage:"playlists" }[current?.page]
            return id === (facet || (["albums","artists","playlists","favorites"].includes(libraryTab) ? libraryTab : "library"))
        }
        const shown = key => visibleDestinations.some(item => item.id === key)
        let active = section
        if (section === "library" && ["favorites", "playlists"].includes(libraryTab))
            active = libraryTab
        if (current && !shown(active)) {
            if (current.page === "ArtistPage")
                active = Store.capabilities.artists === "ARTIST_PRESENTATION_REMOTE" ? "discover" : "library"
            else if (current.page === "AlbumPage") active = "library"
            else if (current.page === "PlaylistPage") active = "playlists"
            else if (["GenrePage","CatalogPage"].includes(current.page)) active = "discover"
        }
        if (!shown(active)) {
            if (["playlists","favorites"].includes(active)) active = "library"
            else if (active === "radio") active = "discover"
        }
        return id === active
    }
    function customizeMenu() {
        const entries = Theme.sectioned ? [] : destinations.map(item => ({
            label: item.label,
            disabled: UiPrefs.locked("hiddenNav"),
            checked: !UiPrefs.values.hiddenNav.includes(item.id),
            action: () => UiPrefs.show("hiddenNav", item.id, UiPrefs.values.hiddenNav.includes(item.id))
        }))
        if (entries.length) entries.push({divider:true})
        for (const [key,label] of [["pins","interface_panel_show_pins"], ["playlists","interface_panel_show_playlists"],
                                    ["playlistCovers","interface_panel_playlist_covers"]])
            entries.push({label:Api.t(label), disabled:UiPrefs.locked(key), checked:UiPrefs.values[key], action:() => UiPrefs.set(key,!UiPrefs.values[key])})
        entries.push({divider:true}, {label:Api.t("customize_sidebar"), icon:"tune", action:() => {
            settings = "interface"
            go("settings")
        }})
        return entries
    }
    function destination(id) {
        if (Theme.sectioned && ["library","albums","artists"].includes(id)) {
            openLibrary(id === "library" ? "songs" : id)
        } else if (id === "favorites" || id === "playlists") {
            openLibrary(id)
        } else {
            go(id)
        }
    }


    property int positionRevision: 0
    function setPosition(value) {
        if (UiPrefs.locked("navPosition")) return
        ++positionRevision
        position = value
        UiPrefs.write([{ key: "nav_position", value: value }])
    }

    function resetPosition() {
        if (UiPrefs.locked("navPosition")) return
        ++positionRevision
        position = Qt.binding(() => UiPrefs.defaults.navPosition || (Theme.material ? "left" : "top"))
        UiPrefs.write([{ key: "nav_position" }])
    }

    property int depth: 1
    readonly property bool canGoBack: depth > 1 || previousSections.length > 0
    signal stageRequested
    signal setupRequested
    property var sourcePage: null

    signal pushRequested(string page, var properties)
    signal backRequested
    signal menuRequested(var entries, point point)
    signal copyRequested(string text)
    signal promptRequested(var spec)
    signal editRequested(var track)
    signal folderRequested(var done)

    property point menuPoint: Qt.point(0, 0)
    property Item menuAnchor: null
    property Item dismissedMenuAnchor: null
    property int dismissedMenuToken: 0

    // Remember the anchor of a menu closed on press so the same click's release does not reopen it.
    function noteMenuDismissed(anchor) {
        dismissedMenuAnchor = anchor
        const token = ++dismissedMenuToken
        Qt.callLater(() => {
            if (nav.dismissedMenuToken === token)
                nav.dismissedMenuAnchor = null
        })
    }

    function dismissedMenuFor(item) {
        if (!dismissedMenuAnchor)
            return false
        for (let node = item; node; node = node.parent) {
            if (node === dismissedMenuAnchor) {
                dismissedMenuAnchor = null
                return true
            }
        }
        return false
    }

    function submenu(entries) {
        menuRequested(entries, menuPoint)
    }

    function prompt(spec) {
        promptRequested(spec)
    }

    function newPlaylist(tracks, initial = "") {
        if (!Store.canEditPlaylists) {
            Store.raise(Api.t("error_server_not_configured"), "NOTICE_LEVEL_ERROR")
            return
        }
        prompt({
            title: initial ? Api.t("save_queue_as_playlist") : Api.t("mac_new_playlist"),
            value: initial,
            icon: "playlist_add",
            placeholder: Api.t("source_name"),
            confirm: Api.t("create"),
            input: true,
            requiredMessage: Api.t("playlist_name_required"),
            folder: Store.capabilities.folders && !tracks?.length ? nav.playlistFromFolder : null,
            done: name => nav.createPlaylist(name, tracks || [])
        })
    }

    function createPlaylist(name, tracks) {
        Api.call("CreatePlaylist", { name, keys: tracks.map(track => track.key) }, reply => {
            Store.raise(Api.t("qt_created", { name }))
            if (reply.id)
                nav.open("PlaylistPage", { playlistId: reply.id, title: name })
        })
    }

    function playlistFromFolder(path) {
        const base = path.replace(/[\\/]+$/, "")
        const name = base.split(/[\\/]/).pop() || path
        const prefix = base + (Qt.platform.os === "windows" ? "\\" : "/")
        Api.all("GetFolderTracks", { prefix }, reply => reply.items || [],
            tracks => nav.createPlaylist(name, tracks))
    }

    function removePlaylistRows(playlist, slots, reorderable) {
        const id = playlist.id
        const before = playlist.trackKeys
        const removed = []
        function undo() {
            const keys = removed.map(i => before[i])
            Api.call("AddPlaylistTracks", { id, keys }, () => {
                if (!reorderable)
                    return
                function restore(i) {
                    if (i === removed.length)
                        return
                    const from = before.length - removed.length + i
                    const to = removed[i]
                    if (from === to)
                        return
                    Api.call("ReorderPlaylist", { id, from, to }, () => restore(i + 1))
                }
                restore(0)
            })
        }
        function finish() {
            if (removed.length)
                Store.raiseUndo(Api.t("tracks_removed_from_playlist", { count: removed.length }), undo)
        }
        // Each removal shifts the later slots. Work backwards even when keys repeat.
        function next(i) {
            if (i < 0) {
                finish()
                return
            }
            Api.call("RemovePlaylistTrack", { id, index: slots[i] }, () => {
                removed.unshift(slots[i])
                next(i - 1)
            }, error => {
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
                finish()
            })
        }
        next(slots.length - 1)
    }

    function addTracks(playlist, keys) {
        const held = new Set(playlist.trackKeys || [])
        const fresh = keys.filter(key => !held.has(key))
        if (!fresh.length) {
            Store.raise(Api.t("playlist_already_holds", { playlist: playlist.name }))
            return
        }
        Api.call("AddPlaylistTracks", { id: playlist.id, keys: fresh }, () =>
            Store.raise(Api.t("playlist_tracks_added", { count: fresh.length, playlist: playlist.name })))
    }

    function addToPlaylist(tracks) {
        const entries = [{ label: Api.t("mac_new_playlist") + "…", icon: "add", action: () => nav.newPlaylist(tracks) }]
        if (Store.playlists.length > 0)
            entries.push({ divider: true })
        for (const playlist of Store.playlists)
            entries.push({ label: playlist.name, icon: "playlist", action: () => nav.addTracks(playlist, tracks.map(track => track.key)) })
        submenu(entries)
    }

    function rate(tracks) {
        const entries = []
        for (let stars = 0; stars <= 5; stars++) {
            const count = stars
            entries.push({ label: count === 0 ? Api.t("clear_rating") : "★".repeat(count) + "☆".repeat(5 - count), action: () => tracks.forEach(track => Api.call("SetStarRating", { key: track.key, stars: count })) })
        }
        submenu(entries)
    }

    function downloadAction(tracks, done) {
        const keys = [...new Set(tracks.map(track => track.key))]
        const missing = keys.filter(key => !Store.downloads.has(key))
        const stored = keys.length > 0 && !missing.length
        return { label: Api.t(stored ? "remove_download" : "download_offline"), icon: stored ? "delete" : "download",
            action: () => {
                if (stored) DownloadBatch.remove(keys)
                else DownloadBatch.start(missing)
                if (done) done()
            } }
    }

    function download(tracks) {
        DownloadBatch.start([...new Set(tracks.map(track => track.key))])
    }

    function ripAudio(tracks) {
        folderRequested(folder => Api.call("RipAudio", { keys: tracks.map(track => track.key), outputDir: folder }))
    }

    function copyLink(track) {
        Api.call("GetTrackWebUrl", { key: track.key }, reply => {
            if (reply.url)
                nav.copy(reply.url, Api.t("qt_copied"))
            else
                Store.raise(Api.t("share_no_page"), "NOTICE_LEVEL_ERROR")
        })
    }

    // macOS reports its arrow keys as keypad keys.
    function plain(event) {
        return (event.modifiers & ~Qt.KeypadModifier) === 0
    }

    function boundary(event) {
        return plain(event) && (event.key === Qt.Key_Home || event.key === Qt.Key_End)
    }

    function jump(view, last) {
        if (!view.count) return
        view.currentIndex = last ? view.count - 1 : 0
        view.positionViewAtIndex(view.currentIndex, ListView.Contain)
    }

    function jumpPaged(view, last) {
        view.seekingEnd = last && view.rows.length < view.total
        if (view.seekingEnd)
            view.more()
        else
            jump(view, last)
    }

    function rowTarget(item) {
        if (!item)
            return null
        if (item.open !== undefined || item.play !== undefined)
            return item
        for (const child of item.children)
            if (child.open !== undefined || child.play !== undefined)
                return child
        return null
    }

    function activateRow(item, modifiers) {
        const target = rowTarget(item)
        if (!target)
            return
        if (target.track && target.selection && target.selection.count) {
            if (modifiers & (Qt.ShiftModifier | Qt.ControlModifier))
                target.selection.perform(items => Store.enqueue(items, !!(modifiers & Qt.ShiftModifier)))
            else
                target.selection.click(target.position, Qt.NoModifier)
        } else if (target.track && (modifiers & Qt.ShiftModifier))
            Store.enqueue([target.track], true)
        else if (target.track && (modifiers & Qt.ControlModifier))
            Store.enqueue([target.track], false)
        else if (target.open !== undefined)
            target.open()
        else
            target.play()
    }

    function rowMenu(item) {
        const target = rowTarget(item)
        if (target?.track && target.showMenu !== undefined)
            target.showMenu(target.width / 2, Math.min(target.height, 48) / 2)
        else if (target && target.menu !== undefined)
            target.menu(target.width / 2, Math.min(target.height, 48) / 2)
    }

    function noticesMenu() {
        Store.unreadNotices = 0
        if (Store.notices.length === 0)
            return [{ label: Api.t("notifications_empty"), icon: "notifications" }]
        const entries = Store.notices.map(notice => ({
            label: (notice.repeats > 1 ? "×" + notice.repeats + "  " : "") + notice.text,
            icon: notice.level === "NOTICE_LEVEL_INFO" ? "info" : "error",
            action: () => nav.copy(notice.text, Api.t("qt_copied"))
        }))
        entries.unshift({ label: Api.t("clear"), icon: "clear_all", action: () => Store.notices = [] }, { divider: true })
        return entries
    }

    function headerMenu(entries) {
        return entries.filter(entry => !entry.hero).filter((entry, index, all) => !(entry.divider && (index === 0 || index === all.length - 1 || all[index - 1].divider)))
    }

    function pinEntry(pin) {
        return { label: Api.t(Store.isPinned(pin.kind, pin.id) ? "unpin_from_sidebar" : "pin_to_sidebar"), icon: "star",
            action: () => Store.togglePin(pin) }
    }

    function playlistMenu(playlist) {
        const context = { playlist: { id: playlist.id } }
        const entries = [
            { label: Api.t("play"), icon: "play", hero: true, action: () => Store.play(context) },
            { label: Api.t("shuffle"), icon: "shuffle", hero: true, action: () => Store.play(context, null, true) }
        ]
        if (playlist.trackKeys?.length) {
            entries.push({ label: Api.t("play_next"), icon: "queue", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_PLAY_NEXT", context }) },
                { label: Api.t("add_all_to_queue"), icon: "playlist", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_APPEND", context }) })
        }
        if (Store.capabilities.playlistRadio)
            entries.push({ label: Api.t("mac_start_station"), icon: "radio", hero: true, action: () => Store.play({ playlistRadio: { id: playlist.id } }) })
        entries.push({ divider: true }, pinEntry({ kind: "playlist", id: playlist.id, title: playlist.name }))
        if (Store.canEditPlaylists)
            entries.push({ label: Api.t("change_cover") + "…", icon: "edit", action: () => nav.pickArtwork({ playlist: playlist.id }) })
        if ((playlist.trackKeys || []).length > 0)
            entries.push({ label: Api.t("export_m3u") + "…", icon: "save", action: () => nav.exportPlaylist(playlist) })
        if (Store.capabilities.sync)
            entries.push({ label: Api.t("refresh"), icon: "refresh", action: () => Api.call("RefreshPlaylist", { id: playlist.id }, () => Store.raise(Api.t("qt_refreshing", { name: playlist.name }))) })
        if (Store.capabilities.folders) {
            const folder = nav.folderOf(playlist.id)
            const moves = Store.playlistFolders.map(item => ({
                label: item.name, icon: "folder", checked: item.id === folder?.id,
                action: () => { if (item.id !== folder?.id) Api.call("MovePlaylist", { playlistId: playlist.id, folderId: item.id }) }
            }))
            if (!moves.length)
                moves.push({ label: Api.t("no_folders_yet"), disabled: true })
            moves.push({ label: Api.t("new_folder") + "…", icon: "add", action: () => nav.newPlaylistFolder(playlist) })
            entries.push({ label: Api.t("move_to_folder"), icon: "folder", submenu: true, action: () => nav.submenu(moves) })
            if (folder)
                entries.push({ label: Api.t("qt_remove_from", { name: folder.name }), icon: "remove", action: () => Api.call("MovePlaylist", { playlistId: playlist.id }) })
        }
        if (Store.canEditPlaylists) {
            entries.push({ divider: true })
            if (Store.capabilities.playlistDetails)
                entries.push({ label: Api.t("playlist_edit_details") + "…", icon: "edit", action: () => nav.detailsRequested(playlist) })
            else entries.push({ label: Api.t("mac_rename") + "…", icon: "edit", action: () => nav.prompt({
                title: Api.t("rename_playlist"),
                icon: "edit",
                value: playlist.name,
                placeholder: Api.t("source_name"),
                confirm: Api.t("mac_rename"),
                input: true,
                requiredMessage: Api.t("playlist_name_required"),
                done: name => { if (name !== playlist.name) Api.call("RenamePlaylist", { id: playlist.id, name }) }
            }) })
            entries.push({ label: Api.t("delete_playlist"), icon: "delete", destructive: true, action: () => nav.confirmPlaylistRemoval(playlist) })
        }
        return entries
    }

    function copy(text, notice) {
        copyRequested(text)
        if (notice)
            Store.raise(notice)
    }

    function menu(entries, item, x, y, cover = item.menuCover, name = item.pictureName) {
        menuPoint = item.mapToItem(null, Api.rtl && x === 0 ? item.width : x, y)
        if (cover?.ready && cover.visible && cover.opacity > 0) {
            const point = cover.mapFromItem(item, x, y)
            const radius = Math.min(cover.radius, cover.width / 2, cover.height / 2)
            const dx = Math.max(0, radius - Math.min(point.x, cover.width - point.x))
            const dy = Math.max(0, radius - Math.min(point.y, cover.height - point.y))
            if (cover.contains(point) && dx * dx + dy * dy <= radius * radius)
                entries = entries.concat(imageMenu(cover.artwork, name, !entries.length))
        }
        if (entries.length) {
            menuAnchor = item || null
            menuRequested(entries, menuPoint)
        }
    }

    function catalogEntries(actions) {
        const refs = Store.marked(actions || {})
        const entries = []
        const caps = Store.capabilities
        if (caps.rate && refs.rateRef && !(caps.save && refs.rateRef === refs.saveRef)) {
            const liked = refs.rating === "RATING_LIKE"
            const disliked = refs.rating === "RATING_DISLIKE"
            entries.push({ label: liked ? Api.t("catalog_unlike") : Api.t("catalog_like"), icon: liked ? "favorite" : "favorite_border", action: () => Store.rateItem(refs.rateRef, liked ? "RATING_NONE" : "RATING_LIKE") })
            entries.push({ label: disliked ? Api.t("catalog_undislike") : Api.t("catalog_dislike"), icon: "remove", action: () => Store.rateItem(refs.rateRef, disliked ? "RATING_NONE" : "RATING_DISLIKE") })
        }
        if (caps.save && refs.saveRef)
            entries.push({ label: refs.saved ? Api.t("remove_from_library") : Api.t("catalog_save"), icon: refs.saved ? "check" : "add", action: () => Store.saveItem(refs.saveRef, !refs.saved) })
        if (caps.follow && refs.followRef)
            entries.push({ label: refs.followed ? Api.t("catalog_unfollow") : Api.t("catalog_follow"), icon: "person", action: () => Store.followArtist(refs.followRef, !refs.followed) })
        if (caps.removeFromHistory && refs.historyToken)
            entries.push({ label: Api.t("catalog_remove_history"), icon: "history", action: () => Store.removeHistory(refs.historyToken) })
        return entries
    }

    function catalogMenu(item, includeOpen = true) {
        if (item.track && (item.kind === "CATALOG_ITEM_TRACK" || item.kind === "CATALOG_ITEM_EPISODE" || item.kind === "CATALOG_ITEM_VIDEO"))
            return trackMenu(item.track, { actions: item.actions })
        const entries = catalogEntries(item.actions)
        if (includeOpen)
            entries.unshift({ label: Api.t("palette_hint_open"), icon: "open_full", action: () => nav.openItem(item) })
        if (item.webUrl)
            entries.push({ label: Api.t("mac_copy_link"), icon: "link", action: () => nav.copy(item.webUrl, Api.t("qt_copied")) })
        return entries
    }

    function trackMenu(track, options = {}) {
        const entries = [
            { label: Api.t("play_next"), icon: "queue", action: () => Store.enqueue([track], true) },
            { label: Api.t("add_to_queue"), icon: "playlist", action: () => Store.enqueue([track], false) }
        ]
        if (options.jump)
            entries.unshift({ label: Api.t("play"), icon: "play", action: options.jump })
        if (Store.capabilities.trackRadio)
            entries.push({ label: Api.t("mac_start_station"), icon: "radio", action: () => Store.play({ trackRadio: { key: track.key } }) })
        if (Store.capabilities.sonicPath) {
            if (Store.sonicFrom && Store.sonicFrom.key !== track.key)
                entries.push({ label: Api.t("qt_sonic", { name: Store.sonicFrom.title }), icon: "graphic_eq", action: () => {
                    Store.play({ sonicPath: { from: Store.sonicFrom.key, to: track.key } }, 0)
                    Store.sonicFrom = null
                } })
            entries.push({ label: Api.t("sonic_path_start"), icon: "graphic_eq", action: () => {
                Store.sonicFrom = { key: track.key, title: track.title }
                Store.raise(Api.t("sonic_path_marked"))
            } })
        }
        entries.push({ divider: true })
        const favorite = Store.isFavorite(track.key)
        entries.push({ label: favorite ? Api.t("remove_from_favorites") : Api.t("add_to_favorites"), icon: favorite ? "favorite" : "favorite_border", action: () => Store.setFavorite(track.key, !favorite) })
        entries.push(...catalogEntries(options.actions || track.actions))
        if (Store.capabilities.ratings)
            entries.push({ label: Api.t("library_column_rating"), icon: "star", submenu: true, action: () => nav.rate([track]) })
        if (Store.canEditPlaylists)
            entries.push({ label: Api.t("add_to_playlist"), icon: "playlist_add", submenu: true, action: () => nav.addToPlaylist([track]) })
        if (!options.bar && Store.capabilities.dontRecommend)
            entries.push({ label: Api.t("dont_recommend"), icon: "remove", disabled: favorite, action: () => nav.dontRecommend(track) })
        entries.push({ divider: true })
        if (track.albumId)
            entries.push({ label: Api.t("go_to_album"), icon: "album", action: () => nav.openAlbum(track.albumId, track.album) })
        const artists = (track.credits || []).filter(credit => credit.key)
        if (artists.length === 1)
            entries.push({ label: Api.t("go_to_artist"), icon: "person", action: () => nav.openArtist(artists[0].key, artists[0].name) })
        else if (artists.length > 1)
            entries.push({ label: Api.t("go_to_artist"), icon: "person", submenu: true, action: () => nav.submenu(artists.map(credit => ({
                label: credit.name, icon: "person", action: () => nav.openArtist(credit.key, credit.name)
            }))) })
        const more = []
        more.push({ label: Api.t("view_metadata"), icon: "info", action: () => nav.editRequested(track) })
        if (Store.capabilities.downloads)
            more.push(downloadAction([track]))
        if (Store.capabilities.ripAudio)
            more.push({ label: Api.t("mac_save_audio_to") + "…", icon: "folder", action: () => nav.ripAudio([track]) })
        if (Hub.canQueueJam)
            more.push({ label: Api.t("mac_add_to_jam"), icon: "group", action: () => Hub.enqueue([track.key]) })
        if (options.canDelete)
            more.push({ label: Api.t(Store.capabilities.deleteFromDisk ? "delete_from_disk" : "remove_from_library"),
                icon: "delete", destructive: true, action: () => nav.deleteTracks([track]) })
        entries.push({ divider: true }, ...more)
        if (!options.bar)
            entries.push({ divider: true }, { label: Api.t("mac_copy_link"), icon: "link", action: () => nav.copyLink(track) })
        if (!options.jump)
            entries.push(...Plugins.menuEntries("ACTION_PLACE_TRACK", { tracks: [track.key] }))
        return entries
    }

    function albumMenu(album) {
        const context = { album: { id: album.id } }
        const entries = [
            { label: Api.t("play"), icon: "play", action: () => Store.play(context) },
            { label: Api.t("shuffle"), icon: "shuffle", action: () => Store.play(context, null, true) },
            { label: Api.t("play_next"), icon: "queue", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_PLAY_NEXT", context: context }) },
            { label: Api.t("add_to_queue"), icon: "playlist", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_APPEND", context: context }) }
        ]
        if (Store.capabilities.albumRadio)
            entries.push({ label: Api.t("mac_start_station"), icon: "radio", action: () => Store.play({ albumRadio: { id: album.id } }) })
        if (Store.canEditPlaylists)
            entries.push({ label: Api.t("add_to_playlist"), icon: "playlist_add", submenu: true, action: () => nav.albumTracks(album, tracks => nav.addToPlaylist(tracks)) })
        entries.push(pinEntry({ kind: "album", id: album.id, title: album.title, subtitle: album.artist }))
        if (album.artistKey)
            entries.push({ divider: true }, { label: Api.t("go_to_artist"), icon: "person", action: () => nav.openArtist(album.artistKey, album.artist) })
        const more = []
        if (Store.capabilities.downloads) {
            more.push({ label: Api.t("downloader_download"), icon: "download", action: () => nav.albumTracks(album, tracks => nav.download(tracks)) })
            more.push({ label: Api.t("remove_download"), icon: "remove", action: () => nav.albumTracks(album, tracks => DownloadBatch.remove(tracks.filter(track => Store.downloads.has(track.key)).map(track => track.key))) })
        }
        if (Store.capabilities.ripAudio)
            more.push({ label: Api.t("mac_save_audio_to") + "…", icon: "folder", action: () => nav.albumTracks(album, tracks => nav.ripAudio(tracks)) })
        if (Store.capabilities.editTags)
            more.push({ label: Api.t("mac_edit_info") + "…", icon: "edit", action: () => nav.albumTracks(album, tracks => nav.batchEditRequested(tracks)) },
                { label: Api.t("change_cover") + "…", icon: "edit", action: () => nav.pickArtwork({ album: album.id }) }, { label: Api.t("remove_cover"), icon: "remove", action: () => nav.removeArtwork({ album: album.id }) })
        more.push({ label: Api.t(Store.capabilities.deleteFromDisk ? "delete_album" : "remove_from_cache"),
            icon: "delete", destructive: true, action: () => nav.deleteAlbum(album) })
        entries.push({ divider: true }, ...more)
        entries.push({ divider: true }, { label: Api.t("mac_copy_link"), icon: "link", action: () => Api.call("GetAlbumWebUrl", { id: album.id }, reply => {
            if (reply.url)
                nav.copy(reply.url, Api.t("qt_copied"))
            else
                Store.raise(Api.t("share_no_album_page"))
        }) })
        entries.push(...Plugins.menuEntries("ACTION_PLACE_ALBUM", { album: album.id }))
        return entries
    }

    property var previousSections: []
    property var trail: []
    property var ahead: []
    readonly property bool canGoForward: ahead.length > 0

    property bool mini: false

    property var selection: null
    readonly property int selectionCount: selection ? selection.count : 0

    property var listFocus: null

    function take(owner) {
        if (selection && selection !== owner)
            selection.clear()
        selection = owner
    }

    function clearSelection() {
        if (selection)
            selection.clear()
    }

    signal paletteRequested(string query)
    property string shortcutQuery: ""
    signal shortcutsRequested
    signal shortcutEditorRequested
    property bool setupDecided: false
    signal fullScreenRequested
    signal fileRequested(var spec)
    signal batchEditRequested(var tracks)
    signal uploadRequested(var source)
    signal detailsRequested(var playlist)

    function forward() {
        if (ahead.length === 0)
            return
        const next = ahead[0]
        ahead = ahead.slice(1)
        if (next.section) {
            rememberSection()
            restoreSection(next)
            return
        }
        trail = trail.concat([next])
        nowPlaying = false
        pushRequested(next.page, next.properties)
    }

    readonly property var speeds: [0.5, 0.75, 1, 1.25, 1.5, 2]
    function speedMenu() {
        return speeds.map(speed => ({ label: speed + "×", checked: Math.abs(Store.speed - speed) < 0.01, action: () => Store.setSpeed(speed) }))
    }

    function sleepMenu() {
        const entries = [{ label: Api.t("crossfade_off"), checked: !Store.sleepArmed, action: () => Store.setSleep(0) }]
        for (const minutes of [5, 15, 30, 45, 60])
            entries.push({ label: Api.t("duration_minutes", { minutes }), checked: Store.sleepMinutes === minutes, action: () => Store.setSleep(minutes) })
        entries.push({ label: Api.t("mac_end_of_song"), checked: Store.sleepEndOfTrack, action: () => Store.setSleep(-1) })
        return entries
    }

    function visualizerMenu() {
        const current = UiPrefs.values.visualizer
        const locked = UiPrefs.locked("visualizer") || UiPrefs.values.motion === "off"
        return [
            { value: "off", label: Api.t("disabled") },
            { value: "bars", label: Api.t("visualizer_bars") },
            { value: "wave", label: Api.t("visualizer_wave") },
            { value: "mirror", label: Api.t("visualizer_mirror") },
            { value: "radial", label: Api.t("visualizer_radial") }
        ].map(item => ({
            label: item.label,
            checked: current === item.value,
            disabled: locked,
            action: () => UiPrefs.set("visualizer", item.value)
        }))
    }

    function pictureName(title, artist = "") {
        return [artist, title].map(value => value?.trim()).filter(Boolean).join(" - ")
    }
    function imageFileName(name) {
        const cleaned = (name || "").replace(/[\\/:*?"<>|\x00-\x1f]/g, "").trim()
        let stem = ""
        let bytes = 0
        for (const letter of cleaned) {
            bytes += encodeURIComponent(letter).replace(/%../g, ".").length
            if (bytes > 200) break
            stem += letter
        }
        return (stem.replace(/[.\s]+$/, "") || Api.t("mac_artwork")) + ".png"
    }

    function imageMenu(artwork, name, standalone = false) {
        if (!artwork?.target) return []
        function exportImage(path) {
            const xhr = new XMLHttpRequest()
            xhr.open("GET", Api.art(artwork, true, true))
            xhr.responseType = "arraybuffer"
            xhr.onreadystatechange = () => {
                if (xhr.readyState !== XMLHttpRequest.DONE) return
                if (xhr.status === 200 && Daemon.exportImage(xhr.response, path))
                    Store.raise(Api.t(path ? "image_saved" : "image_copied"))
                else
                    Store.raise(Api.t(path ? "image_save_failed" : "image_copy_failed",
                        { error: xhr.statusText || Api.t("library_read_failed") }), "NOTICE_LEVEL_ERROR")
            }
            xhr.send()
        }
        return [...(standalone ? [] : [{ divider: true }]), { label: Api.t("copy_image"), icon: "copy", action: () => exportImage("") },
            { label: Api.t("save_image"), icon: "download", action: () => nav.fileRequested({
                title: Api.t("save_image"), nameFilters: [Api.t("qt_png_format") + " (*.png)"], name: imageFileName(name), save: true, done: exportImage
            }) }]
    }

    function playingFrom(song) {
        const context = Store.queueContext
        const playlist = context.playlist?.id
        if (playlist) {
            const name = Store.playlists.find(item => item.id === playlist)?.name
            return name && { name, open: () => Nav.open("PlaylistPage", { playlistId: playlist, title: name }) }
        }
        const album = context.album?.id
        if (album) {
            const name = song?.album || album
            return { name, open: () => Nav.openAlbum(album, name) }
        }
        const genre = context.genre?.name
        if (genre) return { name: genre, open: () => Nav.open("GenrePage", { genre }) }
        const artist = context.artistKey
        const credit = artist && song?.credits?.find(item => item.key === artist)
        if (credit) return { name: credit.name, open: () => Nav.openArtist(artist, credit.name) }
        return null
    }

    function dontRecommend(track) {
        if (track && !Store.isFavorite(track.key) && Store.capabilities.dontRecommend)
            Api.call("DontRecommend", { key: track.key }, () => Store.raise(Api.t("mac_you_ll_hear_less_like_this")))
    }

    function miniAction() {
        return { label: Api.t("mini_player"), icon: "unfold", action: () => nav.mini = true }
    }
    function playbackMenu(includeMini = true) {
        const left = Store.sleepArmed && !Store.sleepEndOfTrack ? Math.max(1, Math.ceil((Store.sleepAt - Date.now()) / 60000)) : 0
        return [
            { label: Api.t("playback_speed") + (Store.speed === 1 ? "" : " · " + Store.speed + "×"), icon: "timer", submenu: true, action: () => nav.submenu(nav.speedMenu()) },
            { label: Store.sleepEndOfTrack ? Api.t("qt_sleep") : left > 0 ? Api.t("sleep_timer_left", { minutes: left }) : Api.t("sleep_timer"), icon: "timer", submenu: true, action: () => nav.submenu(nav.sleepMenu()) }
        ].concat(includeMini ? [miniAction()] : [], Application.screens.length > 1 ? [
            { label: Api.t("player_on_other_display"), icon: "open_full", action: () => nav.stageRequested() }
        ] : [])
    }

    function createMenu() {
        const entries = []
        if (Store.canEditPlaylists)
            entries.push({ label: Api.t("add_playlist"), icon: "playlist_add", action: () => nav.newPlaylist([]) })
        if (Store.capabilities.folders)
            entries.push({ label: Api.t("new_folder"), icon: "folder", action: () => nav.newPlaylistFolder() })
        if (Store.canEditPlaylists)
            entries.push({ label: Api.t("import_playlist"), icon: "open_new", submenu: true, action: () => nav.importPlaylist() })
        if (Store.capabilities.uploads)
            entries.push({ label: Api.t("upload_music"), icon: "open_new", action: () => nav.uploadRequested(Store.activeSource) })
        return entries
    }

    function newPlaylistFolder(playlist) {
        prompt({
            title: Api.t("new_folder"),
            icon: "folder",
            placeholder: Api.t("source_name"),
            confirm: Api.t("create"),
            input: true,
            requiredMessage: Api.t("folder_name_required"),
            done: name => Api.call("CreatePlaylistFolder", { name: name }, reply => {
                if (playlist && reply.id)
                    Api.call("MovePlaylist", { playlistId: playlist.id, folderId: reply.id })
            })
        })
    }

    function folderOf(playlistId) {
        return Store.playlistFolders.find(folder => (folder.playlistIds || []).indexOf(playlistId) >= 0) || null
    }

    function catalogPlaylistMenu(detail) {
        const entries = []
        const id = detail.id
        const owned = !!detail.privacy
        const refs = Store.marked(detail.actions || {})
        if (Store.capabilities.playlistDetails && owned)
            entries.push({ label: Api.t("playlist_edit_details"), icon: "edit", action: () => {
                const saved = Store.marks["details:" + id] || {}
                nav.detailsRequested(Object.assign({ id, name: detail.title, description: detail.description,
                    privacy: detail.privacy, catalog: true }, saved))
            } })
        if (Store.canEditPlaylists && (owned || (refs.saveRef && refs.saved !== false))) {
            entries.push({ label: Api.t(owned ? "delete_playlist" : "catalog_unsave"), icon: "delete", destructive: true,
                action: () => nav.confirmPlaylistRemoval({ id, name: detail.title }, false, owned ? "" : refs.saveRef, true) })
        }
        return entries
    }

    function confirmPlaylistRemoval(item, folder = false, unsave = "", catalog = false) {
        const source = Store.activeSource
        const service = Api.text(source?.service?.name) || source?.name || ""
        const args = { name: item.name, service }
        const body = folder ? "folder_delete_body" : unsave ? "playlist_unsave_body"
            : catalog || !Store.capabilities.folders ? "playlist_delete_body" : "playlist_delete_local_body"
        prompt({
            title: Api.t(folder ? "delete_folder" : unsave ? "playlist_unsave_title" : "playlist_delete_title"),
            icon: "delete", text: Api.t(body, args), destructive: true,
            confirm: Api.t(unsave ? "catalog_unsave" : "delete"),
            done: () => {
                if (Store.activeSource?.id !== source?.id)
                    return
                const method = unsave ? "Save" : folder ? "DeletePlaylistFolder" : "DeletePlaylist"
                Api.call(method, unsave ? { itemRef: unsave, saved: false } : { id: item.id }, () => {
                    if (Store.activeSource?.id !== source?.id)
                        return
                    if (unsave)
                        Store.mark("s:" + unsave, false)
                    const current = nav.trail[nav.trail.length - 1]
                    const properties = current?.properties
                    if ((catalog && properties?.kind === "CATALOG_ITEM_PLAYLIST" && properties.itemId === item.id)
                            || (!catalog && properties?.[folder ? "folderId" : "playlistId"] === item.id)) {
                        nav.back()
                        nav.ahead = []
                    }
                    const kind = folder ? "folder" : "playlist"
                    if (!catalog && Store.isPinned(kind, item.id))
                        Store.togglePin({ kind, id: item.id })
                    if (catalog)
                        CatalogCache.pages.delete(CatalogCache.key("CATALOG_ITEM_PLAYLIST", item.id))
                    Store.loadPlaylists()
                })
            }
        })
    }

    function folderMenu(folder) {
        return [
            pinEntry({ kind: "folder", id: folder.id, title: folder.name }),
            { label: Api.t("mac_rename") + "…", icon: "edit", action: () => nav.prompt({
                title: Api.t("rename_folder"), icon: "edit", value: folder.name, placeholder: Api.t("source_name"), confirm: Api.t("mac_rename"), input: true,
                requiredMessage: Api.t("folder_name_required"),
                done: name => { if (name !== folder.name) Api.call("RenamePlaylistFolder", { id: folder.id, name }) }
            }) },
            { label: Api.t("delete_folder"), icon: "delete", destructive: true, action: () => nav.confirmPlaylistRemoval(folder, true) }
        ]
    }

    function announceImport(reply) {
        const missing = (reply.missing || []).length
        Store.raise(missing === 0 ? Api.t("playlist_imported", { matched: reply.matched || 0 }) : Api.t("playlist_imported_partly", { matched: reply.matched || 0, missing }))
        if (Store.capabilities.sync)
            Store.startJob("JOB_KIND_PLAYLIST_SYNC")
        if (reply.id)
            Store.loadPlaylists()
    }

    function importPlaylist(kind = "") {
        const entries = [{ label: Api.t("qt_from_file") + "…", icon: "folder", action: () => fileRequested({
            title: Api.t("mac_import_playlist"), nameFilters: [Api.t("playlists") + " (*.m3u *.m3u8 *.csv)", Api.t("qt_all_files") + " (*)"],
            done: path => {
                const text = Daemon.readText(path)
                if (!text) {
                    Store.raise(Api.t("qt_read", { path }), "NOTICE_LEVEL_ERROR")
                    return
                }
                const file = path.split("/").pop()
                const name = file.replace(/\.[^.]*$/, "") || Api.t("qt_imported")
                if (/\.csv$/i.test(file))
                    Api.call("ImportExternalPlaylist", { csv: { name: name, text: text } }, nav.announceImport)
                else
                    Api.call("ImportPlaylist", { name: name, m3u: text, baseDir: path.slice(0, path.length - file.length - 1) }, nav.announceImport)
            }
        }) }, { label: Api.t("mac_import_link") + "…", icon: "link", action: () => nav.prompt({
            title: Api.t("import_playlist_link"), icon: "link", text: Api.t("mac_public_spotify_playlist_or_album_link"), placeholder: "https://", confirm: Api.t("import"), input: true,
            requiredMessage: Api.t("playlist_link_required"),
            done: link => Api.call("ImportExternalPlaylist", { link: link }, nav.announceImport)
        }) }]
        if (kind)
            entries[kind === "link" ? 1 : 0].action()
        else
            submenu(entries)
    }

    function exportPlaylist(playlist) {
        const name = (playlist.name || "").replace(/[\/\\:*?"<>|]/g, "_").trim() || Api.t("pinned_playlist")
        fileRequested({
            save: true, title: Api.t("export_m3u"), name: name + ".m3u8", nameFilters: [Api.t("playlists") + " (*.m3u8 *.m3u)"],
            done: path => Api.call("GetTracksByKeys", { keys: playlist.trackKeys || [] }, reply => {
                let text = "#EXTM3U\n"
                for (const track of reply.items || []) {
                    const seconds = track.durationMs ? Math.floor(track.durationMs / 1000) : -1
                    text += "#EXTINF:" + seconds + "," + track.artist + " - " + track.title + "\n"
                    text += (track.key.startsWith("/") ? track.key : "# " + track.key) + "\n"
                }
                const error = Daemon.writeText(path, text)
                Store.raise(error ? error : Api.t("playlist_exported", { count: (reply.items || []).length }), error ? "NOTICE_LEVEL_ERROR" : "NOTICE_LEVEL_INFO")
            })
        })
    }

    signal downloadUrl()

    function deleteTracks(tracks) {
        const one = tracks.length === 1
        const name = one ? tracks[0].title : Api.t("showcase_song_count", { count: tracks.length })
        const disk = !!Store.capabilities.deleteFromDisk
        prompt({
            title: one ? Api.t("mac_delete_named_arg1_question", { v1: name }) : Api.t("delete") + " · " + name,
            icon: "delete",
            text: Api.t(disk ? "delete_tracks_disk_body" : "delete_tracks_library_body", { name, count: tracks.length }),
            confirm: Api.t("delete"),
            destructive: true,
            done: () => Api.call("DeleteTracks", { keys: tracks.map(track => track.key), fromDisk: disk }, () => Store.raise(Api.t("qt_deleted", { name })))
        })
    }

    function deleteAlbum(album) {
        const disk = !!Store.capabilities.deleteFromDisk
        const name = album.title || Api.t("unknown_album")
        prompt({
            title: Api.t("mac_delete_named_arg1_question", { v1: name }),
            icon: "delete",
            text: disk ? Api.t("album_delete_disk_body", { name }) : Api.t("delete_tracks_library_body", { name, count: 1 }),
            confirm: Api.t("delete"),
            destructive: true,
            done: () => Api.call("DeleteAlbum", { id: album.id, fromDisk: disk }, () => {
                Store.raise(Api.t("qt_deleted", { name }))
                if (nav.trail[nav.trail.length - 1]?.properties?.albumId === album.id) nav.back()
            })
        })
    }

    function albumTracks(album, done) {
        Api.all("GetAlbumTracks", { id: album.id }, reply => reply.items || [], done)
    }

    function tracksMenu(tracks, clear, canDelete = false) {
        const keys = tracks.map(track => track.key)
        const favorite = keys.every(key => Store.isFavorite(key))
        const done = () => { if (clear) clear() }
        const entries = [
            { label: tracks[0].title + " +" + (tracks.length - 1), disabled: true },
            { label: Api.t("play_next"), icon: "queue", action: () => { Store.enqueue(tracks, true); done() } },
            { label: Api.t("add_to_queue"), icon: "playlist", action: () => { Store.enqueue(tracks, false); done() } },
            { divider: true },
            { label: Api.t(favorite ? "remove_from_favorites" : "add_to_favorites"), icon: favorite ? "favorite" : "favorite_border",
                action: () => { Store.setFavorites(keys, !favorite); done() } }
        ]
        if (Store.canEditPlaylists)
            entries.push({ label: Api.t("add_to_playlist"), icon: "playlist_add", submenu: true, action: () => nav.addToPlaylist(tracks) })
        if (Store.capabilities.ratings)
            entries.push({ label: Api.t("library_column_rating"), icon: "star", submenu: true, action: () => nav.rate(tracks) })
        const more = []
        if (Store.capabilities.editTags)
            more.push({ label: Api.t("mac_edit_info") + "…", icon: "edit", action: () => nav.batchEditRequested(tracks) })
        if (Store.capabilities.downloads)
            more.push(downloadAction(tracks, done))
        if (Store.capabilities.ripAudio)
            more.push({ label: Api.t("mac_save_audio_to") + "…", icon: "folder", action: () => nav.ripAudio(tracks) })
        if (Hub.canQueueJam)
            more.push({ label: Api.t("mac_add_to_jam"), icon: "group", action: () => Hub.enqueue(keys) })
        if (canDelete)
            more.push({ label: Api.t(Store.capabilities.deleteFromDisk ? "delete_from_disk" : "remove_from_library"),
                icon: "delete", destructive: true, action: () => nav.deleteTracks(tracks) })
        if (more.length > 0)
            entries.push({ divider: true }, ...more)
        entries.push(...Plugins.menuEntries("ACTION_PLACE_TRACK", { tracks: keys }))
        return entries
    }

    function artistMenu(artist) {
        const key = artist.key || artist.id
        const context = { artistKey: key }
        const entries = [
            { label: Api.t("play"), icon: "play", hero: true, action: () => Store.play(context) },
            { label: Api.t("shuffle"), icon: "shuffle", hero: true, action: () => Store.play(context, null, true) },
            { label: Api.t("play_next"), icon: "queue", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_PLAY_NEXT", context: context }) },
            { label: Api.t("add_to_queue"), icon: "playlist", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_APPEND", context: context }) }
        ]
        if (Store.capabilities.artistRadio)
            entries.push({ label: Api.t("mac_start_station"), icon: "radio", hero: true, action: () => Store.play({ artistRadio: { key: key } }) })
        entries.push(pinEntry({ kind: "artist", id: key, title: artist.name || "" }))
        if (Store.capabilities.follow)
            entries.push({ divider: true }, { label: Api.t("catalog_follow"), icon: "person", action: () => Api.call("Follow", { artistRef: key, follow: true }, () => Store.raise(Api.t("qt_following", { name: artist.name || "" }))) },
                { label: Api.t("catalog_unfollow"), icon: "remove", action: () => Api.call("Follow", { artistRef: key, follow: false }, () => Store.raise(Api.t("qt_unfollowed", { name: artist.name || "" }))) })
        if (Store.capabilities.editTags)
            entries.push({ divider: true }, { label: Api.t("change_photo") + "…", icon: "edit", action: () => nav.pickArtwork({ artistKey: key }) }, { label: Api.t("refresh_artist_image"), icon: "refresh", action: () => Api.call("RefreshArtistArtwork", { keys: [key], force: true }, () => Store.raise(Api.t("qt_searching"))) }, { label: Api.t("remove_photo"), icon: "remove", action: () => nav.removeArtwork({ artistKey: key }) })
        entries.push(...Plugins.menuEntries("ACTION_PLACE_ARTIST", { artist: key }))
        return entries
    }

    function pickArtwork(target) {
        fileRequested({
            title: Api.t("choose_image"), nameFilters: [Api.t("qt_images") + " (*.jpg *.jpeg *.png *.webp *.gif *.avif *.bmp)"],
            done: path => {
                const bytes = Daemon.readBase64(path)
                if (!bytes) {
                    Store.raise(Api.t("qt_read", { path }), "NOTICE_LEVEL_ERROR")
                    return
                }
                const ext = (path.split(".").pop() || "").toLowerCase()
                const type = ["png","webp","gif","avif","bmp"].includes(ext) ? "image/" + ext : "image/jpeg"
                Api.call("UploadArtwork", { target: target, contentType: type, bytes: bytes }, () => Store.raise(Api.t("qt_changed")))
            }
        })
    }

    function removeArtwork(target) {
        prompt({ title: Api.t("remove_cover"), text: Api.t("remove_cover_body"),
            icon:"delete", destructive:true, confirm:Api.t("remove_cover"),
            done: () => Api.call("RemoveArtwork", target, () => Store.raise(Api.t("qt_removed"))) })
    }

    function goPage(id, title) {
        go("page:" + id, { id: id, title: title })
    }

    // History outlives cached pages, so keep only the data needed to reopen them.
    function currentSection() {
        return { section, sourcePage, query, libraryTab, libraryFilters, settings, trail }
    }

    function rememberSection() {
        previousSections = previousSections.slice(-29).concat([currentSection()])
    }

    function restoreSection(entry) {
        sourcePage = entry.sourcePage
        query = entry.query
        if (entry.section === "library")
            libraryView(entry.libraryTab, entry.libraryFilters, false)
        if (entry.section === "settings")
            settings = entry.settings
        trail = entry.trail
        if (section === entry.section)
            sectionReset()
        else
            section = entry.section
    }

    function go(name, page = null) {
        if (name !== section || trail.length)
            rememberSection()
        if (name === "library" && (libraryTab === "favorites"
                || (libraryTab === "playlists" && !UiPrefs.values.hiddenNav.includes("playlists")))) {
            const nextTab = lastLibrary.tab === "playlists" && !UiPrefs.values.hiddenNav.includes("playlists")
                ? "songs" : lastLibrary.tab
            libraryFilters = nextTab === lastLibrary.tab ? lastLibrary.filters : ({})
            libraryTab = nextTab
        }
        sourcePage = page
        nowPlaying = false
        trail = []
        ahead = []
        if (section === name)
            sectionReset()
        section = name
        if (name !== "search")
            query = ""
    }

    function search(text) {
        if (section === "search" && !trail.length && query && query !== text)
            rememberSection()
        go("search")
        query = text
    }

    signal sectionReset

    function open(page, properties) {
        nowPlaying = false
        trail = trail.concat([{ page: page, properties: properties || {} }])
        ahead = []
        pushRequested(page, properties || {})
    }

    signal replaceRequested(string page, var properties)
    function replace(page, properties) {
        const entry = { page: page, properties: properties || {} }
        trail = trail.length > 0 ? trail.slice(0, -1).concat([entry]) : [entry]
        replaceRequested(page, properties || {})
    }

    // Ids in open detail pages belong to the source that listed them.
    function leaveSource() {
        previousSections = previousSections.map(entry => Object.assign({}, entry, { trail: [] }))
        ahead = []
        if (trail.length) {
            trail = []
            sectionReset()
        }
        if (section.startsWith("page:"))
            go("home")
    }

    function backOrParent() {
        if (canGoBack) {
            back()
            return
        }
        const current = trail[trail.length - 1]
        if (current?.page === "AlbumPage") openLibrary("albums")
        else if (current?.page === "ArtistPage") openLibrary("artists")
        else if (current?.page === "PlaylistPage") openLibrary("playlists")
        else go(Store.canDiscover ? "discover" : "home")
    }

    function back() {
        if (depth <= 1) {
            if (previousSections.length) {
                ahead = [currentSection()].concat(ahead)
                const previous = previousSections[previousSections.length - 1]
                previousSections = previousSections.slice(0, -1)
                restoreSection(previous)
            }
            return
        }
        if (trail.length > 0) {
            ahead = [trail[trail.length - 1]].concat(ahead)
            trail = trail.slice(0, -1)
        }
        backRequested()
    }

    signal sheetRequested(string name)
    function togglePane(name) {
        if (nowPlaying && ["lyrics", "queue", "panels"].includes(name)) {
            sheetRequested(name)
            return
        }
        if (paneOpen(name)) {
            const keepOther = paired && canPair
            paired = false
            pane = keepOther ? (name === "lyrics" ? "queue" : "lyrics") : ""
            return
        }
        paired = canPair && (pane === "queue" || pane === "lyrics") && name !== "panels"
        pane = name
    }

    function openAlbum(id, title) {
        if (id && !Store.offlineReads && Store.capabilities.albums === "ALBUM_PRESENTATION_REMOTE")
            open("CatalogPage", { kind: "CATALOG_ITEM_ALBUM", itemId: id, title: title || "" })
        else if (id)
            open("AlbumPage", { albumId: id, title: title || "" })
    }

    function openArtist(key, name) {
        if (key && !Store.offlineReads && Store.capabilities.artists === "ARTIST_PRESENTATION_REMOTE")
            open("CatalogPage", { kind: "CATALOG_ITEM_ARTIST", itemId: key, title: name || "" })
        else if (key)
            open("ArtistPage", { artistKey: key, name: name || "" })
    }

    function openArtistOf(track) {
        const credit = (track && track.credits || []).find(credit => credit.key)
        if (credit)
            openArtist(credit.key, credit.name)
        else if (track && track.artist) {
            go("search")
            query = track.artist
        }
    }

    function openItem(item) {
        if (item.track && (item.kind === "CATALOG_ITEM_TRACK" || item.kind === "CATALOG_ITEM_EPISODE" || item.kind === "CATALOG_ITEM_VIDEO"))
            Store.playTracks([item.track], 0)
        else
            open("CatalogPage", { kind: item.kind, itemId: item.id, title: item.title })
    }
}
