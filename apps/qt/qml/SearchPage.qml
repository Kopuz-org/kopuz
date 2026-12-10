import QtQuick
import QtQuick.Layouts

/// Search: a large bar, then the best songs, albums and whatever shelves the source adds.
ScrollPage {
    id: page
    property var results: null
    property bool loading: false
    property int serial: 0
    property var suggestions: []

    Component.onCompleted: {
        bar.text = Nav.query
        if (Theme.material)
            bar.focusInput()
        if (Nav.query)
            run()
    }

    Connections {
        target: Nav
        enabled: !Theme.material
        function onQueryChanged() {
            if (bar.text !== Nav.query)
                bar.text = Nav.query
        }
    }

    Timer {
        id: delay
        interval: 300
        onTriggered: page.run()
    }

    Timer {
        id: suggestDelay
        interval: 150
        onTriggered: {
            const query = bar.text.trim()
            if (!query) {
                page.suggestions = []
                return
            }
            Api.call("GetSearchSuggestions", { query: query }, reply => {
                if (bar.text.trim() === query)
                    page.suggestions = (reply.suggestions || []).filter(item => item.text.toLowerCase() !== query.toLowerCase() || item.item).slice(0, 8)
            }, () => page.suggestions = [])
        }
    }

    function run() {
        const query = bar.text.trim()
        Nav.query = query
        serial += 1
        const mine = serial
        if (!query) {
            results = null
            loading = false
            return
        }
        loading = true
        Api.call("Search", { query: query }, reply => {
            if (mine !== page.serial)
                return
            page.results = reply
            page.loading = false
        }, error => {
            if (mine !== page.serial)
                return
            page.loading = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        spacing: 16

        Text {
            text: Theme.material || !Nav.query ? qsTr("Search") : qsTr("Results for \"%1\"").arg(Nav.query)
            color: Theme.m3onSurface
            font.pixelSize: Theme.material ? Theme.font.display : Theme.font.headline
            font.weight: Font.Bold
            Layout.fillWidth: true
            elide: Text.ElideRight
        }
        SearchBar {
            id: bar
            visible: Theme.material
            Layout.fillWidth: true
            Layout.maximumWidth: 720
            size: 56
            placeholder: qsTr("Songs, albums, artists")
            onTextChanged: {
                delay.restart()
                suggestDelay.restart()
            }
            onAccepted: {
                delay.stop()
                page.run()
            }
        }
        Flow {
            Layout.fillWidth: true
            Layout.maximumWidth: 720
            visible: page.suggestions.length > 0
            spacing: 8
            Repeater {
                model: page.suggestions
                delegate: Chip {
                    required property var modelData
                    text: modelData.item ? modelData.item.title : modelData.text
                    icon: modelData.fromHistory ? "history" : modelData.item ? "open_new" : "search"
                    onClicked: {
                        if (modelData.item) {
                            Nav.openItem(modelData.item)
                            return
                        }
                        bar.text = modelData.text
                        delay.stop()
                        page.suggestions = []
                        page.run()
                    }
                }
            }
        }
        Text {
            visible: !!(page.results && page.results.correction)
            text: qsTr("Showing results for %1").arg(page.results && page.results.correction || "")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.normal
            font.italic: true
        }
    }

    Loading {
        Layout.alignment: Qt.AlignHCenter
        visible: page.loading && !page.results
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: !!page.results && (page.results.tracks || []).length > 0
        spacing: 8
        Text {
            Layout.leftMargin: Theme.spacing.extraLarge
            text: qsTr("Songs")
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        TrackColumn {
            tracks: page.results ? (page.results.tracks || []).slice(0, 8) : []
        }
    }

    Shelf {
        Layout.fillWidth: true
        visible: !!page.results && (page.results.albums || []).length > 0
        title: qsTr("Albums")
        model: page.results ? page.results.albums || [] : []
        delegate: AlbumTile {}
    }

    CatalogShelves {
        model: page.results ? page.results.shelves || [] : []
    }

    ColumnLayout {
        Layout.alignment: Qt.AlignHCenter
        Layout.topMargin: 80
        visible: !page.loading && !!page.results && (page.results.tracks || []).length === 0
            && (page.results.albums || []).length === 0 && (page.results.shelves || []).length === 0
        spacing: 12
        Icon {
            Layout.alignment: Qt.AlignHCenter
            name: "search"
            size: 56
            color: Theme.outline
        }
        Text {
            text: qsTr("Nothing matches \"%1\"").arg(Nav.query)
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.large
        }
    }
}
