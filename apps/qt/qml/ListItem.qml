import QtQuick
import QtQuick.Layouts

Item {
    id: item
    property string icon
    property string title
    property string subtitle
    property string accessibleDescription
    property bool highlighted: false
    property bool segmented: false
    property bool first: false
    property bool last: false
    property Item trailing: null
    signal clicked

    implicitHeight: Math.max(subtitle ? (Theme.material ? 72 : 68) : 56, line.implicitHeight + (Theme.material ? 20 : 16))

    Rectangle {
        id: surface
        anchors.fill: parent
        readonly property real outer: Theme.corner(16)
        readonly property real inner: Theme.corner(4)
        readonly property real selectedRadius: Theme.corner(16)
        readonly property real pressedRadius: Theme.corner(16)
        radius: !Theme.material ? Theme.rounding.normal
            : item.segmented ? inner
            : area.pressed ? pressedRadius
            : item.highlighted ? selectedRadius : outer
        topLeftRadius: !Theme.material ? radius
            : !item.segmented ? radius
            : area.pressed ? pressedRadius
            : item.highlighted ? selectedRadius
            : item.first ? outer : inner
        topRightRadius: topLeftRadius
        bottomLeftRadius: !Theme.material ? radius
            : !item.segmented ? radius
            : area.pressed ? pressedRadius
            : item.highlighted ? selectedRadius
            : item.last ? outer : inner
        bottomRightRadius: bottomLeftRadius
        color: item.highlighted ? Theme.secondaryContainer
            : Theme.material && item.segmented ? Theme.surfaceContainer : "transparent"

        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on topLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on bottomLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }

        StateLayer {
            id: area
            radius: surface.radius
            color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            label: item.title
            Accessible.description: item.accessibleDescription
            onActivated: item.clicked()
        }
    }

    RowLayout {
        id: line
        anchors.fill: parent
        anchors.leftMargin: 16
        anchors.rightMargin: 16
        spacing: 16

        Icon {
            visible: item.icon.length > 0
            name: item.icon
            size: Theme.material ? 24 : 22
            color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2
            AppText {
                Layout.fillWidth: true
                text: item.title
                color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                font.weight: Theme.weighted(Font.Normal, Theme.font.larger)
                elide: Text.ElideRight
            }
            AppText {
                Layout.fillWidth: true
                visible: item.subtitle.length > 0
                text: item.subtitle
                color: item.highlighted ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                elide: Text.ElideRight
            }
        }
        Item {
            id: end
            visible: !!item.trailing
            implicitWidth: item.trailing ? item.trailing.implicitWidth : 0
            implicitHeight: item.trailing ? item.trailing.implicitHeight : 0
        }
    }

    onTrailingChanged: if (trailing) trailing.parent = end
}
