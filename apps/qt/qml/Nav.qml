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
    property bool nowPlaying: false

    signal pushRequested(string page, var properties)
    signal backRequested
    /// Show `entries` as a context menu at `point`, in window coordinates.
    signal menuRequested(var entries, point point)
    /// Put `text` on the clipboard; the window owns the text field that does it.
    signal copyRequested(string text)

    function copy(text, notice) {
        copyRequested(text)
        if (notice)
            Store.raise(notice)
    }

    function menu(entries, item, x, y) {
        menuRequested(entries, item.mapToItem(null, x, y))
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
        if (Store.capabilities.playlists && Store.capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE") {
            for (const playlist of Store.playlists.slice(0, 8))
                entries.push({ label: qsTr("Add to %1").arg(playlist.name), icon: "playlist_add", action: () => Api.call("AddPlaylistTracks", { id: playlist.id, keys: [track.key] }, () => Store.raise(qsTr("Added to %1").arg(playlist.name))) })
        }
        entries.push({ divider: true })
        if (track.albumId)
            entries.push({ label: qsTr("Go to Album"), icon: "album", action: () => nav.openAlbum(track.albumId, track.album) })
        if ((track.credits || []).some(credit => credit.key))
            entries.push({ label: qsTr("Go to Artist"), icon: "person", action: () => nav.openArtistOf(track) })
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
        if (album.artistKey)
            entries.push({ divider: true }, { label: qsTr("Go to Artist"), icon: "person", action: () => nav.openArtist(album.artistKey, album.artist) })
        return entries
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
