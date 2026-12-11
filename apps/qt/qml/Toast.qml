import QtQuick
import QtQuick.Layouts

/// A snackbar for the daemon's notices and failed calls: it rises in, waits, and sinks away.
Rectangle {
    id: toast
    readonly property bool error: Store.noticeLevel === "NOTICE_LEVEL_ERROR"
    property bool shown: false

    width: Math.min(560, label.implicitWidth + 64)
    height: 52
    radius: Theme.rounding.normal
    color: toast.error ? Theme.errorContainer : Theme.inverseSurface
    opacity: shown ? 1 : 0
    scale: shown ? 1 : 0.9
    visible: opacity > 0

    Behavior on opacity { NumberAnimation { duration: Theme.anim.small } }
    Behavior on scale { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

    Connections {
        target: Store
        function onNoticeSerialChanged() {
            toast.shown = true
            hide.restart()
        }
    }

    Timer {
        id: hide
        interval: 4200
        onTriggered: toast.shown = false
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 18
        anchors.rightMargin: 8
        spacing: 12
        Text {
            id: label
            Layout.fillWidth: true
            text: Store.notice
            color: toast.error ? Theme.m3onErrorContainer : Theme.inverseOnSurface
            font.pixelSize: Theme.font.normal
            elide: Text.ElideRight
        }
        IconButton {
            icon: "close"
            size: 36
            iconColor: toast.error ? Theme.m3onErrorContainer : Theme.inverseOnSurface
            onClicked: toast.shown = false
        }
    }

    MouseArea {
        anchors.fill: parent
        z: -1
        hoverEnabled: true
        onContainsMouseChanged: containsMouse ? hide.stop() : hide.restart()
    }
}
