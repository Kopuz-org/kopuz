import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Kopuz

Popup {
    id: box
    parent: Overlay.overlay
    scale: Desktop.uiScale
    transformOrigin: Popup.TopLeft
    x: Math.round((parent.width - width * scale) / 2)
    y: Math.round(parent.height * 0.12)
    width: Math.min(620, parent.width / Desktop.uiScale - 48)
    height: Math.min(implicitHeight, parent.height * 0.76 / Desktop.uiScale)
    modal: true
    focus: true
    padding: 0
    closePolicy: Popup.CloseOnPressOutside | (targetRow ? Popup.NoAutoClose : Popup.CloseOnEscape)

    property string query: ""
    property var results: ({})
    property var suggestions: []
    property bool loading: false
    property bool failed: false
    property var targetRow: null
    property var playlistActions: []
    property string heldKey: ""
    readonly property var prefixes: ({ ">": "commands", "@": "artists", "#": "albums", ":": "playlists" })
    readonly property string mode: targetRow ? "" : prefixes[query.trim().charAt(0)] || ""
    readonly property string needle: mode ? query.trim().slice(1).trim() : query.trim()
    readonly property bool stale: results.query !== needle
    property int current: 0
    property int serial: 0

    function searchAction(text) {
        return { label: Api.t("palette_all_results", { query: text }), icon: "search",
            run: () => Nav.search(text), key: "q:" + text }
    }

    Connections {
        target: CatalogCache
        function onSourceChanged() { if (box.targetRow) box.close() }
    }

    function drill() {
        const row = picks[current]
        if (targetRow || !row?.menu) return
        const actions = row.menu().filter(item => item.action && !item.disabled)
        const target = { label: row.label, actions }
        targetRow = target
        field.text = query = ""
        loading = false
        current = 0
        if (row.catalog?.kind === "CATALOG_ITEM_PLAYLIST") {
            CatalogCache.get(row.catalog.kind, row.catalog.id, detail => {
                if (box.targetRow === target && detail.privacy)
                    box.playlistActions = Nav.catalogPlaylistMenu(detail)
            }, Api.diagnostic("GetCatalogDetail"))
        }
    }
    function back() {
        if (!targetRow) {
            close()
            return
        }
        targetRow = null
        playlistActions = []
        field.text = query = ""
        current = 0
        field.forceActiveFocus()
    }

    readonly property PopupCount counter: PopupCount { shown: box.visible }
    onClosed: {
        targetRow = null
        playlistActions = []
    }

    function show(seed) {
        query = seed || ""
        field.text = query
        heldKey = ""
        current = 0
        open()
        field.forceActiveFocus()
        field.selectAll()
    }

    onOpened: field.forceActiveFocus()

    Overlay.modal: Rectangle { color: Theme.alpha(Theme.scrim, Theme.scrimOpacity) }

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.fastEffects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastEffects }
        NumberAnimation { property: "scale"; from: (Theme.material ? 0.94 : 0.96) * Desktop.uiScale; to: Desktop.uiScale; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.fastEffects; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastEffects }
    }

    background: Elevation {
        radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
        color: Theme.surfaceContainerHigh
    }

    readonly property var places: [
        { command: "nav.library", label: Api.t("library"), icon: "library", go: () => Nav.go("library") },
        { command: "app.settings", label: Api.t("settings"), icon: "settings", go: () => Nav.go("settings") },
        { command: "nav.home", label: Api.t("home"), icon: "home", go: () => Nav.go("home") },
        { command: "nav.discover", label: Api.t("discover"), icon: "explore", go: () => Nav.go("discover"), when: () => Store.canDiscover },
        { label: Api.t("search"), icon: "search", go: () => Nav.go("search") },
        { label: Api.t("search_filter_songs"), icon: "note", go: () => Nav.openLibrary("songs") },
        { label: Api.t("favorites"), icon: "favorite", go: () => Nav.openLibrary("favorites") },
        { label: Api.t("albums"), icon: "album", go: () => Nav.openLibrary("albums") },
        { label: Api.t("artists"), icon: "person", go: () => Nav.openLibrary("artists") },
        { label: Api.t("playlists"), icon: "playlist", go: () => Nav.openLibrary("playlists") },
        { label: Api.t("genres"), icon: "category", go: () => Nav.openLibrary("genres") },
        { label: Api.t("folders"), icon: "folder", go: () => Nav.openLibrary("folders"), when: () => !!Store.capabilities.scanFolders },
        { command: "nav.radio", label: Api.t("radio"), icon: "radio", go: () => Nav.go("radio") },
        { command: "nav.stats", label: Api.t("listening_show_stats"), icon: "stats", go: () => Nav.go("stats") },
        { command: "nav.downloads", label: Api.t("downloads"), icon: "download", go: () => Nav.go("downloads") }
    ]

    function score(text, value) {
        const raw = text || ""
        const lower = raw.toLowerCase()
        const typed = value.trim().toLowerCase()
        if (!typed)
            return 0
        let previous = -1
        let total = 0
        for (const letter of typed.replace(/\s/g, "")) {
            const at = lower.indexOf(letter, previous + 1)
            if (at < 0)
                return null
            total += previous < 0 ? -2 * Math.min(at, 8)
                : previous + 1 === at ? 40 : -4 * Math.min(at - previous - 1, 8)
            if (!at || /\W/.test(raw[at - 1]) || (/[a-z]/.test(raw[at - 1]) && /[A-Z]/.test(raw[at])))
                total += 60
            previous = at
        }
        total += lower === typed ? 1000 : lower.startsWith(typed) ? 400 : 0
        return total - Math.floor(raw.length / 4)
    }

    function rank(items) {
        if (!needle)
            return items
        return items.map((item, at) => Object.assign({}, item, { rank: score(item.label, needle), at }))
            .filter(item => item.rank !== null).sort((a, b) => b.rank - a.rank || a.label.length - b.label.length || a.at - b.at)
    }

    function playHit(tracks, index, kind) {
        if (Store.capabilities.searchRadio && kind !== "CATALOG_ITEM_EPISODE")
            Store.play({ trackRadio: { key: tracks[index].key } })
        else
            Store.playTracks(tracks, index)
    }

    function catalogActions(hit) {
        const entries = Nav.catalogMenu(hit)
        if (hit.kind === "CATALOG_ITEM_ARTIST")
            entries.push(...Plugins.menuEntries("ACTION_PLACE_ARTIST", { artist: hit.id }))
        if (hit.kind === "CATALOG_ITEM_ALBUM")
            entries.push(...Plugins.menuEntries("ACTION_PLACE_ALBUM", { album: hit.id }))
        return entries
    }

    function suggestion(item) {
        const hit = item.item
        if (!hit)
            return { label: item.text, key: "suggest:" + item.text, icon: item.fromHistory ? "history" : "search",
                run: () => Nav.search(item.text) }
        return { label: hit.title, detail: hit.subtitle, key: "suggest:" + hit.kind + ":" + hit.id, art: hit.artwork, catalog: hit,
            run: () => hit.track ? box.playHit([hit.track], 0, hit.kind) : Nav.openItem(hit), menu: () => box.catalogActions(hit) }
    }

    readonly property var rows: {
        if (!box.visible)
            return []
        const out = []
        const add = (title, items, limit, loading = false) => {
            if (!items.length && !loading)
                return
            out.push({ head: title, busy: loading })
            out.push(...items.slice(0, limit))
        }
        if (targetRow) {
            const actions = targetRow.actions.concat(playlistActions).map((entry, index) => ({
                label: entry.label, icon: entry.icon, run: entry.action, danger: !!entry.destructive,
                detail: entry.plugin, key: entry.plugin ? "plugin:" + entry.plugin + ":" + entry.pluginId : "action:" + index
            }))
            add(targetRow.label, rank(actions.filter(row => !row.detail)), actions.length)
            add(Api.t("plugins"), rank(actions.filter(row => row.detail)), 4)
            if (!out.length)
                out.push({ head: Api.t("no_results_found", { query: needle }) })
            return out
        }
        const all = !mode
        const commands = Commands.list.filter(command => command.palette !== false && Commands.applies(command))
            .map((command, at) => ({ command, at, group: Commands.groupIndex(command) }))
            .sort((a, b) => a.group - b.group || a.at - b.at).map(item => item.command)
            .map(command => ({ label: command.dynamicLabel ? command.dynamicLabel() : command.label, detail: command.group, icon: command.icon,
                hint: command.keys.length ? Commands.keyLabel(command.keys[0]) : "", run: command.run, key: "c:" + command.id }))
        for (const source of Commands.switchable)
            commands.push({ label: Api.t("switch_to_source", { source: source.name || source.id }), icon: "cloud", service: source.service?.icon,
                run: () => Store.selectSource(source.id), key: "c:source.switch:" + source.id })
        const destinations = places.filter(place => !place.when || place.when())
            .map(place => {
                const key = place.command && Commands.get(place.command)?.keys[0]
                return { label: place.label, icon: place.icon, run: place.go, key: "p:" + place.label,
                    hint: key ? Commands.keyLabel(key) : "" }
            })
        if ((all || mode === "commands") && UiPrefs.values.currentTrackFirst && Store.track) {
            const actions = Nav.trackMenu(Store.track).filter(entry => !entry.divider && entry.action)
                .map(entry => ({ label: entry.label, icon: entry.icon, run: entry.action, danger: !!entry.destructive, key: "n:" + entry.label }))
            add(Api.t("palette_current_track", { title: Store.track.title }), rank(actions), 8)
        }
        if (all && !needle) {
            if (UiPrefs.values.history) {
                const recent = UiPrefs.values.recentActions.filter(key => typeof key === "string")
                add(Api.t("palette_recent_commands"), recent.map(key => commands.find(row => row.key === key)).filter(Boolean), UiPrefs.values.recents)
                add(Api.t("palette_recent_searches"), recent.filter(key => key.startsWith("q:")).map(key => ({
                    label: key.slice(2), icon: "history", key, refill: true
                })), UiPrefs.values.recents)
            }
            add(Api.t("palette_navigate"), destinations, destinations.length)
        }
        if (all || mode === "commands") {
            const plugins = Plugins.actionsFor("ACTION_PLACE_PALETTE").map(action => ({
                key: "plugin:" + action.plugin + ":" + action.id, icon: "extension", label: action.label,
                detail: action.plugin, run: () => Plugins.run(action, {})
            }))
            add(Api.t("palette_commands"), rank(commands).slice(0, 8).concat(rank(plugins).slice(0, 4)), 12)
        }
        if (all && needle) {
            add(Api.t("palette_suggestions"), suggestions.map(item => box.suggestion(item)), 4)
            const tracks = results.tracks || []
            const hits = tracks.map((track, index) => ({
                label: track.title, detail: track.artist, art: track.artwork, inert: box.stale,
                run: () => box.playHit(tracks, index, results.kinds?.[index]),
                menu: () => Nav.trackMenu(track, { actions: results.actions?.[index] }), key: "t:" + track.key
            }))
            add(Api.t("tracks"), failed ? [{ key: "retry", label: Api.t("palette_search_failed"), icon: "refresh",
                detail: Api.t("retry"), retry: true }] : hits, 8, loading)
        }
        if ((all && needle) || mode === "albums")
            add(Api.t("albums"), (results.albums || []).map(album => ({
                label: album.title, detail: album.artist, art: album.artwork, inert: box.stale,
                run: () => Nav.openAlbum(album.id, album.title), menu: () => album.kind ? box.catalogActions(album) : Nav.albumMenu(album), key: "a:" + album.id
            })), 8)
        if ((all && needle) || mode === "artists")
            add(Api.t("artists"), (results.artists || []).map(artist => ({
                label: artist.name, icon: "person", art: artist.artwork, inert: box.stale,
                run: () => Nav.openArtist(artist.key, artist.name), menu: () => artist.catalog ? box.catalogActions(artist.catalog) : Nav.artistMenu(artist), key: "r:" + artist.key
            })), 8)
        if ((all && needle) || mode === "playlists") {
            const playlists = Store.playlists.map(playlist => ({
                label: playlist.name, detail: Api.t("playlist_track_count", { count: (playlist.trackKeys || []).length }),
                icon: "playlist", art: playlist.artwork, run: () => Nav.open("PlaylistPage", { playlistId: playlist.id, title: playlist.name }),
                menu: () => Nav.playlistMenu(playlist), key: "l:" + playlist.id
            }))
            const folders = Store.playlistFolders.map(folder => ({
                label: folder.name, icon: "folder", run: () => Nav.open("PlaylistFolderPage", { folderId: folder.id }),
                menu: () => Nav.folderMenu(folder), key: "f:" + folder.id
            }))
            add(Api.t("playlists"), rank(playlists.concat(folders)), 8)
        }
        if (all && needle) {
            add(Api.t("playlists"), (results.playlists || []).map(hit => ({
                label: hit.title, detail: hit.subtitle, art: hit.artwork, inert: box.stale, catalog: hit,
                run: () => Nav.openItem(hit), menu: () => box.catalogActions(hit), key: "catalog:" + hit.id
            })), 8)
            add(Api.t("palette_navigate"), rank(destinations), 4)
            add(Api.t("settings"), rank(SettingsIndex.entries), 6)
        }
        if (!out.length && !loading)
            out.push({ head: needle ? Api.t("no_results_found", { query: needle }) : Api.t("palette_empty") })
        if (needle && all)
            add(Api.t("discover"), [box.searchAction(needle)], 1)
        return out
    }

    readonly property var picks: rows.filter(row => !row.head && !row.inert)
    onPicksChanged: {
        const index = heldKey ? picks.findIndex(row => row.key === heldKey) : -1
        current = Math.max(0, index)
        if (list && picks.length)
            list.positionViewAtIndex(rows.indexOf(picks[current]), ListView.Contain)
    }

    onQueryChanged: {
        ++serial
        heldKey = ""
        current = 0
        suggestions = []
        loading = !targetRow && !mode && !!needle
        failed = false
        if (targetRow) debounce.stop()
        else debounce.restart()
    }

    Timer {
        id: debounce
        interval: 150
        onTriggered: box.fetch()
    }

    function fetch() {
        debounce.stop()
        const text = needle
        const mine = ++serial
        failed = false
        if (mode === "albums" || mode === "artists") {
            const method = mode === "albums" ? "GetAlbums" : "GetArtists"
            loading = true
            Api.call(method, { query: text ? { search: text } : {}, page: { limit: 8 } }, reply => {
                if (mine === box.serial) {
                    box.results = { query: text, albums: reply.albums || [], artists: reply.artists || [] }
                    box.loading = false
                }
            }, () => {
                if (mine === box.serial) {
                    box.results = { query: text }
                    box.loading = false
                }
            })
            return
        }
        if (!text || mode) {
            results = {}
            loading = false
            return
        }
        loading = true
        Api.call("GetSearchSuggestions", { query: text }, reply => {
            if (mine === box.serial)
                box.suggestions = reply.suggestions || []
        }, Api.diagnostic("GetSearchSuggestions"))
        Api.call("Search", { query: text }, reply => {
            if (mine !== box.serial)
                return
            const artists = new Map()
            const albums = (reply.albums || []).slice()
            const playlists = []
            const tracks = (reply.tracks || []).slice()
            const kinds = new Array(tracks.length)
            const actions = new Array(tracks.length)
            for (const shelf of reply.shelves || []) {
                for (const item of shelf.items || []) {
                    if (item.kind === "CATALOG_ITEM_ARTIST")
                        artists.set(item.id, { key: item.id, name: item.title, artwork: item.artwork, catalog: item })
                    else if (item.kind === "CATALOG_ITEM_ALBUM")
                        albums.push(item)
                    else if (item.kind === "CATALOG_ITEM_PLAYLIST")
                        playlists.push(item)
                    else if (item.track) {
                        tracks.push(item.track)
                        kinds.push(item.kind)
                        actions.push(item.actions)
                    }
                }
            }
            for (const track of tracks)
                for (const credit of track.credits || [])
                    if (credit.key && !artists.has(credit.key) && box.score(credit.name, text) !== null)
                        artists.set(credit.key, credit)
            box.results = { query: text, tracks, kinds, actions, albums, playlists, artists: Array.from(artists.values()) }
            box.loading = false
        }, () => {
            if (mine === box.serial) {
                box.results = { query: text }
                box.failed = true
                box.loading = false
            }
        })
    }

    function activate(row) {
        if (!row || row.inert)
            return
        if (row.refill) {
            field.text = row.label
            query = row.label
            field.forceActiveFocus()
            field.cursorPosition = row.label.length
            return
        }
        if (row.retry) {
            fetch()
            return
        }
        if (!targetRow && UiPrefs.values.history) {
            const key = row.key.startsWith("c:") ? row.key : query.trim() ? "q:" + query.trim() : row.key
            if (key.startsWith("q:") || key.startsWith("c:")) {
                const older = UiPrefs.values.recentActions.filter(item => item !== key)
                UiPrefs.set("recentActions", [key].concat(older).slice(0, UiPrefs.values.recents))
            }
        }
        Nav.menuPoint = field.mapToItem(null, Api.rtl ? field.width : 0, field.height)
        close()
        Qt.callLater(row.run)
    }

    function move(by) {
        if (picks.length === 0)
            return
        current = (current + by + picks.length) % picks.length
        heldKey = picks[current].key
        const at = rows.indexOf(picks[current])
        list.positionViewAtIndex(at, ListView.Contain)
    }

    contentItem: ColumnLayout {
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        spacing: 0

        ScrollHeader {
            edges: indicator.edges
            Layout.fillWidth: true
            Layout.preferredHeight: Theme.material ? 60 : 56
            horizontalPadding: Theme.spacing.large
            spacing: 12

            Icon { name: "search"; size: 22; color: Theme.material ? Theme.primaryIndicator : Theme.m3onSurfaceVariant }
            Chip {
                visible: !!box.mode || !!box.targetRow
                selected: Theme.material
                Layout.maximumWidth: box.width / 3
                text: box.targetRow ? box.targetRow.label : box.mode ? Api.t("palette_mode_" + box.mode) : ""
                icon: "close"
                onClicked: {
                    if (box.targetRow) { box.back(); return }
                    field.text = box.needle
                    box.query = field.text
                    field.forceActiveFocus()
                }
            }
            TextField {
                id: field
                Layout.fillWidth: true
                background: null
                color: Theme.m3onSurface
                placeholderText: Api.t("palette_placeholder")
                Accessible.name: placeholderText
                placeholderTextColor: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.larger
                selectionColor: Theme.alpha(Theme.primary, 0.4)
                selectedTextColor: Theme.m3onSurface
                onTextEdited: box.query = text
                Keys.onPressed: event => {
                    if ((event.key === Qt.Key_K || event.key === Qt.Key_P) && (event.modifiers & Qt.ControlModifier)) {
                        event.accepted = true
                        box.close()
                    }
                }
                Keys.onDownPressed: box.move(1)
                Keys.onUpPressed: box.move(-1)
                Keys.onTabPressed: box.drill()
                Keys.onEscapePressed: box.back()
                Keys.onBacktabPressed: if (box.targetRow) box.back(); else box.move(-1)
                Keys.onReturnPressed: event => {
                    const row = box.picks[box.current]
                    if (row && row.menu && (event.modifiers & Qt.ShiftModifier)) {
                        box.close()
                        Nav.menu(row.menu(), field, 0, field.height)
                    } else
                        box.activate(row)
                }
                Keys.onEnterPressed: box.activate(box.picks[box.current])
            }
            Loading {
                size: 20
                visible: box.loading && !!box.mode
            }
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            Layout.preferredHeight: Math.min(contentHeight, 460)
            Layout.topMargin: 6
            Layout.bottomMargin: 6
            clip: true
            model: box.rows
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list; inPopup: true }
            ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surfaceContainerHigh }

            delegate: Loader {
                required property var modelData
                required property int index
                width: ListView.view.width
                sourceComponent: modelData.head ? headRow : itemRow
                property var row: modelData
                property int rowIndex: index
            }
        }

        RowLayout {
            Layout.fillWidth: true
            visible: !Desktop.touchNavigation
            Layout.preferredHeight: Theme.material ? 40 : 36
            Layout.leftMargin: 18
            Layout.rightMargin: 18
            spacing: 18
            Repeater {
                model: [{ keys: "↑↓", label: Api.t("palette_hint_move") }, { keys: "↵", label: Api.t("palette_hint_open") }]
                    .concat(box.picks[box.current]?.menu ? [{ keys: "Tab", label: Api.t("palette_hint_actions") }] : [])
                    .concat([{ keys: "Esc", label: Api.t(box.targetRow ? "go_back" : "palette_hint_close") }])
                delegate: RowLayout {
                    required property var modelData
                    spacing: 6
                    Rectangle {
                        implicitWidth: keyLabel.implicitWidth + (Theme.material ? 12 : 0)
                        implicitHeight: Theme.material ? Math.max(20, keyLabel.implicitHeight + 4) : keyLabel.implicitHeight
                        radius: Theme.material ? height / 2 : 0
                        color: Theme.material ? Theme.surfaceContainerHighest : "transparent"
                        AppText {
                            id: keyLabel
                            anchors.centerIn: parent
                            text: modelData.keys
                            color: Theme.m3onSurface
                            font.pixelSize: Theme.font.small
                            font.weight: Theme.weighted(Font.DemiBold, Theme.font.small)
                        }
                    }
                    AppText { text: modelData.label; color: Theme.m3onSurfaceVariant; font.pixelSize: Theme.font.small }
                }
            }
            Item { Layout.fillWidth: true }
        }
    }

    Component {
        id: headRow
        Item {
            implicitHeight: 30
            Loading {
                visible: !!row.busy
                anchors.right: parent.right
                anchors.rightMargin: Theme.spacing.large
                anchors.verticalCenter: parent.verticalCenter
                size: Theme.spacing.larger
            }
            AppText {
                anchors.left: parent.left
                anchors.leftMargin: 18
                anchors.right: parent.right
                anchors.rightMargin: row.busy ? 48 : 18
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 4
                elide: Text.ElideRight
                text: row.head
                color: Theme.primaryText
                font.pixelSize: Theme.font.small
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.small)
            }
        }
    }

    Component {
        id: itemRow
        Item {
            id: item
            implicitHeight: 46
            enabled: !row.inert
            opacity: enabled ? 1 : 0.45
            readonly property bool selected: box.rows.indexOf(box.picks[box.current]) === rowIndex
            Rectangle {
                anchors.fill: parent
                anchors.leftMargin: Theme.material ? 10 : 8
                anchors.rightMargin: Theme.material ? 10 : 8
                radius: Theme.material
                    ? (rowArea.pressed ? Theme.corner(8) : item.selected ? Theme.corner(16) : Theme.corner(12))
                    : Theme.rounding.small
                color: item.selected ? Theme.secondaryContainer : "transparent"
                Behavior on radius {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on color {
                    ColorAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }
                StateLayer {
                    id: rowArea
                    focusable: false
                    label: row.label || ""
                    color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    Accessible.onPressAction: box.activate(row)
                    radius: parent.radius
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onClicked: mouse => {
                        if (mouse.button === Qt.RightButton && row.menu) {
                            const point = mapToItem(item, mouse.x, mouse.y)
                            Nav.menu(row.menu(), item, point.x, point.y, resultArt, Nav.pictureName(row.label, row.detail))
                            box.close()
                        } else if (mouse.button === Qt.LeftButton)
                            box.activate(row)
                    }
                    onPositionChanged: {
                        box.heldKey = row.key
                        box.current = box.picks.indexOf(box.rows[rowIndex])
                    }
                }
            }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 20
                anchors.rightMargin: 20
                spacing: 12
                Item {
                    Layout.preferredWidth: 30
                    Layout.preferredHeight: 30
                    Cover {
                        id: resultArt
                        anchors.fill: parent
                        visible: !!row.art
                        artwork: row.art || null
                        radius: Theme.material ? Theme.corner(8) : 6
                    }
                    ServiceIcon {
                        anchors.centerIn: parent
                        visible: !row.art
                        source: row.service || null
                        name: row.icon || "note"
                        size: 20
                        color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                    }
                }
                AppText {
                    Layout.fillWidth: true
                    text: row.label || ""
                    color: row.danger ? Theme.error : item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    font.pixelSize: Theme.font.normal
                    font.weight: Theme.weighted(Theme.material && item.selected ? Font.DemiBold : Font.Normal, Theme.font.normal)
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.maximumWidth: 220
                    visible: !!row.detail
                    text: row.detail || ""
                    color: item.selected && Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    elide: Text.ElideRight
                }
                Rectangle {
                    visible: !!row.hint
                    implicitWidth: hintText.implicitWidth + (Theme.material ? 14 : 12)
                    implicitHeight: 22
                    radius: Theme.material ? height / 2 : 6
                    color: item.selected && Theme.material ? Theme.alpha(Theme.m3onSecondaryContainer, 0.14) : Theme.surfaceContainerHighest
                    AppText {
                        id: hintText
                        anchors.centerIn: parent
                        text: row.hint || ""
                        color: item.selected && Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                        font.weight: Theme.material ? Font.Medium : Font.Normal
                    }
                }
            }
        }
    }
}
