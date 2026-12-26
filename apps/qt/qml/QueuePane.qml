import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Item {
    id: queuePane
    readonly property alias scrollEdges: indicator.edges
    property bool historyOpen: false
    property bool following: true
    readonly property bool sections: UiPrefs.values.queueStyle === "sections" && QueueState.current >= 0
    readonly property int first: sections && !historyOpen ? QueueState.current : 0
    readonly property int total: QueueState.tracks.length
    readonly property int current: QueueState.current
    readonly property var entries: QueueState.tracks.slice(first)

    property bool registered: false
    property bool dirty: false
    function observe(wanted) {
        if (wanted === registered) return
        registered = wanted
        QueueState.viewers += wanted ? 1 : -1
    }
    onVisibleChanged: {
        observe(visible)
        if (visible) {
            if (dirty) sync()
            Qt.callLater(follow)
        }
    }
    Component.onCompleted: {
        if (visible) sync()
        else dirty = true
        observe(visible)
    }
    Component.onDestruction: observe(false)
    onEntriesChanged: {
        if (visible) sync()
        else dirty = true
    }
    property var shown: []
    function sync() {
        dirty = false
        const kept = entries.indexOf(shown[list.currentIndex])
        shown = entries
        const y = list.contentY - list.originY
        const at = kept < 0 ? Math.max(0, list.currentIndex) : kept
        list.model = entries
        list.forceLayout()
        list.currentIndex = Math.min(at, list.count - 1)
        list.contentY = list.originY + Math.max(0, Math.min(y, list.contentHeight + list.bottomMargin - list.height))
    }
    onCurrentChanged: Qt.callLater(follow)
    onSectionsChanged: Qt.callLater(follow)
    onTotalChanged: Qt.callLater(follow)
    function follow() {
        if (!following || current < first || !total)
            return
        if (!list.activeFocus)
            list.currentIndex = current - first
        if (sections && !historyOpen)
            list.positionViewAtBeginning()
        else
            list.positionViewAtIndex(current - first, sections ? ListView.Beginning : ListView.Center)
    }
    function rearm() {
        following = true
        follow()
    }
    function scrollEdge(item, y) {
        if (!item) {
            scroll.step = 0
            return
        }
        const local = list.mapFromItem(item, 0, y).y
        const edge = Theme.spacing.extraLarge
        scroll.step = local < edge ? -Theme.spacing.small : local > list.height - edge ? Theme.spacing.small : 0
    }
    Timer {
        id: scroll
        property real step: 0
        interval: 16
        repeat: true
        running: step !== 0
        onTriggered: {
            queuePane.following = false
            list.contentY = list.wheel.clamp(list.contentY + step)
        }
    }
    function play(at) {
        following = true
        QueueState.jump(at)
        Qt.callLater(follow)
    }
    function move(from, to) {
        if (to < 0 || to >= total)
            return
        if (to < first)
            historyOpen = true
        QueueState.move(from, to)
        list.currentIndex = to - first
    }
    function drop(source, at) {
        scroll.step = 0
        if (source.kind === "queue") {
            const from = source.position
            const to = at > from ? at - 1 : at
            if (from !== to)
                Qt.callLater(queuePane.move, from, to)
        } else {
            source.collect(rows => QueueState.insert(at, rows))
        }
    }
    function options(at) {
        const entries = Nav.trackMenu(QueueState.tracks[at], { jump: () => queuePane.play(at) })
        const edits = []
        if (at > 0)
            edits.push({ label: Api.t("move_up"), icon: "arrow_up", action: () => queuePane.move(at, at - 1) })
        if (at + 1 < total)
            edits.push({ label: Api.t("move_down"), icon: "arrow_down", action: () => queuePane.move(at, at + 1) })
        if (at !== current)
            edits.push({ label: Api.t("remove_from_queue"), icon: "remove", action: () => QueueState.remove(at) })
        return entries.concat([{ divider: true }], edits)
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.spacing.small
        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.normal
            Layout.rightMargin: Theme.spacing.normal
            visible: !QueueState.radio && queuePane.total > 0
            AppText {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                visible: !!QueueState.origin
                text: Api.t("playing_from") + " " + (QueueState.origin?.label || "")
                color: Theme.primaryText
                font.pixelSize: Theme.font.smaller
                elide: Text.ElideRight
                StateLayer {
                    role: Accessible.Link
                    label: parent.text
                    onActivated: {
                        Nav.nowPlaying = false
                        QueueState.origin.open()
                    }
                }
            }
            TextButton {
                objectName: "queueSummary"
                kind: "text"
                text: (queuePane.current >= 0 ? (queuePane.current + 1) + "/" + queuePane.total
                    : Api.t("track_count", { count: queuePane.total })) + " · " + Api.clock(QueueState.duration)
                disabled: queuePane.current < 0
                onClicked: queuePane.rearm()
                HoverHandler { id: summaryHover }
                Tooltip { text: Api.t("jump_to_current_song"); shown: summaryHover.hovered && queuePane.current >= 0 }
            }
        }
        ScrollHeader {
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.normal
            Layout.rightMargin: Theme.spacing.normal
            edges: indicator.edges
            visible: queuePane.total > 0
            spacing: Theme.spacing.small
            IconButton {
                icon: "shuffle"
                tip: Api.t("shuffle_upcoming")
                disabled: QueueState.upcoming < 2
                onClicked: QueueState.edit({ shuffleUpcoming: {} })
            }
            IconButton {
                icon: "save"
                tip: Api.t("save_queue_as_playlist")
                disabled: !queuePane.total
                onClicked: Nav.newPlaylist(QueueState.tracks, Api.t("up_next"))
            }
            IconButton {
                icon: "clear_all"
                tip: Api.t("clear_upcoming")
                disabled: !QueueState.upcoming
                onClicked: QueueState.clear()
            }
            Item { Layout.fillWidth: true }
            Chip {
                objectName: "queueAutoplay"
                text: Api.t("mac_autoplay")
                icon: "radio"
                selected: !!Store.config.autoplayRadio
                enabled: !Store.lockFor("autoplayRadio")
                Layout.minimumWidth: 0
                Layout.preferredWidth: Math.min(implicitWidth, Math.max(40, queuePane.width - Theme.spacing.normal * 2
                    - (Store.capabilities.mixRadio ? 4 : 3) * (40 + Theme.spacing.small) - Theme.spacing.small))
                onClicked: Store.writeConfig({ autoplayRadio: !Store.config.autoplayRadio })
                HoverHandler { id: autoplayHover }
                Tooltip { text: Store.lockFor("autoplayRadio") || Api.t("autoplay_radio"); shown: autoplayHover.hovered }
            }
            IconButton {
                visible: !!Store.capabilities.mixRadio
                disabled: !queuePane.total
                icon: "radio"
                tip: Api.t("mix_from_queue")
                onClicked: Store.mixQueue()
            }
        }

        ListView {
            id: list
            objectName: "queueList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: Theme.material ? 2 : Theme.unit / 2
            bottomMargin: contentHeight > height ? Theme.spacing.large : 0
            boundsBehavior: Flickable.StopAtBounds
            activeFocusOnTab: true
            keyNavigationEnabled: true
            Accessible.role: Accessible.List
            onDraggingChanged: if (dragging) queuePane.following = false
            property Wheel wheel: Wheel {
                flick: list
                onWheel: event => { if (scrolls(event)) queuePane.following = false }
            }
            ScrollBar.vertical: ThemedScrollBar {
                id: indicator
                onPressedChanged: if (pressed) queuePane.following = false
            }
            Keys.onShortcutOverride: event => {
                if (Nav.boundary(event) || [Qt.Key_Up, Qt.Key_Down, Qt.Key_Delete, Qt.Key_Backspace, Qt.Key_Return, Qt.Key_Enter].includes(event.key))
                    event.accepted = true
            }
            Keys.onPressed: event => {
                if (Nav.boundary(event)) {
                    event.accepted = true
                    queuePane.following = false
                    Nav.jump(list, event.key === Qt.Key_End)
                    return
                }
                if (currentIndex < 0)
                    return
                const at = currentIndex + queuePane.first
                if (event.key === Qt.Key_Up || event.key === Qt.Key_Down) {
                    queuePane.following = false
                    const step = event.key === Qt.Key_Up ? -1 : 1
                    if (event.modifiers & Qt.AltModifier)
                        queuePane.move(at, at + step)
                    else
                        currentIndex = Math.max(0, Math.min(count - 1, currentIndex + step))
                } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                    queuePane.play(at)
                else if (event.key === Qt.Key_Delete || event.key === Qt.Key_Backspace)
                    QueueState.remove(at)
                else if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
                    if (currentItem)
                        Nav.menu(queuePane.options(at), currentItem, 0, currentItem.height)
                }
                else
                    return
                event.accepted = true
            }

            header: TextButton {
                visible: queuePane.sections && queuePane.current > 0
                height: visible ? implicitHeight : 0
                kind: "text"
                text: Api.t("queue_history") + " (" + Math.max(0, queuePane.current) + ")"
                icon: queuePane.historyOpen ? "arrow_up" : "arrow_down"
                onClicked: {
                    queuePane.historyOpen = !queuePane.historyOpen
                    list.positionViewAtBeginning()
                }
            }
            delegate: Column {
                id: entry
                required property var modelData
                required property int index
                readonly property int at: index + queuePane.first
                width: ListView.view.width
                AppText {
                    visible: queuePane.sections && (entry.at === queuePane.current || entry.at === queuePane.current + 1)
                    text: entry.at === queuePane.current ? Api.t("queue_now") : Api.t("queue_next_up") + " (" + QueueState.upcoming + ")"
                    color: Theme.material ? Theme.primaryText : Theme.m3onSurfaceVariant
                    font.weight: Font.DemiBold
                    padding: Theme.spacing.normal
                }
                QueueRow {
                    width: entry.width
                    track: entry.modelData
                    position: entry.at
                    keyed: list.activeFocus && list.currentIndex === entry.index
                    isFirst: entry.index === 0 || (queuePane.sections && (entry.at === queuePane.current || entry.at === queuePane.current + 1))
                    isLast: entry.index === list.count - 1 || (queuePane.sections && (entry.at === queuePane.current - 1 || entry.at === queuePane.current))
                    pane: queuePane
                }
            }
            DropArea {
                parent: list
                width: list.width
                y: Math.max(0, list.contentHeight + list.originY - list.contentY)
                height: Math.max(0, list.height - y)
                keys: ["tracks", "queue"]
                onDropped: event => {
                    event.acceptProposedAction()
                    queuePane.drop(event.source, queuePane.total)
                }
                Rectangle {
                    width: parent.width
                    height: Theme.spacing.smaller
                    visible: parent.containsDrag
                    color: Theme.primaryIndicator
                }
            }
            EmptyState {
                parent: list
                anchors.centerIn: parent
                visible: !queuePane.total && !QueueState.loading
                icon: "playlist"
                error: !!QueueState.failure
                title: Api.t(error ? "library_read_failed" : "no_more_songs")
                detail: QueueState.failure
                actionLabel: error ? Api.t("retry") : ""
                onAction: QueueState.load()
            }
        }
    }
    IconButton {
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        anchors.margins: Theme.spacing.large
        visible: !Theme.material && !queuePane.following && queuePane.current >= 0
        icon: "graphic_eq"
        kind: "filled"
        tip: Api.t("jump_to_current_song")
        onClicked: queuePane.rearm()
    }
    Rectangle {
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        anchors.margins: Theme.spacing.large
        visible: Theme.material && !queuePane.following && queuePane.current >= 0
        width: 48
        height: 48
        radius: Theme.corner(jumpFabArea.pressed ? 12 : 16)
        color: Theme.primaryContainer
        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
        StateLayer {
            id: jumpFabArea
            color: Theme.m3onPrimaryContainer
            label: Api.t("jump_to_current_song")
            onActivated: queuePane.rearm()
        }
        Icon {
            anchors.centerIn: parent
            name: "graphic_eq"
            size: 24
            color: Theme.m3onPrimaryContainer
            scale: Theme.spatial && jumpFabArea.pressed ? 0.94 : 1
            Behavior on scale {
                NumberAnimation {
                    duration: Theme.anim.fastSpatial
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.curve.fastSpatial
                }
            }
        }
        Tooltip {
            text: Api.t("jump_to_current_song")
            shown: (jumpFabArea.containsMouse || jumpFabArea.activeFocus) && !jumpFabArea.pressed
        }
    }
}
