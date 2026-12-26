pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Item {
    id: page
    readonly property alias scrollEdges: edgeBar.edges
    property alias search: filter.text
    readonly property string query: search.trim()
    property var stations: []
    property var directory: []
    property string failure
    property string directoryError
    property bool reading: true
    property int stationRead: 0
    property int directoryRead: 0
    property var pending: new Map()
    readonly property int stamp: Store.generation("TABLE_STATIONS") + Store.generation("TABLE_SERVERS")
    readonly property var pinned: {
        const ids = new Set(stations.filter(row => row.pinned).map(row => row.id))
        pending.forEach((value,id) => value ? ids.add(id) : ids.delete(id))
        return ids
    }
    function matches(station) {
        const needle = query.toLowerCase()
        return !needle || [Api.label(station.name), Api.label(station.description)]
            .concat(station.tags || [], (station.streams || []).map(stream => Api.label(stream.name)))
            .some(label => label.toLowerCase().includes(needle))
    }
    readonly property var rows: {
        const items = []
        function section(key, title, note, stations) {
            items.push({key, title, note})
            for (let i = 0; i < stations.length; ++i)
                items.push({key:key + "/" + stations[i].id, section:key, station:stations[i], first:i === 0, last:i === stations.length - 1})
        }
        const held = stations.filter(item => pinned.has(item.id))
        const shown = held.filter(matches)
        if (held.length || failure) {
            section("selected", Api.t("radio_selected"), !shown.length && held.length
                ? Api.t("radio_selected_hidden",{count:held.length}) : "", shown)
            if (failure) items.push({key:"localError", detail:failure})
        }
        const served = stations.filter(item => item.fromSource && matches(item))
        if (served.length) section("server",Api.t("radio_from_server"),"",served)
        section("directory", Api.t(query ? "radio_search_results" : "radio_top_stations"),
            (directory.length === 60 ? Api.t("radio_showing_top",{count:directory.length}) + " · " : "")
                + Api.t("radio_powered_by"), directory)
        if (!directory.length) items.push({key:"state", detail:directoryError})
        return items
    }

    // Only splice keys that moved so inserting Selected keeps the viewport on the same station.
    ListModel { id: lines }
    property var entries: new Map()
    function relist() {
        const top = list.atYBeginning
        const current = lines.get(list.currentIndex)?.lineKey
        const keys = new Map(rows.map(row => [row.key,row]))
        for (let i = lines.count - 1; i >= 0; --i)
            if (!keys.has(lines.get(i).lineKey)) lines.remove(i)
        entries = keys
        for (const [i,row] of rows.entries()) {
            if (lines.get(i)?.lineKey === row.key) continue
            let from = i + 1
            while (from < lines.count && lines.get(from).lineKey !== row.key) ++from
            if (from < lines.count) lines.move(from,i,1)
            else lines.insert(i,{lineKey:row.key})
        }
        if (top) list.positionViewAtBeginning()
        if (current && !keys.has(current)) list.currentIndex = -1
    }
    onRowsChanged: Qt.callLater(relist)
    onQueryChanged: {
        ++directoryRead
        reading = true
        directoryError = ""
        lookup.restart()
    }
    Timer { id: lookup; interval: 300; onTriggered: page.findStations() }
    onStampChanged: load()
    Component.onCompleted: {
        load()
        findStations()
        relist()
    }
    function load() {
        const mine = ++stationRead
        Api.call("GetRadioStations", {}, reply => {
            if (!page || mine !== page.stationRead) return
            page.failure = ""
            page.stations = reply.stations || []
        }, error => {
            if (page && mine === page.stationRead) page.failure = error.message
        })
    }
    function findStations() {
        lookup.stop()
        const mine = ++directoryRead
        reading = true
        directoryError = ""
        Api.call("SearchRadio", {query,limit:60}, reply => {
            if (!page || mine !== page.directoryRead) return
            page.directory = (reply.stations || []).slice(0,60)
            page.reading = false
        }, error => {
            if (!page || mine !== page.directoryRead) return
            page.directory = []
            page.reading = false
            page.directoryError = error.message
        })
    }
    function toggle(station) {
        const id = station.id
        const wanted = !pinned.has(id)
        const sending = pending.has(id)
        pending = new Map(pending).set(id,wanted)
        if (!sending) send(station,wanted)
    }
    function settle(id) {
        const next = new Map(pending)
        next.delete(id)
        pending = next
    }
    function send(station, value) {
        const id = station.id
        Api.call("PinRadioStation", {id,pinned:value}, () => {
            if (!page) return
            const wanted = page.pending.get(id)
            if (wanted !== value) {
                page.send(station,wanted)
                return
            }
            const saved = Object.assign({}, station, {pinned:value})
            page.stations = page.stations.some(row => row.id === id)
                ? page.stations.map(row => row.id === id ? saved : row) : page.stations.concat([saved])
            page.settle(id)
            page.load()
        }, error => {
            Store.raise(error.message,"NOTICE_LEVEL_ERROR")
            if (!page) return
            page.settle(id)
            page.load()
        })
    }
    function tune(row, stream) {
        if (!stream || (reading && row.section === "directory")) return
        Store.play({radio:{stationId:row.station.id, streamId:stream.id}},0)
    }
    function walk(direction, first = false) {
        const start = direction > 0 ? 0 : lines.count - 1
        for (let i = first ? start : list.currentIndex + direction; i >= 0 && i < lines.count; i += direction) {
            const row = entries.get(lines.get(i).lineKey)
            if (!row.station?.streams?.length || (reading && row.section === "directory")) continue
            list.currentIndex = i
            list.forceActiveFocus(Qt.TabFocusReason)
            list.positionViewAtIndex(i,ListView.Contain)
            return
        }
        if (direction < 0) filter.focusInput()
    }
    function activate() {
        const row = entries.get(lines.get(list.currentIndex)?.lineKey)
        if (row?.station) tune(row,row.station.streams?.[0])
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.spacing.normal
        ScrollHeader {
            Layout.fillWidth: true
            Layout.topMargin: Theme.spacing.larger
            Layout.leftMargin: Theme.spacing.large
            Layout.rightMargin: Theme.spacing.large
            edges: edgeBar.edges
            padding: Theme.spacing.normal
            spacing: Theme.spacing.larger
            Rectangle {
                Layout.preferredWidth: Theme.material ? 44 : Theme.font.title
                Layout.preferredHeight: Theme.material ? 44 : Theme.font.title
                radius: Theme.material ? Theme.corner(14) : 0
                color: Theme.material ? Theme.secondaryContainer : "transparent"
                Icon {
                    anchors.centerIn: parent
                    name: "radio"
                    size: Theme.font.title
                    color: Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryText
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.unit
                AppText {
                    Layout.fillWidth: true
                    text: Api.t("radio")
                    font.pixelSize: Theme.material ? Theme.font.headline : Theme.font.title
                    font.weight: Theme.material ? Font.ExtraBold : Font.Bold
                    color: Theme.m3onSurface
                    elide: Text.ElideRight
                }
                AppText {
                    visible: page.width >= Theme.minimumPageWidth
                    Layout.fillWidth: true
                    text: Api.t("radio_subtitle")
                    color: Theme.m3onSurfaceVariant
                    elide: Text.ElideRight
                }
            }
            SearchBar {
                id: filter
                objectName: "stationFilter"
                Layout.preferredWidth: Math.min(page.width / 2, Theme.font.normal * 21)
                placeholder: Api.t("radio_search_stations")
                Keys.onDownPressed: page.walk(1,true)
            }
        }
        ListView {
            id: list
            objectName: "stations"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: lines
            spacing: Theme.material ? 0 : Theme.spacing.normal
            leftMargin: Theme.spacing.large
            rightMargin: leftMargin
            bottomMargin: Nav.floatingInset + (contentHeight > height ? Theme.spacing.large : 0)
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: list }
            Controls.ScrollBar.vertical: ThemedScrollBar {
                id: edgeBar
                controlInset: Nav.floatingInset
                sideInset: Theme.spacing.small
            }
            keyNavigationEnabled: false
            activeFocusOnTab: true
            currentIndex: -1
            onActiveFocusChanged: if (activeFocus && currentIndex < 0) page.walk(1,true)
            Keys.onShortcutOverride: event => event.accepted = Nav.boundary(event)
            Keys.onPressed: event => {
                if (!Nav.boundary(event)) return
                event.accepted = true
                page.walk(event.key === Qt.Key_End ? -1 : 1, true)
            }
            Keys.onDownPressed: page.walk(1)
            Keys.onUpPressed: page.walk(-1)
            Keys.onReturnPressed: page.activate()
            Keys.onEnterPressed: page.activate()
            delegate: Loader {
                id: slot
                required property string lineKey
                required property int index
                readonly property var row: page.entries.get(lineKey)
                readonly property bool stale: row?.section === "directory" && page.reading
                width: list.width - list.leftMargin - list.rightMargin
                enabled: !stale
                opacity: stale ? 0.5 : 1
                sourceComponent: !row ? null : row.station ? stationRow : row.title ? heading
                    : lineKey === "localError" ? readError : status
                Component {
                    id: stationRow
                    StationRow {
                        station: slot.row.station
                        section: slot.row.section
                        first: !!slot.row.first
                        last: !!slot.row.last
                        pinned: page.pinned.has(station.id)
                        ring: list.activeFocus && list.currentIndex === slot.index
                        onPlay: stream => page.tune(slot.row,stream)
                        onPin: page.toggle(station)
                    }
                }
                Component {
                    id: heading
                    Item {
                        implicitHeight: headingGrid.implicitHeight + (Theme.material ? (slot.index > 0 ? Theme.spacing.larger : Theme.spacing.small) + Theme.spacing.small : 0)
                        GridLayout {
                            id: headingGrid
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: Theme.material ? Theme.spacing.small : 0
                            columns: width < Theme.minimumPageWidth ? 1 : 2
                            rowSpacing: Theme.unit
                            columnSpacing: Theme.spacing.normal
                            RowLayout {
                                Layout.fillWidth: true
                                AppText {
                                    text: slot.row.title
                                    color: Theme.material ? Theme.primaryText : Theme.m3onSurface
                                    font.pixelSize: Theme.font.large
                                    font.weight: Theme.material ? Font.ExtraBold : Font.DemiBold
                                }
                                Loading { visible: slot.lineKey === "directory" && page.reading; size: Theme.navIcon }
                                Item { Layout.fillWidth: true }
                            }
                            AppText {
                                visible: !!text
                                text: slot.row.note
                                color: Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.smaller
                                wrapMode: Text.Wrap
                                Layout.maximumWidth: slot.width
                            }
                        }
                    }
                }
                Component {
                    id: readError
                    RowLayout {
                        spacing: Theme.spacing.larger
                        Icon { name:"error"; color:Theme.error; size:Theme.navIcon }
                        AppText {
                            Layout.fillWidth: true
                            color: Theme.m3onSurface
                            wrapMode: Text.Wrap
                            text: Api.t("library_read_failed") + " · " + slot.row.detail
                        }
                        TextButton { kind:"tonal"; text:Api.t("update_retry"); onClicked:page.load() }
                    }
                }
                Component {
                    id: status
                    EmptyState {
                        readonly property bool busy: page.reading
                        readonly property bool clear: !error && !busy && !!page.query
                        error: !!slot.row.detail
                        detail: slot.row.detail
                        title: Api.t(busy ? "radio_loading_stations"
                            : error ? "radio_search_failed" : clear ? "radio_no_stations_match" : "radio_no_stations")
                        icon: "radio"
                        actionLabel: busy ? "" : Api.t(clear ? "discover_clear_search" : "update_retry")
                        onAction: {
                            if (clear) page.search = ""
                            else page.findStations()
                        }
                    }
                }
            }
        }
    }
}
