import QtQuick
import QtQuick.Layouts

Item {
    id: side
    required property string kind
    required property real available
    required property real otherWidth
    readonly property bool lyrics: kind === "lyrics"
    readonly property bool onLeft: UiPrefs.values.queueSide === "left"
    readonly property string preference: lyrics ? "lyricsWidth" : "queueWidth"
    readonly property real gutter: Theme.material ? 16 : 6
    readonly property real reserve: Nav.paired && Nav.canPair ? (lyrics ? 300 + gutter : otherWidth) + 520 : 360
    readonly property real limit: Math.max(300, Math.min(lyrics ? 800 : 600, available - reserve - gutter))
    readonly property real desired: drag.pressed ? drag.preview : UiPrefs.values[preference]
    readonly property real paneWidth: Math.min(limit, desired)
    Layout.fillHeight: true
    visible: Nav.paneOpen(kind)
    Layout.preferredWidth: paneWidth + gutter
    clip: true

    Rectangle {
        width: side.paneWidth
        anchors.left: side.onLeft ? parent.left : undefined
        anchors.right: side.onLeft ? undefined : parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.topMargin: Theme.material ? 10 : 0
        radius: Theme.corner(Theme.material ? 24 : 0)
        color: Theme.alpha(Theme.material ? Theme.surface : Theme.surfaceContainerLow, Theme.backdrop ? 0.6 : 1)
        border.width: Theme.material ? 0 : 1
        border.color: Theme.outlineVariant
        clip: true

        PaneCorners { radius: parent.radius }
        Loader {
            anchors.fill: parent
            active: Nav.paneOpen(side.kind)
            sourceComponent: side.lyrics ? lyricsPage : side.kind === "panels" ? pluginsPage : queuePage
        }
    }

    MouseArea {
        id: drag
        objectName: "resize." + side.kind
        anchors.left: side.onLeft ? undefined : parent.left
        anchors.right: side.onLeft ? parent.right : undefined
        anchors.top: parent.top
        anchors.topMargin: 10
        anchors.bottom: parent.bottom
        width: side.gutter
        hoverEnabled: true
        cursorShape: Qt.SplitHCursor
        property real start
        property real preview
        onPressed: mouse => {
            preview = side.width - width
            start = preview - mapToItem(side.parent, mouse.x, 0).x * (side.onLeft ? 1 : -1)
        }
        onPositionChanged: mouse => {
            if (pressed)
                preview = Math.max(300, Math.min(side.limit, start + mapToItem(side.parent, mouse.x, 0).x * (side.onLeft ? 1 : -1)))
        }
        onReleased: UiPrefs.set(side.preference, Math.round(preview))
        onDoubleClicked: UiPrefs.set(side.preference, UiPrefs.defaults[side.preference])

        Rectangle {
            visible: Theme.material
            anchors.centerIn: parent
            width: drag.containsMouse || drag.pressed ? 6 : 4
            height: drag.pressed ? 64 : drag.containsMouse ? 48 : 36
            radius: width / 2
            color: drag.containsMouse || drag.pressed ? Theme.primary : Theme.outlineVariant
            Behavior on height { NumberAnimation { duration: Theme.anim.small } }
        }
    }

    Component {
        id: queuePage
        QueuePane { onCloseRequested: Nav.togglePane("queue") }
    }
    Component {
        id: lyricsPage
        ColumnLayout {
            spacing: 8
            RowLayout {
                Layout.leftMargin: 20
                Layout.rightMargin: 8
                Layout.topMargin: 14
                AppText {
                    Layout.fillWidth: true
                    text: Api.t("lyrics")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.title
                    font.weight: Font.Bold
                }
                IconButton {
                    icon: "close"
                    tip: qsTr("Close")
                    onClicked: Nav.togglePane("lyrics")
                }
            }
            LyricsView {
                Layout.fillHeight: true
                Layout.fillWidth: true
                Layout.margins: 16
                fontSize: Theme.font.title
            }
        }
    }
    Component {
        id: pluginsPage
        ScrollPage {
            topPadding: 20
            PluginPanels {
                Layout.leftMargin: 12
                Layout.rightMargin: 12
                place: "PANEL_PLACE_NOW_PLAYING"
                target: Store.track ? { trackKey: Store.track.key } : ({})
            }
        }
    }
}
