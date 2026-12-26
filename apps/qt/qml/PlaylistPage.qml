import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    topPadding: 0
    property string playlistId
    property string title
    property var tracks: []
    property var positions: []
    property var loadedKeys: null
    property bool loaded: false
    property string failure: ""
    readonly property int unavailable: playlist ? Math.max(0, (playlist.trackKeys || []).length - tracks.length) : 0

    function keysMatch(a, b) {
        if (!a || !b || a.length !== b.length)
            return false
        for (let i = 0; i < a.length; ++i)
            if (a[i] !== b[i]) return false
        return true
    }

    readonly property var playlist: Store.playlists.find(item => item.id === playlistId) || null
    readonly property bool currentSnapshot: !!playlist && loaded && keysMatch(loadedKeys, playlist.trackKeys || [])
    readonly property bool editable: Store.capabilities.playlists === "PLAYLIST_CAPABILITY_ADD_REMOVE" || Store.capabilities.playlists === "PLAYLIST_CAPABILITY_REORDER"
    readonly property bool reorderable: Store.capabilities.playlists === "PLAYLIST_CAPABILITY_REORDER"
    readonly property bool canEdit: editable && currentSnapshot
    readonly property bool canReorder: reorderable && currentSnapshot

    function move(from, to) {
        if (!canReorder)
            return
        Api.call("ReorderPlaylist", { id: playlistId, from: positions[from], to: positions[to] })
    }

    function nudge(by) {
        if (!canReorder)
            return
        const at = column.current
        if (at >= 0 && at + by >= 0 && at + by < page.tracks.length) {
            page.move(at, at + by)
            column.current = at + by
        }
    }
    Shortcut { sequence: "Alt+Up"; enabled: page.canReorder && column.activeFocus && column.selection.count <= 1; onActivated: page.nudge(-1) }
    Shortcut { sequence: "Alt+Down"; enabled: page.canReorder && column.activeFocus && column.selection.count <= 1; onActivated: page.nudge(1) }
    readonly property real totalMs: tracks.reduce((sum, track) => sum + (track.durationMs || 0), 0)

    function removeTracks(indices) {
        if (!canEdit || !playlist)
            return
        const slots = indices.map(i => positions[i]).filter(i => i !== undefined).sort((a, b) => a - b)
        if (slots.length)
            Nav.removePlaylistRows(playlist, slots, reorderable)
    }

    property int serial: 0
    property bool dirty: false
    function scheduleLoad() {
        if (page.visible) {
            dirty = false
            load()
        } else {
            dirty = true
        }
    }
    onPlaylistChanged: scheduleLoad()
    Connections {
        target: Store
        function onPlaylistsLoadedChanged() { page.scheduleLoad() }
        function onDownloadsChanged() { page.scheduleLoad() }
        function onSourceIdChanged() {
            page.scheduleLoad()
            page.refreshed = false
            if (page.visible && page.canRefresh) page.refresh()
        }
    }
    property bool refreshed: false
    readonly property bool canRefresh: !!Store.capabilities.sync && !Store.offlineReads && !!playlistId
    onVisibleChanged: {
        if (!visible)
            refreshed = false
        else {
            if (dirty) {
                dirty = false
                load()
            }
            if (canRefresh && !refreshed)
                refresh()
        }
    }
    onCanRefreshChanged: if (visible && canRefresh && !refreshed) refresh()
    function refresh() {
        refreshed = true
        Api.call("RefreshPlaylist", { id: playlistId }, () => Store.loadPlaylists())
    }
    Component.onCompleted: {
        load()
        if (visible && canRefresh && !refreshed)
            refresh()
    }

    function load() {
        const mine = ++serial
        failure = ""
        const keys = playlist ? (playlist.trackKeys || []).slice() : []
        if (keys.length === 0) {
            tracks = []
            positions = []
            loadedKeys = playlist ? [] : null
            loaded = !!playlist || Store.playlistsLoaded || !!Store.playlistsError
            if (!playlist) failure = Store.playlistsError
            return
        }
        if (!tracks.length)
            loaded = false
        Api.call("GetTracksByKeys", { keys: keys }, reply => {
            if (!page || mine !== page.serial)
                return
            const byKey = {}
            for (const track of reply.items || [])
                byKey[track.key] = track
            const shown = []
            const occurrences = new Map()
            const at = []
            keys.forEach((key, index) => {
                if (byKey[key]) {
                    const occurrence = occurrences.get(key) || 0
                    occurrences.set(key, occurrence + 1)
                    shown.push(Object.assign({}, byKey[key], { selectionId: occurrence + ":" + key }))
                    at.push(index)
                }
            })
            page.tracks = shown
            page.positions = at
            page.loadedKeys = keys
            page.loaded = true
        }, error => {
            if (!page || mine !== page.serial)
                return
            page.loadedKeys = null
            page.failure = error.message || Api.t("qt_error")
            page.loaded = true
        })
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 120
        visible: page.loaded && (page.failure !== "" || !page.playlist)
        error: page.failure !== ""
        icon: "playlist"
        title: page.failure !== "" ? Api.t("qt_playlist_load") : Api.t("playlist_not_found")
        detail: page.failure !== "" ? page.failure : Api.t("qt_missing")
        actionLabel: page.failure !== "" ? Api.t("update_retry") : Api.t("go_back")
        onAction: page.failure === "" ? Nav.back() : page.playlist ? page.load() : Store.loadPlaylists()
    }

    LoadingHero { visible: !page.loaded && !page.playlist }

    readonly property string barTitle: hero.title
    Hero {
        id: hero
        viewportHeight: page.height - page.controls
        visible: page.failure === "" && !!page.playlist
        artwork: page.playlist && page.playlist.artwork ? page.playlist.artwork : page.tracks.length > 0 ? page.tracks[0].artwork || null : null
        icon: "playlist"
        kicker: Api.t("pinned_playlist")
        pickCover: page.editable ? () => Nav.pickArtwork({ playlist: page.playlistId }) : null
        coverMenu: page.playlist ? () => Nav.playlistMenu(page.playlist) : null
        title: page.playlist ? page.playlist.name : page.title
        detail: Api.joined([page.tracks.length > 0 ? Api.t("showcase_song_count", {count:page.tracks.length}) : "", page.totalMs > 0 ? Api.clock(page.totalMs) : ""])

        Row {
            spacing: Theme.material ? 2 : 10
            TextButton {
                text: Api.t("play")
                icon: "play"
                kind: "filled"
                connected: Theme.material
                first: true
                disabled: page.tracks.length === 0
                onClicked: Store.play({ playlist: { id: page.playlistId } })
            }
            TextButton {
                text: Api.t("shuffle")
                icon: "shuffle"
                kind: "tonal"
                connected: Theme.material
                last: true
                disabled: page.tracks.length === 0
                onClicked: Store.play({ playlist: { id: page.playlistId } }, null, true)
            }
        }
        TextButton {
            visible: !!Store.capabilities.playlistRadio
            text: Api.t("radio_station_col")
            icon: "radio"
            kind: Theme.material ? "tonal" : "outlined"
            onClicked: Store.play({ playlistRadio: { id: page.playlistId } })
        }
        DownloadToggle { tracks: page.tracks }
        IconButton {
            visible: page.tracks.length > 0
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
            visible: !!page.playlist
            icon: "more"
            kind: Theme.material ? "tonal" : "standard"
            tip: Api.t("more_options")
            onClicked: Nav.menu(Nav.headerMenu(Nav.playlistMenu(page.playlist)), more, 0, more.height + 4)
        }
    }

    TrackTable {
        id: listing
        objectName: "playlistTable"
        facet: "playlist"
        fixed: true
        available: column.width
        rows: page.tracks
        selection: column.selection
    }
    TableHeader {
        objectName: "playlistHeader"
        Layout.leftMargin: Theme.spacing.large
        Layout.bottomMargin: -page.gap
        visible: !listing.stacked && page.tracks.length > 0
        sortable: false
        table: listing
    }
    TrackColumn {
        primaryList: true
        menuDelete: !!Store.capabilities.deleteFromDisk
        table: listing
        reorder: page.canReorder ? page.move : null
        removeRows: page.canEdit ? indices => page.removeTracks(indices) : null
        id: column
        tracks: page.tracks
        context: page.tracks.length === (page.playlist ? (page.playlist.trackKeys || []).length : 0) ? { "playlist": { "id": page.playlistId } } : null
        extraMenu: page.canEdit ? (track, index) => {
            const entries = []
            if (page.canReorder && index > 0)
                entries.push({ label: Api.t("move_up"), icon: "arrow_up", action: () => page.move(index, index - 1) })
            if (page.canReorder && index < page.tracks.length - 1)
                entries.push({ label: Api.t("move_down"), icon: "arrow_down", action: () => page.move(index, index + 1) })
            entries.push({
                label: Api.t("remove_from_playlist"), icon: "remove",
                action: () => page.removeTracks([index])
            })
            return entries
        } : null
    }

    LoadingBands {
        rows: 10
        tiles: false
        visible: !page.loaded && !!page.playlist
    }

    AppText {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: page.loaded && page.failure === "" && page.unavailable > 0 && page.tracks.length > 0
        text: [Api.t("track_count", {count:page.unavailable}), Api.t("playlist_tracks_unavailable"),
               Api.t("playlist_tracks_unavailable_detail")].join(" · ")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        wrapMode: Text.Wrap
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 24
        visible: page.loaded && page.failure === "" && !!page.playlist && page.tracks.length === 0
        icon: "playlist"
        actionLabel: page.canRefresh ? Api.t("refresh") : ""
        onAction: page.refresh()
        title: page.unavailable > 0 ? Api.t("playlist_tracks_unavailable") : Api.t("playlist_empty")
        detail: page.unavailable > 0 ? Api.t("playlist_tracks_unavailable_detail") : page.editable ? Api.t("playlist_empty_detail") : ""
    }
}
