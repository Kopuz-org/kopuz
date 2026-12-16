import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Item {
    id: page
    readonly property alias scrollEdges: edgeBar.edges
    property var stations: []
    property string search: ""
    property bool loaded: false
    property var found: ({ query: "", stations: [] })

    onSearchChanged: lookup.restart()
    Timer {
        id: lookup
        interval: 350
        onTriggered: {
            const query = page.search.trim().toLowerCase()
            if (query.length < 2)
                return
            Api.call("SearchRadio", { query: query, limit: 60 }, reply => {
                if (page.search.trim().toLowerCase() === query)
                    page.found = { query: query, stations: reply.stations || [] }
            }, () => {})
        }
    }

    readonly property var shown: {
        const query = search.trim().toLowerCase()
        const list = query ? stations.filter(station => station.name.toLowerCase().indexOf(query) >= 0 || (station.tags || []).some(tag => tag.toLowerCase().indexOf(query) >= 0)) : stations
        const sorted = list.slice().sort((a, b) => (b.pinned ? 1 : 0) - (a.pinned ? 1 : 0))
        if (!query || found.query !== query)
            return sorted
        const have = {}
        for (const station of sorted)
            have[station.id] = true
        return sorted.concat(found.stations.filter(station => !have[station.id]))
    }

    readonly property int stamp: Store.generation("TABLE_STATIONS")
    onStampChanged: load()
    Component.onCompleted: load()

    function load() {
        Api.call("GetRadioStations", {}, reply => {
            page.stations = reply.stations || []
            page.loaded = true
        }, () => page.loaded = true)
    }

    function tune(station) {
        const stream = (station.streams || [])[0]
        Store.play({ radio: { stationId: station.id, streamId: stream ? stream.id : "" } })
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 16

        PageHeader {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.extraLarge
            Layout.rightMargin: Theme.spacing.extraLarge
            Layout.topMargin: Theme.spacing.extraLarge
            title: Api.t("radio")
            SearchBar {
                Layout.preferredWidth: 260
                placeholder: qsTr("Find a station")
                onTextChanged: page.search = text
            }
        }

        GridView {
            id: grid
            Layout.fillWidth: true
            Layout.fillHeight: true
            model: page.shown
            leftMargin: Theme.spacing.large
            rightMargin: Theme.spacing.large
            readonly property real controls: Nav.floatingInset
            readonly property alias scrollEdges: edgeBar.edges
            bottomMargin: (contentHeight > height ? Theme.spacing.large : 0) + controls
            cellWidth: Math.floor((width - leftMargin - rightMargin) / Math.max(1, Math.floor((width - leftMargin - rightMargin) / 196)))
            cellHeight: cellWidth + 54
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: grid }
            Controls.ScrollBar.vertical: ThemedScrollBar {
                id: edgeBar
                controlInset: grid.controls
                sideInset: grid.leftMargin
            }
            delegate: Item {
                id: cell
                required property var modelData
                width: grid.cellWidth
                height: grid.cellHeight
                Tile {
                    id: tile
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.width - 18
                    title: cell.modelData.name
                    subtitle: Api.label(cell.modelData.description) || (cell.modelData.tags || []).slice(0, 3).join(", ")
                    artwork: cell.modelData.artwork || null
                    icon: "radio"
                    onOpen: page.tune(cell.modelData)
                    onPlay: page.tune(cell.modelData)
                    onMenu: (x, y) => Nav.menu([
                        { label: Api.t("play"), icon: "play", action: () => page.tune(cell.modelData) },
                        { label: cell.modelData.pinned ? qsTr("Unpin") : qsTr("Pin"), icon: "favorite_border",
                          action: () => Api.call("PinRadioStation", { id: cell.modelData.id, pinned: !cell.modelData.pinned }, () => page.load()) }
                    ], tile, x, y)
                }
            }
        }
    }

    Loading {
        anchors.centerIn: parent
        visible: !page.loaded
    }
}
