pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Rectangle {
    id: bar
    readonly property var picked: Nav.selection
    readonly property int count: Nav.selectionCount
    property real zoom: 1
    readonly property color ink: Theme.m3onSurface

    readonly property real expandedWidth: 24 + closeButton.implicitWidth + countBadge.implicitWidth + 8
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
            kind: Theme.material ? "tonal" : "text"
            icon: verb.icon
            text: verb.tip
            textColor: Theme.material ? "transparent" : bar.ink
            onClicked: verb.clicked()
        }
        IconButton {
            id: small
            visible: bar.compact
            kind: Theme.material ? "tonal" : "standard"
            icon: verb.icon
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : bar.ink
            tip: verb.tip
            onClicked: verb.clicked()
        }
    }

    implicitWidth: row.implicitWidth + (Theme.material ? 28 : 24)
    implicitHeight: Theme.material ? 60 : 56
    radius: Theme.material ? Theme.corner(28) : Theme.rounding.large
    color: Theme.surfaceContainerHigh
    border.width: 1
    border.color: Theme.material ? Theme.alpha(Theme.outlineVariant, 0.35) : Theme.outlineVariant
    opacity: count > 0 ? 1 : 0
    visible: opacity > 0
    enabled: count > 0
    scale: zoom * (count > 0 ? 1 : 0.9)
    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
    Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: Theme.material ? 6 : 4

        IconButton {
            id: closeButton
            icon: "close"
            iconColor: bar.ink
            tip: Api.t("cancel")
            onClicked: Nav.clearSelection()
        }
        Rectangle {
            id: countBadge
            Layout.rightMargin: 6
            implicitWidth: counter.implicitWidth + (Theme.material ? 20 : 0)
            implicitHeight: Theme.material ? Math.max(30, counter.implicitHeight + 10) : counter.implicitHeight
            radius: Theme.material ? height / 2 : 0
            color: Theme.material ? Theme.primaryContainer : "transparent"
            AppText {
                id: counter
                anchors.centerIn: parent
                text: Api.t("library_selected", { count: bar.count })
                color: Theme.material ? Theme.m3onPrimaryContainer : bar.ink
                font.pixelSize: Theme.font.normal
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.normal)
            }
        }
        IconButton {
            id: play
            kind: Theme.material ? "filled" : "standard"
            icon: "play"
            iconColor: Theme.material ? Theme.m3onPrimary : bar.ink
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
                Nav.menuAnchor = add
                Nav.addToPlaylist(items)
            })
        }
        IconButton {
            id: remove
            visible: !!bar.picked && (bar.picked.canDelete || !!bar.picked.remove)
            kind: Theme.material ? "tonal" : "standard"
            icon: bar.picked && bar.picked.remove ? "remove" : "delete"
            iconColor: Theme.material ? Theme.m3onSecondaryContainer : bar.ink
            tip: Api.t(bar.picked && bar.picked.remove ? "remove_from_playlist" : "delete")
            onClicked: {
                Nav.menuPoint = remove.mapToItem(null, 0, 0)
                bar.picked.removeSelected()
            }
        }
        IconButton {
            id: more
            icon: "more"
            iconColor: bar.ink
            tip: Api.t("more_options")
            onClicked: bar.picked.showMenu(more, 0, 0)
        }
    }
}
