import QtQuick
import QtQuick.Shapes

Item {
    id: icon
    property string name
    property string svgPath: Icons.paths[name] || ""
    property color color: Theme.m3onSurface
    property real size: 24

    implicitWidth: size
    implicitHeight: size
    // Qt's software Shape renderer paints fully clipped paths outside a Flickable.
    layer.enabled: GraphicsInfo.api === GraphicsInfo.Software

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
                    path: icon.svgPath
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
