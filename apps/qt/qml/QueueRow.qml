import QtQuick
import QtQuick.Layouts

Item {
    id: row
    required property var pane
    required property var track
    required property int position
    required property bool keyed
    readonly property bool current: position === QueueState.current
    readonly property bool controls: keyed || hover.hovered
    height: Math.max(Theme.spacing.extraLarge * 2, Theme.font.larger * 3)
    Accessible.role: Accessible.ListItem
    Accessible.name: [track.title, track.artist].filter(Boolean).join(", ")
    Accessible.onPressAction: pane.play(position)
    HoverHandler { id: hover }
    RowDrag {
        id: drag
        kind: "queue"
        position: row.position
        label: row.track.title || ""
    }
    Rectangle {
        id: surface
        anchors.fill: parent
        anchors.leftMargin: Theme.spacing.small
        anchors.rightMargin: Theme.spacing.small
        radius: Theme.rounding.normal
        border.width: Desktop.keyboardNavigation && row.keyed ? Theme.unit / 2 : 0
        border.color: Theme.primaryIndicator
        color: row.current ? Theme.secondaryContainer : Theme.material ? Theme.surfaceContainerLow : Theme.alpha(Theme.surface, 0)
        opacity: drag.active ? 0.4 : 1
        StateLayer {
            focusable: false
            role: Accessible.ListItem
            label: [row.track?.title, row.track?.artist].filter(Boolean).join(", ")
            radius: parent.radius
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onActivated: row.pane.play(row.position)
            onClicked: mouse => {
                if (mouse.button === Qt.RightButton)
                    Nav.menu(row.pane.options(row.position), surface, mouse.x, mouse.y, art, Nav.pictureName(row.track.title, row.track.artist))
            }
        }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.spacing.small
            anchors.rightMargin: Theme.spacing.small
            spacing: Theme.spacing.small
            opacity: row.position < QueueState.current ? 0.55 : 1
            Item {
                Layout.preferredWidth: Theme.spacing.large
                Layout.fillHeight: true
                AppText {
                    visible: !row.current
                    anchors.centerIn: parent
                    text: row.position + 1
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    font.features: { "tnum": 1 }
                }
                Icon {
                    anchors.centerIn: parent
                    visible: row.current
                    name: "volume"
                    size: Theme.font.larger
                    color: Theme.m3onSecondaryContainer
                }
            }
            Cover {
                id: art
                visible: Store.config.showRowImages !== false
                Layout.preferredWidth: row.height - Theme.spacing.larger
                Layout.preferredHeight: Layout.preferredWidth
                artwork: row.track.artwork || null
                radius: Theme.rounding.small
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: 0
                AppText {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: row.track.title || ""
                    color: row.current ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                    font.weight: row.current ? Font.DemiBold : Font.Normal
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: row.track.artist || ""
                    color: row.current ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    elide: Text.ElideRight
                }
            }
            AppText {
                visible: !row.controls
                text: Api.clock(row.track.durationMs || 0)
                color: row.current ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                font.features: { "tnum": 1 }
            }
            Row {
                visible: row.controls
                Repeater {
                    model: [{ icon: "arrow_up", label: Api.t("move_up"), step: -1 }, { icon: "arrow_down", label: Api.t("move_down"), step: 1 },
                        { icon: "close", label: Api.t("remove_from_queue"), step: 0 }]
                    IconButton {
                        required property var modelData
                        icon: modelData.icon
                        tip: modelData.label
                        size: Theme.spacing.extraLarge + Theme.spacing.smaller
                        focusable: false
                        disabled: row.position + modelData.step < 0 || row.position + modelData.step >= row.pane.total
                            || (!modelData.step && row.current)
                        onClicked: modelData.step ? row.pane.move(row.position, row.position + modelData.step) : QueueState.remove(row.position)
                    }
                }
            }
        }
    }
    RowDrop {
        keys: ["queue", "tracks"]
        onPositionChanged: event => row.pane.scrollEdge(row, event.y)
        onExited: row.pane.scrollEdge(null, 0)
        onPlaced: (source, after) => row.pane.drop(source, row.position + Number(after))
    }
}
