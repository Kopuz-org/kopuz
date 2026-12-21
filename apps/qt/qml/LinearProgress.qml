import QtQuick

Item {
    id: bar
    property real value: -1
    readonly property bool indeterminate: value < 0
    Accessible.role: Accessible.ProgressBar
    Accessible.name: indeterminate ? Api.t("mac_loading") : Math.round(value * 100) + "%"
    implicitHeight: 4

    readonly property real fraction: Math.max(0, Math.min(1, bar.value))
    readonly property real gap: fraction > 0 && fraction < 1 ? 4 : 0
    Rectangle {
        visible: !bar.indeterminate && width > 0
        width: bar.fraction * Math.max(0, bar.width - bar.gap)
        height: parent.height
        radius: height / 2
        color: Theme.primaryIndicator
        Behavior on width { NumberAnimation { duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard } }
    }
    Rectangle {
        visible: !bar.indeterminate && width > 0
        x: bar.fraction * Math.max(0, bar.width - bar.gap) + bar.gap
        width: Math.max(0, bar.width - x)
        height: parent.height
        radius: height / 2
        color: Theme.secondaryContainer
    }

    Rectangle {
        visible: bar.indeterminate
        anchors.fill: parent
        radius: height / 2
        color: Theme.secondaryContainer
        clip: true
        Rectangle {
            id: sweep
            width: parent.width * 0.3
            height: parent.height
            radius: height / 2
            color: Theme.primaryIndicator
            property real offset: 0
            x: Theme.spatial ? offset : (bar.width - width) / 2
            NumberAnimation on offset {
                running: bar.indeterminate && bar.visible && Theme.spatial
                loops: Animation.Infinite
                from: -sweep.width
                to: bar.width
                duration: 1400
                easing.type: Easing.InOutCubic
            }
        }
    }
}
