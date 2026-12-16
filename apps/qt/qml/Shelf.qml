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
    property alias actions: actions.data
    readonly property alias viewport: list
    readonly property real pageWidth: Math.max(0, list.width - list.leftMargin - list.rightMargin)
    readonly property real pageStep: pageWidth + list.spacing
    readonly property int currentPage: Math.max(0, Math.round((list.contentX - list.wheel.lowest) / pageStep))

    spacing: 12

    property var more: null
    property real rowHeight: tileWidth + Theme.spacing.extraLarge * 2
    function step(direction) {
        list.wheel.move(direction * pageStep, true)
    }

    function showPage(index) {
        list.wheel.move(list.wheel.lowest + index * pageStep - list.contentX, false)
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
        RowLayout { id: actions; visible: children.length > 0 }
        TextButton {
            visible: !!shelf.more
            text: Api.t("discover_show_all")
            kind: "text"
            onClicked: shelf.more()
        }
        IconButton {
            id: back
            objectName: "shelfBack"
            visible: list.contentWidth + list.leftMargin + list.rightMargin > list.width
            disabled: list.atXBeginning
            icon: "chevron_left"
            tip: Api.t("discover_scroll_back")
            onClicked: shelf.step(-1)
        }
        IconButton {
            objectName: "shelfForward"
            visible: back.visible
            disabled: list.atXEnd
            icon: "chevron_right"
            tip: Api.t("discover_scroll_forward")
            onClicked: shelf.step(1)
        }
    }

    ListView {
        id: list
        objectName: "shelfViewport"
        Layout.fillWidth: true
        Layout.preferredHeight: shelf.rowHeight
        orientation: ListView.Horizontal
        Controls.ScrollBar.horizontal: ThemedScrollBar {}
        spacing: 18
        leftMargin: Theme.spacing.extraLarge
        rightMargin: Theme.spacing.extraLarge
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        property Wheel wheel: Wheel { flick: list; horizontal: true }
        cacheBuffer: 400
    }
}
