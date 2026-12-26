import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    topPadding: 0
    property string albumId
    property string title
    property var album: null
    property var albumIds: []
    property var allTracks: []
    readonly property var tracks: Store.offlineReads ? allTracks.filter(track => track.offline || track.cached) : allTracks
    readonly property var context: Store.offlineReads || albumIds.length > 1 ? null : { album: { id: albumId } }
    property int serial: 0
    property bool loaded: false
    property bool missing: false
    property string failure: ""
    readonly property bool broken: missing || failure !== ""

    readonly property int stamp: Store.generation("TABLE_ALBUMS") + Store.generation("TABLE_TRACKS")
    onStampChanged: load()
    Component.onCompleted: load()

    readonly property real totalMs: tracks.reduce((sum, track) => sum + (track.durationMs || 0), 0)

    // Nav.replace swaps whichever page is on screen, so a late answer waits for this one.
    property bool redirect: false
    onRedirectChanged: follow()
    onVisibleChanged: follow()
    // A local album's id comes from its tags, so a rename moves its songs to another id.
    property var moved: null
    property string anchor
    onMovedChanged: follow()
    function relocate(key) {
        const mine = serial
        Api.call("GetTracksByKeys", { keys: [key] }, reply => {
            if (!page || mine !== page.serial)
                return
            const track = reply.items?.[0]
            if (track?.albumId && track.albumId !== page.albumId)
                page.moved = track
            else
                page.missing = true
        }, () => {
            if (page && mine === page.serial)
                page.missing = true
        })
    }
    function follow() {
        if (moved && visible) {
            const { albumId: id, album: name, artist } = moved
            moved = null
            if (Store.isPinned("album", albumId))
                Store.setPins(Store.pins.map(pin => pin.kind === "album" && pin.id === albumId
                    ? { kind: "album", id, title: name, subtitle: artist } : pin))
            Nav.replace("AlbumPage", { albumId: id, title: name })
            return
        }
        if (!redirect || !visible) return
        redirect = false
        Nav.replace("CatalogPage", { kind: "CATALOG_ITEM_ALBUM", itemId: albumId, title })
    }

    function load() {
        const mine = ++serial
        missing = false
        failure = ""
        loaded = false
        function read(ids, error) {
            if (!page || mine !== page.serial)
                return
            page.albumIds = ids
            const editions = new Array(ids.length)
            let pending = ids.length
            function settle() {
                if (--pending || !page || mine !== page.serial)
                    return
                const rows = [].concat(...editions).filter(Boolean)
                if (ids.length > 1)
                    rows.sort((a, b) => (a.discNumber || 1) - (b.discNumber || 1) || (a.trackNumber || 0) - (b.trackNumber || 0))
                page.allTracks = rows
                page.loaded = true
                if (rows.length) {
                    page.anchor = rows[0].key
                    return
                }
                if (error)
                    page.failure = error
                else if (!page.album && page.anchor && Store.capabilities.scanFolders)
                    page.relocate(page.anchor)
                else if (!page.album && page.albumId && !Store.offlineReads && Store.capabilities.discover)
                    page.redirect = true
                else
                    page.missing = !page.album
            }
            ids.forEach((id, index) => {
                Api.all("GetAlbumTracks", { id }, reply => reply.items || [], items => {
                    editions[index] = items
                    settle()
                }, reason => {
                    error = reason.message
                    settle()
                })
            })
        }
        const id = albumId
        Api.call("GetAlbum", { id }, reply => {
            if (!page || mine !== page.serial)
                return
            const album = reply.album
            page.album = album || null
            if (!album?.artistKey || !album.title || !Store.capabilities.scanFolders) {
                read([id])
                return
            }
            // Local album IDs include the directory, even when discs share their tags.
            Api.all("GetAlbums", { query: { artistKey: album.artistKey, search: album.title } },
                result => result.albums || [], albums => {
                    const matches = albums.filter(item => item.title === album.title && item.artistKey === album.artistKey
                        && (item.year || 0) === (album.year || 0))
                    read([...new Set([id].concat(matches.map(item => item.id)))])
                }, () => read([id]))
        }, reason => read([id], reason.code === 5 ? "" : reason.message))
    }

    function play(shuffle) {
        if (context)
            Store.play(context, null, shuffle)
        else
            Store.playTracks(tracks, null, shuffle)
    }

    RipDialog { id: rip; tracks: page.tracks }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.broken
        error: page.failure !== ""
        icon: "album"
        title: page.failure !== "" ? Api.t("qt_album_load") : Api.t("album_not_found")
        detail: page.failure !== "" ? page.failure : Api.t("qt_missing")
        actionLabel: page.failure !== "" ? Api.t("update_retry") : Api.t("go_back")
        onAction: page.failure !== "" ? page.load() : Nav.back()
    }

    readonly property string barTitle: hero.title
    LoadingHero { visible: !page.broken && !hero.visible }
    Hero {
        id: hero
        viewportHeight: page.height - page.controls
        visible: !page.broken && (page.loaded || !!page.album || page.tracks.length > 0)
        artwork: page.album ? page.album.artwork || null : page.tracks.length > 0 ? page.tracks[0].artwork || null : null
        kicker: Api.t("album")
        openSubtitle: page.album?.artistKey ? () => Nav.openArtist(page.album.artistKey, page.album.artist) : null
        pickCover: Store.capabilities.editTags ? () => Nav.pickArtwork({ album: page.albumId }) : null
        clearCover: Store.capabilities.editTags ? () => Nav.removeArtwork({ album: page.albumId }) : null
        coverMenu: () => Nav.albumMenu(page.album || { id: page.albumId })
        title: page.album ? page.album.title : page.title
        subtitle: page.album ? page.album.artist : ""
        detail: Api.joined([page.album && page.album.year ? String(page.album.year) : "", page.album ? page.album.genre : "",
            page.tracks.length > 0 ? Api.t("showcase_song_count", {count:page.tracks.length}) : "", page.totalMs > 0 ? Api.clock(page.totalMs) : ""])

        Row {
            spacing: Theme.material ? 2 : 10
            TextButton {
                text: Api.t("play")
                icon: "play"
                kind: "filled"
                connected: Theme.material
                first: true
                disabled: page.tracks.length === 0
                onClicked: page.play(false)
            }
            TextButton {
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: "tonal"
                connected: Theme.material
                last: true
                disabled: page.tracks.length === 0
                onClicked: page.play(true)
            }
        }
        IconButton {
            visible: !!Store.capabilities.albumRadio
            icon: "radio"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("radio_station_col")
            onClicked: Store.play({ albumRadio: { id: page.albumId } })
        }
        DownloadToggle { tracks: page.tracks }
        IconButton {
            visible: !!Store.capabilities.ripAudio
            disabled: !page.tracks.length
            icon: "album"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("cd_rip_flac")
            onClicked: rip.open()
        }
        IconButton {
            visible: column.selectable && page.tracks.length > 0
            icon: "check"
            kind: Theme.material ? "tonal" : "standard"
            toggle: true
            objectName: "pickAll"
            checked: column.selection.everything
            tip: Api.t(checked ? "deselect_all_tracks" : "select_all_tracks")
            onClicked: checked ? column.selection.clear() : column.selection.all()
        }
        IconButton {
            id: more
            icon: Theme.material ? "more" : "more_horiz"
            kind: Theme.material ? "tonal" : "outlined"
            tip: Api.t("more_options")
            onClicked: Nav.menu(Nav.albumMenu(page.album || { id: page.albumId }), more, 0, more.height)
        }
    }

    TrackColumn {
        primaryList: true
        selectable: Store.capabilities.albums !== "ALBUM_PRESENTATION_REMOTE"
        canDelete: selectable && !!Store.capabilities.deleteFromDisk
        id: column
        tracks: page.tracks
        context: page.context
        groupDiscs: true
        numbered: true
        showsAlbum: false
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loaded && !page.broken && !page.tracks.length
        icon: "album"
        title: Api.t(Store.offlineReads ? "library_empty_offline" : "no_tracks_found")
        actionLabel: Api.t("update_retry")
        onAction: page.load()
    }

    PluginPanels {
        place: "PANEL_PLACE_ALBUM"
        target: page.albumId ? { albumId: page.albumId } : ({})
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: !page.loaded
    }
}
