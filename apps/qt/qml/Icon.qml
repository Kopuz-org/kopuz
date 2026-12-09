import QtQuick
import QtQuick.Shapes

/// A Material icon, drawn from its 24 unit path so it stays crisp at any size.
Item {
    id: icon
    property string name
    property color color: Theme.m3onSurface
    property real size: 24

    implicitWidth: size
    implicitHeight: size


    Item {
        width: 24
        height: 24
        transform: Scale {
            xScale: icon.width / 24
            yScale: icon.height / 24
        }

        Shape {
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            asynchronous: false

            ShapePath {
                fillColor: icon.color
                strokeWidth: -1
                strokeColor: "transparent"
                PathSvg {
                    path: Icons.paths[icon.name] || ""
                }
            }
        }
    }

    Behavior on color {
        ColorAnimation {
            duration: Theme.anim.small
        }
    }
}
