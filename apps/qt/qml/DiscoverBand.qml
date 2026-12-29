import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: band
    required property string title
    property string kind: "catalog"
    property var items: []
    property var more: null
    property bool waiting: false
    property string failure
    readonly property bool cold: waiting && !items.length
    signal retry()
    visible: cold || !!items.length || !!failure
    Layout.fillWidth: true
    spacing: Theme.spacing.normal
    opacity: waiting && !cold ? 0.55 : 1
    Behavior on opacity { NumberAnimation { duration: Theme.anim.effects } }

    AppText {
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.fillWidth: true
        visible: band.cold || !!band.failure
        text: band.title
        color: Theme.m3onSurface
        font.pixelSize: Theme.font.title
        font.weight: Theme.weighted(Theme.material ? Font.ExtraBold : Font.Bold, Theme.font.title)
        elide: Text.ElideRight
    }
    RowLayout {
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.fillWidth: true
        visible: !!band.failure && !band.cold
        AppText {
            Layout.fillWidth: true
            text: band.failure
            color: Theme.m3onSurfaceVariant
            wrapMode: Text.Wrap
        }
        TextButton {
            text: Api.t("retry")
            kind: "tonal"
            onClicked: band.retry()
        }
    }
    Row {
        id: placeholders
        visible: band.cold
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.preferredHeight: UiPrefs.tileWidth + Theme.spacing.extraLarge * 2
        spacing: Theme.spacing.larger
        Accessible.role: Accessible.ProgressBar
        Accessible.name: Api.t("discover_more_loading")
        SequentialAnimation on opacity {
            running: placeholders.visible && Theme.spatial
            loops: Animation.Infinite
            NumberAnimation { from: 1; to: 0.5; duration: Theme.anim.large * 2; easing.type: Easing.InOutSine }
            NumberAnimation { from: 0.5; to: 1; duration: Theme.anim.large * 2; easing.type: Easing.InOutSine }
        }
        Repeater {
            model: band.cold ? Math.floor((placeholders.width + placeholders.spacing) / (UiPrefs.tileWidth + placeholders.spacing)) : 0
            delegate: Rectangle {
                width: UiPrefs.tileWidth
                height: width
                color: Theme.surfaceContainerHigh
                radius: Theme.material ? Theme.corner(20) : Theme.rounding.normal
            }
        }
    }
    Shelf {
        Layout.fillWidth: true
        visible: band.items.length > 0
        title: band.title
        model: band.items
        tileWidth: UiPrefs.tileWidth
        more: band.more
        opacity: visible ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Theme.anim.effects } }
        delegate: band.kind === "album" ? album : band.kind === "radio" ? radio : catalog
        Component { id: album; AlbumTile { width: UiPrefs.tileWidth } }
        Component { id: catalog; CatalogTile { width: UiPrefs.tileWidth } }
        Component {
            id: radio
            Tile {
                id: song
                objectName: "forgottenSong"
                required property var modelData
                width: UiPrefs.tileWidth
                title: modelData.title || ""
                subtitle: modelData.artist || ""
                artwork: modelData.artwork || null
                icon: "note"
                onOpen: play()
                onPlay: Store.play({ trackRadio: { key: modelData.key } })
                onMenu: (x, y) => Nav.menu(Nav.trackMenu(modelData), song, x, y)
            }
        }
    }
}
