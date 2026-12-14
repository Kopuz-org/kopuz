import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Kopuz

Popup {
    id: box
    parent: Overlay.overlay
    x: Math.round((parent.width - width) / 2)
    y: Math.round(parent.height * 0.12)
    width: Math.min(640, parent.width - 48)
    height: Math.min(implicitHeight, parent.height * 0.76)
    modal: true
    focus: true
    padding: 0
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

    property string query: ""
    property var results: ({ query: "", tracks: [], albums: [], artists: [] })
    property int current: 0
    property int serial: 0

    function searchAction(text) {
        return { label: qsTr("Search for “%1”").arg(text), icon: "search",
            run: () => { Nav.go("search"); Nav.query = text }, key: "q:" + text }
    }

    function show(seed) {
        query = seed || ""
        field.text = query
        current = 0
        open()
        field.forceActiveFocus()
        field.selectAll()
    }

    onOpened: field.forceActiveFocus()

    Overlay.modal: Rectangle { color: Theme.alpha(Theme.scrim, 0.45) }

    enter: Transition {
        NumberAnimation { property: "opacity"; from: 0; to: 1; duration: Theme.anim.small }
        NumberAnimation { property: "scale"; from: 0.96; to: 1; duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial }
    }
    exit: Transition {
        NumberAnimation { property: "opacity"; to: 0; duration: Theme.anim.small }
    }

    background: Rectangle {
        radius: Theme.rounding.large
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.alpha(Theme.outlineVariant, 0.6)
    }

    readonly property var places: [
        { label: Api.t("home"), icon: "home", go: () => Nav.go("home") },
        { label: Api.t("discover"), icon: "explore", go: () => Nav.go("discover"), when: () => !!Store.capabilities.discover },
        { label: Api.t("search"), icon: "search", go: () => Nav.go("search") },
        { label: Api.t("search_filter_songs"), icon: "note", go: () => box.library("songs") },
        { label: Api.t("favorites"), icon: "favorite", go: () => box.library("favorites") },
        { label: Api.t("albums"), icon: "album", go: () => box.library("albums") },
        { label: Api.t("artists"), icon: "person", go: () => box.library("artists") },
        { label: Api.t("playlists"), icon: "playlist", go: () => box.library("playlists") },
        { label: qsTr("Genres"), icon: "category", go: () => box.library("genres") },
        { label: qsTr("Folders"), icon: "folder", go: () => box.library("folders"), when: () => !!Store.capabilities.scanFolders },
        { label: Api.t("radio"), icon: "radio", go: () => Nav.go("radio") },
        { label: qsTr("Listening Stats"), icon: "stats", go: () => Nav.go("stats") },
        { label: Api.t("downloads"), icon: "download", go: () => Nav.go("downloads") }
    ]

    readonly property var settings: [
        { id: "general", label: Api.t("general") },
        { id: "interface", label: Api.t("settings_interface") },
        { id: "playback", label: Api.t("playback_extras") },
        { id: "sound", label: qsTr("Sound and Equalizer") },
        { id: "lyrics", label: Api.t("lyrics") },
        { id: "sources", label: Api.t("sources") },
        { id: "account", label: qsTr("Account and Jam") },
        { id: "integrations", label: qsTr("Integrations") },
        { id: "plugins", label: Api.t("plugins") },
        { id: "advanced", label: qsTr("Advanced") }
    ].concat(Hyprland.available ? [{ id: "hyprland", label: "Hyprland" }] : [])

    function library(tab) {
        Nav.libraryTab = tab
        Nav.go("library")
    }

    function score(text, words) {
        const lower = (text || "").toLowerCase()
        let total = 0
        for (const word of words) {
            const at = lower.indexOf(word)
            if (at < 0)
                return -1
            total += at === 0 ? 30 : /\W/.test(lower[at - 1]) ? 20 : 5
        }
        return total
    }

    readonly property var words: query.trim().toLowerCase().split(/\s+/).filter(word => !!word)

    function shortcut(command) {
        return command.keys && command.keys.length > 0 ? Commands.keyLabel(command.keys[0]) : ""
    }

    readonly property var rows: {
        const out = []
        const add = (title, items, limit) => {
            const shown = items.slice(0, limit || 6)
            if (shown.length === 0)
                return
            out.push({ head: title })
            for (const item of shown)
                out.push(item)
        }
        const blank = words.length === 0
        const commandRows = Commands.list
            .filter(command => command.palette !== false && Commands.applies(command))
            .map(command => ({ label: command.label, detail: command.group, icon: command.icon, hint: shortcut(command), run: () => command.run(), key: "c:" + command.id, rank: blank ? 0 : score(command.label + " " + command.group, words) }))
        if (blank) {
            const recent = UiPrefs.values.recentActions.filter(key => typeof key === "string")
                .map(key => key.startsWith("q:") ? box.searchAction(key.slice(2)) : commandRows.find(row => row.key === key))
                .filter(row => !!row)
            if (UiPrefs.values.history && !UiPrefs.values.currentTrackFirst)
                add(Api.t("palette_recent_commands"), recent, UiPrefs.values.recents)
            if (Store.track)
                add(qsTr("Playing"), Nav.trackMenu(Store.track).filter(entry => !entry.divider && !entry.submenu)
                    .map(entry => ({ label: entry.label, detail: Store.track.title, icon: entry.icon, run: entry.action, key: "n:" + entry.label })), 5)
            if (UiPrefs.values.history && UiPrefs.values.currentTrackFirst)
                add(Api.t("palette_recent_commands"), recent, UiPrefs.values.recents)
            add(Api.t("palette_commands"), commandRows, 8)
            add(Api.t("palette_navigate"), places.filter(place => !place.when || place.when()).map(place => ({ label: place.label, icon: place.icon, run: place.go, key: "p:" + place.label })), 13)
            return out
        }
        const rank = list => list.filter(item => item.rank >= 0).sort((a, b) => b.rank - a.rank)
        const tracks = box.fresh ? results.tracks : []
        add(Api.t("search_filter_songs"), tracks.map(track => ({ label: track.title, detail: track.artist, art: track.artwork, run: () => Store.playTracks([track], 0), menu: () => Nav.trackMenu(track), key: "t:" + track.key })), 5)
        add(Api.t("palette_commands"), rank(commandRows), 6)
        add(Api.t("palette_navigate"), rank(places.filter(place => !place.when || place.when()).map(place => ({ label: place.label, icon: place.icon, run: place.go, key: "p:" + place.label, rank: score(place.label, words) }))), 4)
        add(Api.t("playlists"), rank(Store.playlists.map(playlist => ({ label: playlist.name, detail: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), (playlist.trackKeys || []).length), icon: "playlist", art: playlist.artwork, run: () => Nav.open("PlaylistPage", { playlistId: playlist.id, title: playlist.name }), menu: () => Nav.playlistMenu(playlist), key: "l:" + playlist.id, rank: score(playlist.name, words) }))), 4)
        const albums = box.fresh ? results.albums : []
        add(Api.t("albums"), albums.map(album => ({ label: album.title, detail: album.artist, art: album.artwork, run: () => Nav.openAlbum(album.id, album.title), menu: () => Nav.albumMenu(album), key: "a:" + album.id })), 4)
        const artists = box.fresh ? results.artists : []
        add(Api.t("artists"), artists.map(artist => ({ label: artist.name, icon: "person", art: artist.artwork, run: () => Nav.openArtist(artist.key, artist.name), menu: () => Nav.artistMenu(artist), key: "r:" + artist.key })), 4)
        add(Api.t("settings"), rank(settings.map(item => ({ label: item.label, detail: Api.t("settings"), icon: "settings", run: () => { Nav.settings = item.id; Nav.go("settings") }, key: "s:" + item.id, rank: score(item.label + " settings", words) }))), 4)
        add(Api.t("search"), [box.searchAction(query.trim())], 1)
        return out
    }

    readonly property var picks: rows.filter(row => !row.head)

    readonly property bool fresh: results.query.length >= 2 && query.trim().toLowerCase().startsWith(results.query.toLowerCase())

    onQueryChanged: {
        current = 0
        debounce.restart()
    }

    Timer {
        id: debounce
        interval: 180
        onTriggered: box.fetch()
    }

    function fetch() {
        const text = query.trim()
        serial += 1
        const mine = serial
        if (text.length < 2) {
            results = { query: text, tracks: [], albums: [], artists: [] }
            return
        }
        Api.call("Search", { query: text }, reply => {
            if (mine !== box.serial)
                return
            const artists = []
            for (const shelf of reply.shelves || [])
                for (const item of shelf.items || [])
                    if (item.kind === "CATALOG_ITEM_ARTIST" && artists.length < 4)
                        artists.push({ key: item.id, name: item.title, artwork: item.artwork })
            if (artists.length === 0) {
                const seen = {}
                for (const track of reply.tracks || [])
                    for (const credit of track.credits || [])
                        if (credit.key && !seen[credit.key] && artists.length < 3 && box.score(credit.name, box.words) >= 0) {
                            seen[credit.key] = true
                            artists.push({ key: credit.key, name: credit.name })
                        }
            }
            box.results = { query: text, tracks: reply.tracks || [], albums: reply.albums || [], artists: artists }
        }, () => {
            if (mine === box.serial)
                box.results = { query: text, tracks: [], albums: [], artists: [] }
        })
    }

    function activate(row) {
        if (!row)
            return
        if (UiPrefs.values.history) {
            const key = row.key.startsWith("c:") ? row.key : query.trim() ? "q:" + query.trim() : row.key
            if (key.startsWith("q:") || key.startsWith("c:")) {
                const older = UiPrefs.values.recentActions.filter(item => item !== key)
                UiPrefs.set("recentActions", [key].concat(older).slice(0, UiPrefs.values.recents))
            }
        }
        close()
        Qt.callLater(row.run)
    }

    function move(by) {
        if (picks.length === 0)
            return
        current = (current + by + picks.length) % picks.length
        const at = rows.indexOf(picks[current])
        list.positionViewAtIndex(at, ListView.Contain)
    }

    contentItem: ColumnLayout {
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 56
            Layout.leftMargin: 18
            Layout.rightMargin: 18
            spacing: 12

            Icon { name: "search"; size: 22; color: Theme.m3onSurfaceVariant }
            TextField {
                id: field
                Layout.fillWidth: true
                background: null
                color: Theme.m3onSurface
                placeholderText: qsTr("Type a command, a song, a place…")
                placeholderTextColor: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.larger
                selectionColor: Theme.alpha(Theme.primary, 0.4)
                onTextEdited: box.query = text
                Keys.onPressed: event => {
                    if ((event.key === Qt.Key_K || event.key === Qt.Key_P) && (event.modifiers & Qt.ControlModifier)) {
                        event.accepted = true
                        box.close()
                    }
                }
                Keys.onDownPressed: box.move(1)
                Keys.onUpPressed: box.move(-1)
                Keys.onTabPressed: box.move(1)
                Keys.onBacktabPressed: box.move(-1)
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
                visible: box.words.length > 0 && box.query.trim().length >= 2 && box.results.query !== box.query.trim()
            }
        }

        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.outlineVariant }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(contentHeight, 460)
            Layout.topMargin: 6
            Layout.bottomMargin: 6
            clip: true
            model: box.rows
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list }
            ScrollBar.vertical: ThemedScrollBar {}

            delegate: Loader {
                required property var modelData
                width: ListView.view.width
                sourceComponent: modelData.head ? headRow : itemRow
                property var row: modelData
            }
        }

        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.outlineVariant }

        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 36
            Layout.leftMargin: 18
            Layout.rightMargin: 18
            spacing: 18
            Repeater {
                model: [{ keys: "↑↓", label: qsTr("move") }, { keys: "↵", label: qsTr("run") }, { keys: "⇧↵", label: qsTr("more") }, { keys: "Esc", label: qsTr("close") }]
                delegate: RowLayout {
                    required property var modelData
                    spacing: 6
                    AppText { text: modelData.keys; color: Theme.m3onSurface; font.pixelSize: Theme.font.small; font.weight: Font.DemiBold }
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
            AppText {
                anchors.left: parent.left
                anchors.leftMargin: 18
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 4
                text: row.head
                color: Theme.primary
                font.pixelSize: Theme.font.small
                font.weight: Font.DemiBold
            }
        }
    }

    Component {
        id: itemRow
        Item {
            id: item
            implicitHeight: 46
            readonly property bool selected: box.picks[box.current] === row
            Rectangle {
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                radius: Theme.rounding.small
                color: item.selected ? Theme.secondaryContainer : "transparent"
                StateLayer {
                    focusable: false
                    radius: parent.radius
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onClicked: mouse => {
                        if (mouse.button === Qt.RightButton && row.menu) {
                            box.close()
                            Nav.menu(row.menu(), item, mouse.x, mouse.y)
                        } else if (mouse.button === Qt.LeftButton)
                            box.activate(row)
                    }
                    onPositionChanged: box.current = box.picks.indexOf(row)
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
                        anchors.fill: parent
                        visible: !!row.art
                        artwork: row.art || null
                        radius: 6
                    }
                    Icon {
                        anchors.centerIn: parent
                        visible: !row.art
                        name: row.icon || "note"
                        size: 20
                        color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                    }
                }
                AppText {
                    Layout.fillWidth: true
                    text: row.label || ""
                    color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    font.pixelSize: Theme.font.normal
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.maximumWidth: 220
                    visible: !!row.detail
                    text: row.detail || ""
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    elide: Text.ElideRight
                }
                Rectangle {
                    visible: !!row.hint
                    implicitWidth: hintText.implicitWidth + 12
                    implicitHeight: 22
                    radius: 6
                    color: Theme.surfaceContainerHighest
                    AppText {
                        id: hintText
                        anchors.centerIn: parent
                        text: row.hint || ""
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                    }
                }
            }
        }
    }
}
