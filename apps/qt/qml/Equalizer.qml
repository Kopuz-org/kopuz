import QtQuick

Row {
    id: bars
    property color color: Theme.primaryIndicator
    spacing: Theme.material ? 2.5 : 2
    height: 14

    Repeater {
        model: 3
        Rectangle {
            required property int index
            width: Theme.material ? 3.5 : 3
            radius: width / 2
            color: bars.color
            anchors.bottom: bars.bottom
            height: Theme.spatial ? 4 : (index === 1 ? 12 : index === 0 ? 7 : 9)

            SequentialAnimation on height {
                loops: Animation.Infinite
                running: bars.visible && Theme.spatial && Desktop.showing(bars.Window.window)
                NumberAnimation {
                    to: Theme.material ? (index === 1 ? 14 : 12) : 14
                    duration: (Theme.material ? 280 : 300) + index * 90
                    easing.type: Theme.material ? Easing.BezierSpline : Easing.InOutSine
                    easing.bezierCurve: Theme.curve.emphasized
                }
                NumberAnimation {
                    to: 4 + index * 2
                    duration: (Theme.material ? 240 : 260) + index * 70
                    easing.type: Theme.material ? Easing.BezierSpline : Easing.InOutSine
                    easing.bezierCurve: Theme.curve.emphasized
                }
            }
        }
    }
}
