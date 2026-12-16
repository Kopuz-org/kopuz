import QtQuick
import QtQuick.Shapes

Item {
    id: icon
    property string name
    readonly property bool reversed: LayoutMirroring.enabled && (name === "back" || name === "chevron_left" || name === "chevron_right")
    property string svgPath: Icons.paths[name] || ""
    property color color: Theme.m3onSurface
    property real size: 24

    implicitWidth: size
    implicitHeight: size
    // Qt's software Shape renderer paints fully clipped paths outside a Flickable.
    layer.enabled: GraphicsInfo.api === GraphicsInfo.Software

    Item {
        x: icon.reversed ? icon.width : 0
        width: 24
        height: 24
        transform: Scale {
            xScale: (icon.reversed ? -1 : 1) * icon.width / 24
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
