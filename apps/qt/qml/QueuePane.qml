import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

/// Up next: the queue around the playing song. Click jumps to an entry; its menu removes it.
Item {
    id: pane
    property var entries: []
    property int total: 0
    property int serial: 0

    readonly property string stamp: Store.queueRevision + "-" + Store.queueEpoch + "-" + Store.queueIndex
    onStampChanged: reload.restart()
    Component.onCompleted: load()

    Timer {
        id: reload
        interval: 60
        onTriggered: pane.load()
    }

    function load() {
        serial += 1
        const mine = serial
        Api.all("GetQueue", {}, reply => ({ items: reply.items || [], total: reply.total || 0 }), items => {
            if (mine !== pane.serial)
                return
            pane.entries = items
            pane.total = items.length
            const at = items.findIndex(entry => entry.index === Store.queueIndex)
            if (at >= 0)
                list.positionViewAtIndex(at, ListView.Beginning)
        }, () => {})
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 8
            Layout.topMargin: 16
            Text {
                Layout.fillWidth: true
                text: qsTr("Up next")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
            }
            Text {
                text: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), pane.total)
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
            }
            IconButton {
                icon: "close"
                size: 36
                onClicked: Nav.pane = ""
            }
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            model: pane.entries
            clip: true
            spacing: 2
            bottomMargin: 24
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            delegate: Item {
                id: entry
                required property var modelData
                readonly property bool current: modelData.index === Store.queueIndex
                readonly property bool played: modelData.index < Store.queueIndex
                width: ListView.view.width
                height: 60

                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    radius: Theme.rounding.normal
                    color: entry.current ? Theme.secondaryContainer : "transparent"
                    StateLayer {
                        radius: parent.radius
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        onClicked: mouse => {
                            if (mouse.button === Qt.RightButton)
                                Nav.menu([
                                    { label: qsTr("Play"), icon: "play", action: () => Store.jump(entry.modelData.index) },
                                    { label: qsTr("Remove from Queue"), icon: "remove", action: () => Store.removeFromQueue([entry.modelData.index]) },
                                    { divider: true }
                                ].concat(Nav.trackMenu(entry.modelData.track).slice(3)), entry, mouse.x, mouse.y)
                            else
                                Store.jump(entry.modelData.index)
                        }
                    }
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 16
                    spacing: 12
                    opacity: entry.played ? 0.5 : 1

                    Cover {
                        Layout.preferredWidth: 44
                        Layout.preferredHeight: 44
                        artwork: entry.modelData.track.artwork || null
                        radius: Theme.rounding.small
                        Equalizer {
                            anchors.centerIn: parent
                            visible: entry.current
                            color: "white"
                        }
                        Rectangle {
                            anchors.fill: parent
                            radius: parent.radius
                            color: Theme.alpha(Theme.scrim, 0.45)
                            visible: entry.current
                            z: -1
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        Text {
                            Layout.fillWidth: true
                            text: entry.modelData.track.title
                            color: entry.current ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: Theme.font.normal
                            font.weight: entry.current ? Font.DemiBold : Font.Normal
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.fillWidth: true
                            text: entry.modelData.track.artist
                            color: entry.current ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            elide: Text.ElideRight
                        }
                    }
                    Text {
                        text: Api.clock(entry.modelData.track.durationMs)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.features: { "tnum": 1 }
                    }
                }
            }
        }
    }
}
