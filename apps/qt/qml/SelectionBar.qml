pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Rectangle {
    id: bar
    readonly property var picked: Nav.selection
    readonly property int count: Nav.selectionCount
    property real zoom: 1

    readonly property real expandedWidth: 24 + closeButton.implicitWidth + counter.implicitWidth + 8
        + play.implicitWidth + next.labelWidth + queue.labelWidth + more.implicitWidth
        + (Store.canEditPlaylists ? add.labelWidth + row.spacing : 0)
        + (remove.visible ? remove.implicitWidth + row.spacing : 0) + 5 * row.spacing
    readonly property bool compact: Desktop.touchNavigation || !parent || expandedWidth > parent.width / zoom - 32

    component Verb: Item {
        id: verb
        required property string icon
        required property string tip
        signal clicked()
        readonly property real labelWidth: full.implicitWidth
        implicitWidth: bar.compact ? small.implicitWidth : labelWidth
        implicitHeight: Math.max(small.implicitHeight, full.implicitHeight)
        TextButton {
            id: full
            visible: !bar.compact
            kind: "text"
            icon: verb.icon
            text: verb.tip
            textColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            onClicked: verb.clicked()
        }
        IconButton {
            id: small
            visible: bar.compact
            icon: verb.icon
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            tip: verb.tip
            onClicked: verb.clicked()
        }
    }

    implicitWidth: row.implicitWidth + 24
    implicitHeight: 56
    radius: Theme.material ? 28 : Theme.rounding.large
    color: Theme.material ? Theme.secondaryContainer : Theme.surfaceContainerHigh
    border.width: Theme.material ? 0 : 1
    border.color: Theme.outlineVariant
    opacity: count > 0 ? 1 : 0
    visible: opacity > 0
    enabled: count > 0
    scale: zoom * (count > 0 ? 1 : 0.9)
    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
    Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: 4

        IconButton {
            id: closeButton
            icon: "close"
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            tip: Api.t("cancel")
            onClicked: Nav.clearSelection()
        }
        AppText {
            id: counter
            Layout.rightMargin: 8
            text: Api.t("library_selected", { count: bar.count })
            color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        IconButton {
            id: play
            icon: "play"
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            tip: Api.t("play")
            onClicked: bar.picked.perform(items => Store.playTracks(items, 0))
        }
        Verb {
            id: next
            icon: "queue"
            tip: Api.t("play_next")
            onClicked: bar.picked.perform(items => Store.enqueue(items, true))
        }
        Verb {
            id: queue
            icon: "playlist"
            tip: Api.t("add_to_queue")
            onClicked: bar.picked.perform(items => Store.enqueue(items, false))
        }
        Verb {
            id: add
            visible: Store.canEditPlaylists
            icon: "playlist_add"
            tip: Api.t("add_to_playlist")
            onClicked: bar.picked.perform(items => {
                Nav.menuPoint = add.mapToItem(null, 0, 0)
                Nav.addToPlaylist(items)
            })
        }
        IconButton {
            id: remove
            visible: !!bar.picked && (bar.picked.canDelete || !!bar.picked.remove)
            icon: bar.picked && bar.picked.remove ? "remove" : "delete"
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            tip: Api.t(bar.picked && bar.picked.remove ? "remove_from_playlist" : "delete")
            onClicked: {
                Nav.menuPoint = remove.mapToItem(null, 0, 0)
                bar.picked.removeSelected()
            }
        }
        IconButton {
            id: more
            icon: "more"
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            tip: Api.t("more_options")
            onClicked: bar.picked.showMenu(more, 0, 0)
        }
    }
}
