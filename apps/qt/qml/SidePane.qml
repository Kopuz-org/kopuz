pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

PaneSlot {
    id: side
    required property string kind
    required property real available
    required property real otherWidth
    readonly property bool lyrics: kind === "lyrics"
    property bool onLeft: UiPrefs.values.queueSide === "left"
    readonly property string preference: lyrics ? "lyricsWidth" : "queueWidth"
    property Item floatingLayer: null
    readonly property bool standalone: !!floatingLayer
    readonly property real gutter: standalone ? 0 : Theme.paneGap
    readonly property real reserve: Nav.paired && Nav.canPair ? (lyrics ? 300 + gutter : otherWidth) + Theme.minimumPageWidth : 400
    readonly property real limit: Math.max(280, Math.min(600, available - reserve - gutter))
    readonly property real desired: drag.pressed ? drag.preview : UiPrefs.values[preference]
    readonly property real paneWidth: standalone ? Math.min(desired, available - Theme.spacing.extraLarge) : Math.min(limit, desired)
    open: Nav.paneOpen(kind)
    resizing: drag.pressed || standalone
    span: paneWidth + gutter
    Layout.maximumWidth: standalone ? 0 : Infinity
    Layout.preferredWidth: standalone ? 0 : extent

    PaneSurface {
        id: surface
        parent: side.floatingLayer ?? side
        floating: side.standalone
        visible: side.standalone ? side.open : side.visible
        z: side.standalone ? 5 : 0
        width: side.paneWidth
        anchors.left: side.onLeft ? parent.left : undefined
        anchors.right: side.onLeft ? undefined : parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        objectName: "dockSurface." + side.kind
        property real slide: 0
        transform: Translate { x: surface.slide }
        NumberAnimation {
            id: enter
            target: surface
            property: "slide"
            to: 0
            duration: Theme.anim.fastSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.emphasizedDecel
        }
        Connections {
            target: side
            function onOpenChanged() {
                if (side.open && Theme.spatial && !drag.pressed) {
                    surface.slide = side.onLeft ? -side.paneWidth : side.paneWidth
                    enter.restart()
                } else {
                    enter.stop()
                    surface.slide = 0
                }
            }
        }
        MouseArea {
            anchors.fill: parent
            enabled: side.standalone
            onWheel: event => event.accepted = true
        }
        Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Escape
        Keys.onEscapePressed: if (side.open) Nav.togglePane(side.kind)
        PlayerPanel {
            anchors.fill: parent
            kind: side.kind
            cornerRadius: side.standalone ? surface.radius : 0
            onChosen: tab => Nav.openDock(tab)
        }
    }

    MouseArea {
        id: drag
        enabled: !UiPrefs.locked(side.preference)
        objectName: "resize." + side.kind
        anchors.left: side.onLeft ? undefined : parent.left
        anchors.right: side.onLeft ? parent.right : undefined
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: side.gutter
        hoverEnabled: true
        cursorShape: Qt.SplitHCursor
        property real start
        property real preview
        property bool dragged: false
        onPressed: mouse => {
            dragged = false
            preview = side.width - width
            start = preview - mapToItem(side.parent, mouse.x, 0).x * (side.onLeft ? 1 : -1)
        }
        onPositionChanged: mouse => {
            if (pressed) {
                dragged = true
                preview = Math.max(280, Math.min(side.limit, start + mapToItem(side.parent, mouse.x, 0).x * (side.onLeft ? 1 : -1)))
            }
        }
        onReleased: if (dragged) UiPrefs.set(side.preference, Math.round(preview))
        onDoubleClicked: {
            dragged = false
            UiPrefs.set(side.preference, UiPrefs.defaults[side.preference])
        }

        Rectangle {
            visible: !side.standalone && (drag.containsMouse || drag.pressed)
            anchors.centerIn: parent
            width: drag.containsMouse || drag.pressed ? 6 : 4
            height: drag.pressed ? 64 : drag.containsMouse ? 48 : 36
            radius: width / 2
            color: drag.containsMouse || drag.pressed ? Theme.primaryIndicator : Theme.outlineVariant
            Behavior on height { NumberAnimation { duration: Theme.anim.small } }
        }
    }
}
