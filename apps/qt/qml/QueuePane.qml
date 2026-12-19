import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Item {
    id: pane
    property var allEntries: []
    property bool historyOpen: false
    readonly property bool sections: UiPrefs.values.queueStyle === "sections" && Store.queueIndex > 0
    readonly property var entries: sections && !historyOpen ? allEntries.slice(Store.queueIndex) : allEntries
    signal closeRequested()
    property int total: 0
    property int serial: 0
    property int dragFrom: -1
    property int dragSlot: -1
    readonly property int upcoming: Math.max(0, total - Store.queueIndex - 1)
    readonly property real stride: 62

    function drop() {
        const from = dragFrom
        const slot = dragSlot
        dragFrom = -1
        dragSlot = -1
        if (from < 0 || slot < 0 || from >= entries.length)
            return
        const to = from < slot ? slot - 1 : slot
        if (to !== from && to < entries.length)
            Store.moveInQueue(entries[from].index, entries[to].index)
    }

    function slotAt(item, y) {
        const at = list.contentItem.mapFromItem(item, 0, y).y
        return Math.max(0, Math.min(entries.length, Math.round(at / stride)))
    }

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
        Api.queue(items => {
            if (mine !== pane.serial)
                return
            pane.historyOpen = false
            pane.allEntries = items
            pane.total = items.length
            const at = pane.entries.findIndex(entry => entry.index === Store.queueIndex)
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
            AppText {
                Layout.fillWidth: true
                text: qsTr("Up next")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.title
                font.weight: Font.Bold
            }
            AppText {
                text: Api.plural(qsTr("%1 song"), qsTr("%1 songs"), pane.total)
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
            }
            IconButton {
                icon: "close"
                size: 36
                tip: Api.t("close")
                onClicked: pane.closeRequested()
            }
        }

        Flow {
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            spacing: 8
            TextButton {
                kind: "tonal"
                height_: 34
                icon: "shuffle"
                text: Api.t("shuffle")
                disabled: pane.upcoming < 2
                onClicked: Store.shuffleUpcoming()
            }
            TextButton {
                kind: "tonal"
                height_: 34
                icon: "save"
                text: Api.t("save")
                disabled: pane.entries.length === 0
                onClicked: Nav.newPlaylist(pane.allEntries.map(entry => entry.track))
            }
            TextButton {
                kind: "tonal"
                height_: 34
                icon: "clear_all"
                text: Api.t("clear")
                disabled: pane.upcoming === 0
                onClicked: Store.clearUpcoming()
            }
            TextButton {
                kind: "text"
                height_: 34
                icon: "graphic_eq"
                text: Api.t("now_playing")
                visible: Store.queueIndex >= 0
                onClicked: {
                    const at = pane.entries.findIndex(entry => entry.index === Store.queueIndex)
                    if (at >= 0)
                        list.positionViewAtIndex(at, ListView.Beginning)
                }
            }
        }

        TextButton {
            visible: pane.sections
            Layout.leftMargin: 16
            kind: "text"
            text: pane.historyOpen ? qsTr("Hide played songs") : qsTr("Show played songs (%1)").arg(Store.queueIndex)
            onClicked: {
                pane.historyOpen = !pane.historyOpen
                list.positionViewAtBeginning()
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
            property Wheel wheel: Wheel { flick: list }
            ScrollBar.vertical: ThemedScrollBar {}

            Rectangle {
                parent: list.contentItem
                visible: pane.dragSlot >= 0 && pane.dragSlot !== pane.dragFrom && pane.dragSlot !== pane.dragFrom + 1
                x: 16
                width: list.width - 32
                y: pane.dragSlot * pane.stride - 2
                height: 3
                radius: 1.5
                color: Theme.primary
                z: 2
            }

            Timer {
                id: edgeScroll
                property real speed: 0
                interval: 16
                repeat: true
                running: pane.dragFrom >= 0 && speed !== 0
                onTriggered: list.contentY = Math.max(list.originY, Math.min(list.contentY + speed, list.originY + list.contentHeight - list.height))
            }

            delegate: Item {
                id: entry
                required property var modelData
                required property int index
                readonly property bool current: modelData.index === Store.queueIndex
                readonly property bool played: modelData.index < Store.queueIndex
                width: ListView.view.width
                height: 60
                opacity: pane.dragFrom === entry.index ? 0.4 : 1
                ListView.delayRemove: pane.dragFrom === entry.index
                Component.onDestruction: if (pane.dragFrom === entry.index) pane.dragFrom = -1

                function options() {
                    const here = entry.modelData.index
                    const last = pane.entries.length - 1
                    const list = [{ label: Api.t("play"), icon: "play", action: () => Store.jump(here) }]
                    if (entry.index > 0)
                        list.push({ label: qsTr("Move Up"), icon: "arrow_up", action: () => Store.moveInQueue(here, pane.entries[entry.index - 1].index) })
                    if (entry.index < last)
                        list.push({ label: qsTr("Move Down"), icon: "arrow_down", action: () => Store.moveInQueue(here, pane.entries[entry.index + 1].index) })
                    return list.concat([
                        { label: Api.t("remove_from_queue"), icon: "remove", action: () => Store.removeFromQueue([here]) },
                        { divider: true }
                    ])
                }

                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    radius: !Theme.material ? Theme.rounding.normal : entry.current ? height / 2 : 5
                    topLeftRadius: Theme.material && !entry.current && entry.index === 0 ? 18 : radius
                    topRightRadius: topLeftRadius
                    bottomLeftRadius: Theme.material && !entry.current && entry.index === pane.entries.length - 1 ? 18 : radius
                    bottomRightRadius: bottomLeftRadius
                    color: entry.current ? Theme.secondaryContainer : Theme.material ? Theme.surfaceContainerLow : "transparent"
                    Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                    Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.OutCubic } }
                    StateLayer {
                        focusable: false
                        radius: parent.radius
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        onActivated: Store.jump(entry.modelData.index)
                        onMenuRequested: (x, y) => Nav.menu(entry.options().concat(Nav.trackMenu(entry.modelData.track).slice(3)), entry, x, y)
                        onClicked: mouse => {
                            if (mouse.button === Qt.RightButton)
                                Nav.menu(entry.options().concat(Nav.trackMenu(entry.modelData.track).slice(3)), entry, mouse.x, mouse.y)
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
                        AppText {
                            Layout.fillWidth: true
                            text: entry.modelData.track.title
                            color: entry.current ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: Theme.font.normal
                            font.weight: entry.current ? Font.DemiBold : Font.Normal
                            elide: Text.ElideRight
                        }
                        AppText {
                            Layout.fillWidth: true
                            text: entry.modelData.track.artist
                            color: entry.current ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            elide: Text.ElideRight
                        }
                    }
                    AppText {
                        text: Api.clock(entry.modelData.track.durationMs)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        font.features: { "tnum": 1 }
                    }
                    Item {
                        Layout.preferredWidth: 28
                        Layout.fillHeight: true
                        Icon {
                            anchors.centerIn: parent
                            name: "drag"
                            size: 20
                            color: Theme.m3onSurfaceVariant
                            opacity: handle.containsMouse || handle.pressed ? 1 : 0.55
                        }
                        MouseArea {
                            id: handle
                            anchors.fill: parent
                            hoverEnabled: true
                            preventStealing: true
                            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                            onPressed: mouse => {
                                pane.dragFrom = entry.index
                                pane.dragSlot = pane.slotAt(handle, mouse.y)
                            }
                            onPositionChanged: mouse => {
                                if (!pressed)
                                    return
                                pane.dragSlot = pane.slotAt(handle, mouse.y)
                                const y = list.mapFromItem(handle, 0, mouse.y).y
                                edgeScroll.speed = y < 48 ? -8 : y > list.height - 48 ? 8 : 0
                            }
                            onReleased: {
                                edgeScroll.speed = 0
                                pane.drop()
                            }
                            onCanceled: {
                                edgeScroll.speed = 0
                                pane.dragFrom = -1
                                pane.dragSlot = -1
                            }
                        }
                    }
                }
            }
        }
    }
}
