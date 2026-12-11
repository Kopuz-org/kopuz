pragma Singleton
import QtQuick

/// Where the window is: the rail's section, pages pushed on top of it, the search text, the
/// side pane and the full-window player.
QtObject {
    id: nav
    property string section: "home"
    property string query: ""
    /// "queue", "lyrics" or "" for none.
    property string pane: ""
    property string settings: "general"
    property string libraryTab: "songs"
    property bool nowPlaying: false
    /// Where the Kopuz look puts the places to go: "top" as tabs on the bar, or "left" down a sidebar.
    property string position: "top"
    property bool sidebarHidden: false

    /// Keep the navigation's place for this app.
    function setPosition(value) {
        position = value
        Api.call("SetFrontendPrefs", { frontend: "qt", entries: [{ key: "nav_position", value: value }] }, () => {}, () => {})
    }

    /// How many pages the section's stack holds, kept by the window.
    property int depth: 1
    readonly property bool canGoBack: depth > 1
    /// The top bar's search field should take the keyboard.
    signal focusSearchRequested
    /// Show first-run setup again.
    signal setupRequested
    /// The source page a "page:" section shows: `{ id, title }`.
    property var sourcePage: null

    signal pushRequested(string page, var properties)
    signal backRequested
    /// Show `entries` as a context menu at `point`, in window coordinates.
    signal menuRequested(var entries, point point)
    /// Put `text` on the clipboard; the window owns the text field that does it.
    signal copyRequested(string text)
    /// Ask for a line of text, or only a yes: `{ title, icon, text, placeholder, value, confirm,
    /// destructive, input, done(text) }`.
    signal promptRequested(var spec)
    /// Edit a song's tags in the window's sheet.
    signal editRequested(var track)
    /// Pick a folder, then `done(path)`.
    signal folderRequested(var done)

    /// Where the last menu opened, so a submenu opens in its place.
    property point menuPoint: Qt.point(0, 0)

    function submenu(entries) {
        menuRequested(entries, menuPoint)
    }

    function prompt(spec) {
        promptRequested(spec)
    }

    function newPlaylist(tracks) {
        prompt({
            title: qsTr("New playlist"),
            icon: "playlist_add",
            placeholder: qsTr("Name"),
            confirm: qsTr("Create"),
            input: true,
            done: name => Api.call("CreatePlaylist", { name: name, keys: (tracks || []).map(track => track.key) }, reply => {
                Store.raise(qsTr("Created %1").arg(name))
                if (reply.id)
                    nav.open("PlaylistPage", { playlistId: reply.id, title: name })
            })
        })
    }

    function addToPlaylist(tracks) {
        const entries = [{ label: qsTr("New playlist…"), icon: "add", action: () => nav.newPlaylist(tracks) }]
        if (Store.playlists.length > 0)
            entries.push({ divider: true })
        for (const playlist of Store.playlists)
            entries.push({ label: playlist.name, icon: "playlist", action: () => Api.call("AddPlaylistTracks", { id: playlist.id, keys: tracks.map(track => track.key) }, () => Store.raise(qsTr("Added to %1").arg(playlist.name))) })
        submenu(entries)
    }

    function rate(track) {
        const entries = []
        for (let stars = 0; stars <= 5; stars++) {
            const count = stars
            entries.push({ label: count === 0 ? qsTr("None") : "★".repeat(count) + "☆".repeat(5 - count), action: () => Api.call("SetStarRating", { key: track.key, stars: count }) })
        }
        submenu(entries)
    }

    function download(tracks) {
        Api.call("StartDownloads", { keys: tracks.map(track => track.key) }, () => Store.raise(tracks.length === 1 ? qsTr("Downloading %1").arg(tracks[0].title) : qsTr("Downloading %1 songs").arg(tracks.length)))
    }

    function ripAudio(tracks) {
        folderRequested(folder => Api.call("RipAudio", { keys: tracks.map(track => track.key), outputDir: folder }))
    }

    function copyLink(track) {
        Api.call("GetTrackWebUrl", { key: track.key }, reply => nav.copy(reply.url || track.artist + " - " + track.title, qsTr("Copied")))
    }

    function playlistMenu(playlist) {
        const context = { playlist: { id: playlist.id } }
        const entries = [
            { label: qsTr("Play"), icon: "play", action: () => Store.play(context) },
            { label: qsTr("Shuffle"), icon: "shuffle", action: () => Store.play(context, null, true) },
            { label: qsTr("Play Next"), icon: "queue", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_PLAY_NEXT", context: context }) },
            { label: qsTr("Add to Queue"), icon: "playlist", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_APPEND", context: context }) }
        ]
        if (Store.capabilities.playlistRadio)
            entries.push({ label: qsTr("Start Station"), icon: "radio", action: () => Store.play({ playlistRadio: { id: playlist.id } }) })
        if (Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE") {
            entries.push({ divider: true })
            entries.push({ label: qsTr("Rename…"), icon: "edit", action: () => nav.prompt({
                title: qsTr("Rename playlist"),
                icon: "edit",
                value: playlist.name,
                placeholder: qsTr("Name"),
                confirm: qsTr("Rename"),
                input: true,
                done: name => Api.call("RenamePlaylist", { id: playlist.id, name: name })
            }) })
            entries.push({ label: qsTr("Delete…"), icon: "delete", action: () => nav.prompt({
                title: qsTr("Delete %1?").arg(playlist.name),
                icon: "delete",
                text: qsTr("The playlist goes; its songs stay in your library."),
                confirm: qsTr("Delete"),
                destructive: true,
                done: () => Api.call("DeletePlaylist", { id: playlist.id })
            }) })
        }
        return entries
    }

    function copy(text, notice) {
        copyRequested(text)
        if (notice)
            Store.raise(notice)
    }

    function menu(entries, item, x, y) {
        menuPoint = item.mapToItem(null, x, y)
        menuRequested(entries, menuPoint)
    }

    /// What every song's menu offers.
    function trackMenu(track, play) {
        const entries = [
            { label: qsTr("Play"), icon: "play", action: play || (() => Store.playTracks([track], 0)) },
            { label: qsTr("Play Next"), icon: "queue", action: () => Store.enqueue([track], true) },
            { label: qsTr("Add to Queue"), icon: "playlist", action: () => Store.enqueue([track], false) }
        ]
        if (Store.capabilities.trackRadio)
            entries.push({ label: qsTr("Start Station"), icon: "radio", action: () => Store.play({ trackRadio: { key: track.key } }) })
        entries.push({ divider: true })
        const favorite = Store.isFavorite(track.key)
        entries.push({ label: favorite ? qsTr("Remove from Favorites") : qsTr("Add to Favorites"), icon: favorite ? "favorite" : "favorite_border", action: () => Store.setFavorite(track.key, !favorite) })
        if (Store.capabilities.ratings)
            entries.push({ label: qsTr("Rating"), icon: "star", submenu: true, action: () => nav.rate(track) })
        if (Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE")
            entries.push({ label: qsTr("Add to Playlist"), icon: "playlist_add", submenu: true, action: () => nav.addToPlaylist([track]) })
        if (Store.capabilities.dontRecommend)
            entries.push({ label: qsTr("Don't Recommend"), icon: "remove", action: () => Api.call("DontRecommend", { key: track.key }, () => Store.raise(qsTr("You'll hear less like this"))) })
        entries.push({ divider: true })
        if (track.albumId)
            entries.push({ label: qsTr("Go to Album"), icon: "album", action: () => nav.openAlbum(track.albumId, track.album) })
        if ((track.credits || []).some(credit => credit.key))
            entries.push({ label: qsTr("Go to Artist"), icon: "person", action: () => nav.openArtistOf(track) })
        const more = []
        if (Store.capabilities.editTags)
            more.push({ label: qsTr("Edit Info…"), icon: "edit", action: () => nav.editRequested(track) })
        if (Store.capabilities.downloads) {
            if (track.offline)
                more.push({ label: qsTr("Remove Download"), icon: "delete", action: () => Api.call("RemoveDownload", { key: track.key }) })
            else
                more.push({ label: qsTr("Download"), icon: "download", action: () => nav.download([track]) })
        }
        if (Store.capabilities.ripAudio)
            more.push({ label: qsTr("Save Audio To…"), icon: "folder", action: () => nav.ripAudio([track]) })
        if (Hub.room)
            more.push({ label: qsTr("Add to Jam"), icon: "group", action: () => Hub.enqueue([track.key]) })
        if (more.length > 0)
            entries.push({ divider: true }, ...more)
        entries.push(...Plugins.menuEntries("ACTION_PLACE_TRACK", { tracks: [track.key] }))
        entries.push({ divider: true }, { label: qsTr("Copy Link"), icon: "link", action: () => nav.copyLink(track) })
        return entries
    }

    /// What every album's menu offers.
    function albumMenu(album) {
        const context = { album: { id: album.id } }
        const entries = [
            { label: qsTr("Play"), icon: "play", action: () => Store.play(context) },
            { label: qsTr("Shuffle"), icon: "shuffle", action: () => Store.play(context, null, true) },
            { label: qsTr("Play Next"), icon: "queue", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_PLAY_NEXT", context: context }) },
            { label: qsTr("Add to Queue"), icon: "playlist", action: () => Api.call("SetQueue", { mode: "QUEUE_MODE_APPEND", context: context }) }
        ]
        if (Store.capabilities.albumRadio)
            entries.push({ label: qsTr("Start Station"), icon: "radio", action: () => Store.play({ albumRadio: { id: album.id } }) })
        if (Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE")
            entries.push({ label: qsTr("Add to Playlist"), icon: "playlist_add", submenu: true, action: () => Api.all("GetAlbumTracks", { id: album.id }, reply => ({ items: reply.items || [], total: reply.total || 0 }), tracks => nav.addToPlaylist(tracks)) })
        if (album.artistKey)
            entries.push({ divider: true }, { label: qsTr("Go to Artist"), icon: "person", action: () => nav.openArtist(album.artistKey, album.artist) })
        entries.push(...Plugins.menuEntries("ACTION_PLACE_ALBUM", { album: album.id }))
        return entries
    }

    function goPage(id, title) {
        sourcePage = { id: id, title: title }
        go("page:" + id)
    }

    function go(name) {
        nowPlaying = false
        if (name !== "search")
            query = ""
        section = name
    }

    /// Push a page such as "AlbumPage" over the current section.
    function open(page, properties) {
        nowPlaying = false
        pushRequested(page, properties || {})
    }

    function back() {
        backRequested()
    }

    function togglePane(name) {
        pane = pane === name ? "" : name
    }

    function openAlbum(id, title) {
        if (id)
            open("AlbumPage", { albumId: id, title: title || "" })
    }

    function openArtist(key, name) {
        if (key)
            open("ArtistPage", { artistKey: key, name: name || "" })
    }

    function openArtistOf(track) {
        const credit = (track && track.credits || []).find(credit => credit.key)
        if (credit)
            openArtist(credit.key, credit.name)
    }

    /// A source's own item: songs play, everything else opens its page.
    function openItem(item) {
        if (item.track && (item.kind === "CATALOG_ITEM_TRACK" || item.kind === "CATALOG_ITEM_EPISODE" || item.kind === "CATALOG_ITEM_VIDEO"))
            Store.playTracks([item.track], 0)
        else
            open("CatalogPage", { kind: item.kind, itemId: item.id, title: item.title })
    }
}
