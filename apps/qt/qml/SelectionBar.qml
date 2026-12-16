import QtQuick
import QtQuick.Layouts

Rectangle {
    id: bar
    readonly property var picked: Nav.selection
    readonly property int count: Nav.selectionCount

    implicitWidth: row.implicitWidth + 24
    implicitHeight: 56
    radius: Theme.material ? 28 : Theme.rounding.large
    color: Theme.material ? Theme.secondaryContainer : Theme.surfaceContainerHigh
    border.width: Theme.material ? 0 : 1
    border.color: Theme.outlineVariant
    opacity: count > 0 ? 1 : 0
    visible: opacity > 0
    enabled: count > 0
    scale: count > 0 ? 1 : 0.9
    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
    Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: 4

        IconButton {
            icon: "close"
            tip: Api.t("cancel")
            onClicked: Nav.clearSelection()
        }
        AppText {
            Layout.rightMargin: 8
            text: Api.t("library_selected", { count: bar.count })
            color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        IconButton {
            icon: "play"
            tip: Api.t("play")
            onClicked: bar.picked.perform(items => Store.playTracks(items, 0))
        }
        IconButton {
            icon: "queue"
            tip: Api.t("play_next")
            onClicked: bar.picked.perform(items => Store.enqueue(items, true))
        }
        IconButton {
            icon: "playlist"
            tip: Api.t("add_to_queue")
            onClicked: bar.picked.perform(items => Store.enqueue(items, false))
        }
        IconButton {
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
            tip: Api.t(bar.picked && bar.picked.remove ? "remove_from_playlist" : "delete")
            onClicked: {
                Nav.menuPoint = remove.mapToItem(null, 0, 0)
                bar.picked.removeSelected()
            }
        }
        IconButton {
            id: more
            icon: "more"
            tip: qsTr("More")
            onClicked: bar.picked.showMenu(more, 0, 0)
        }
    }
}
