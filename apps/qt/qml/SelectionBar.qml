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

    function tracks() {
        return picked ? picked.tracks() : []
    }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: 4

        IconButton {
            icon: "close"
            tip: qsTr("Clear selection")
            onClicked: Nav.clearSelection()
        }
        AppText {
            Layout.rightMargin: 8
            text: Api.plural(qsTr("%1 song selected"), qsTr("%1 songs selected"), bar.count)
            color: Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        IconButton {
            icon: "play"
            tip: Api.t("play")
            onClicked: {
                Store.playTracks(bar.tracks(), 0)
                Nav.clearSelection()
            }
        }
        IconButton {
            icon: "queue"
            tip: Api.t("play_next")
            onClicked: {
                Store.enqueue(bar.tracks(), true)
                Store.raise(qsTr("Playing %1 songs next").arg(bar.count))
                Nav.clearSelection()
            }
        }
        IconButton {
            icon: "playlist"
            tip: Api.t("add_to_queue")
            onClicked: {
                Store.enqueue(bar.tracks(), false)
                Store.raise(qsTr("Added %1 songs to the queue").arg(bar.count))
                Nav.clearSelection()
            }
        }
        IconButton {
            id: add
            visible: Store.canEditPlaylists
            icon: "playlist_add"
            tip: Api.t("add_to_playlist")
            onClicked: {
                Nav.menuPoint = add.mapToItem(null, 0, -8)
                Nav.addToPlaylist(bar.tracks())
            }
        }
        IconButton {
            id: more
            icon: "more"
            tip: qsTr("More")
            onClicked: {
                const picked = bar.picked
                if (!picked)
                    return
                const entries = Nav.tracksMenu(bar.tracks(), () => picked.clear())
                Nav.menu(entries, more, 0, -Math.min(entries.length * 42, 400))
            }
        }
    }
}
