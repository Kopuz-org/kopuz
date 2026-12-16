import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

ColumnLayout {
    id: shelf
    property string title
    property string strapline
    property alias model: list.model
    property alias delegate: list.delegate
    property real tileWidth: 176

    spacing: 12

    property var more: null
    property real rowHeight: tileWidth + Theme.spacing.extraLarge * 2
    function step(direction) {
        const start = list.originX - list.leftMargin
        const end = list.originX + list.contentWidth + list.rightMargin - list.width
        list.contentX = Math.max(start, Math.min(end, list.contentX + direction * (list.width - list.leftMargin - list.rightMargin)))
    }

    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        visible: shelf.title.length > 0 || !!shelf.more || back.visible
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            AppText {
                Layout.fillWidth: true
                visible: shelf.strapline.length > 0
                text: shelf.strapline.toUpperCase()
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                text: shelf.title
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
        }
        TextButton {
            visible: !!shelf.more
            text: Api.t("discover_show_all")
            kind: "text"
            onClicked: shelf.more()
        }
        IconButton {
            id: back
            visible: list.contentWidth + list.leftMargin + list.rightMargin > list.width
            disabled: list.atXBeginning
            icon: "chevron_left"
            tip: Api.t("discover_scroll_back")
            onClicked: shelf.step(-1)
        }
        IconButton {
            visible: back.visible
            disabled: list.atXEnd
            icon: "chevron_right"
            tip: Api.t("discover_scroll_forward")
            onClicked: shelf.step(1)
        }
    }

    ListView {
        id: list
        Layout.fillWidth: true
        Layout.preferredHeight: shelf.rowHeight
        orientation: ListView.Horizontal
        Controls.ScrollBar.horizontal: ThemedScrollBar {}
        spacing: 18
        leftMargin: Theme.spacing.extraLarge
        rightMargin: Theme.spacing.extraLarge
        clip: false
        boundsBehavior: Flickable.StopAtBounds
        property Wheel wheel: Wheel { flick: list; horizontal: true }
        cacheBuffer: 400
    }
}
