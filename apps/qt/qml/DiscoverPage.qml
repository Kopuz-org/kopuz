import QtQuick
import QtQuick.Layouts

/// Discover: the source's own feed, shelf after shelf, loading more near the end. A library
/// without a feed gets its mixes, forgotten favorites and albums never played instead.
ScrollPage {
    id: page
    property var shelves: []
    property var rows: null
    property string continuation: ""
    property bool loading: false

    Component.onCompleted: load("")

    function load(after) {
        if (loading)
            return
        loading = true
        Api.call("GetCatalog", after ? { continuation: after } : {}, reply => {
            page.loading = false
            if (after && after !== page.continuation)
                return
            page.shelves = after ? page.shelves.concat(reply.shelves || []) : reply.shelves || []
            page.continuation = reply.continuation || ""
            if (!after && page.shelves.length === 0)
                page.loadRows()
        }, () => {
            page.loading = false
            if (!after)
                page.loadRows()
        })
    }

    function loadRows() {
        Api.call("GetDiscoverRows", {}, reply => page.rows = reply, () => {})
    }

    onContentYChanged: {
        if (continuation && !loading && contentY + height > contentHeight - 600)
            load(continuation)
    }

    Text {
        Layout.leftMargin: Theme.spacing.extraLarge
        text: qsTr("Discover")
        color: Theme.m3onSurface
        font.pixelSize: Theme.font.display
        font.weight: Font.Bold
    }

    CatalogShelves {
        model: page.shelves
    }

    Shelf {
        Layout.fillWidth: true
        visible: !!page.rows && (page.rows.mixes || []).length > 0
        title: qsTr("Mixes for you")
        model: page.rows ? page.rows.mixes || [] : []
        delegate: Tile {
            required property var modelData
            width: 176
            title: modelData.title
            subtitle: modelData.subtitle || ""
            artwork: modelData.artwork || null
            icon: "sparkle"
            onOpen: Nav.openItem(modelData)
            onPlay: Nav.openItem(modelData)
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: !!page.rows && (page.rows.forgottenFavorites || []).length > 0
        spacing: 8
        Text {
            Layout.leftMargin: Theme.spacing.extraLarge
            text: qsTr("Forgotten favorites")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        TrackColumn {
            tracks: page.rows ? (page.rows.forgottenFavorites || []).slice(0, 10) : []
        }
    }

    Shelf {
        Layout.fillWidth: true
        visible: !!page.rows && (page.rows.neverPlayed || []).length > 0
        title: qsTr("Never played")
        model: page.rows ? page.rows.neverPlayed || [] : []
        delegate: AlbumTile {}
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loading
    }
}
