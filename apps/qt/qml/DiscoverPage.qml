import QtQuick
import QtQuick.Layouts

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

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        AppText {
            Layout.fillWidth: true
            text: Api.t("discover")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.display
            font.weight: Font.Bold
        }
        SearchTrigger {
            Layout.fillWidth: true
            Layout.maximumWidth: implicitWidth
            label: Api.t("discover_search_hint")
        }
        IconButton {
            disabled: page.loading
            icon: "refresh"
            tip: Api.t("refresh")
            onClicked: {
                page.load("")
                Api.call("RefreshDiscoverRows", {}, reply => page.rows = reply, () => {})
            }
        }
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
            id: catalogTile
            required property var modelData
            implicitWidth: 176
            title: modelData.title
            subtitle: modelData.subtitle || ""
            artwork: modelData.artwork || null
            icon: "sparkle"
            onOpen: Nav.openItem(modelData)
            onPlay: Nav.openItem(modelData)
            onMenu: (x, y) => Nav.menu(Nav.catalogMenu(modelData), catalogTile, x, y)
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: !!page.rows && (page.rows.forgottenFavorites || []).length > 0
        spacing: 8
        AppText {
            Layout.leftMargin: Theme.spacing.extraLarge
            text: Api.t("discover_forgotten_favorites")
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
        title: Api.t("discover_never_played")
        model: page.rows ? page.rows.neverPlayed || [] : []
        delegate: AlbumTile {}
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loading
    }
}
