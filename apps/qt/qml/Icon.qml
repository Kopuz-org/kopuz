import QtQuick
import QtQuick.Shapes

Item {
    id: icon
    property string name
    property bool filled: true
    readonly property bool reversed: LayoutMirroring.enabled && (name === "back" || name === "chevron_left" || name === "chevron_right")
    property string svgPath: Theme.material ? (icon.filled ? (Icons.rounded[name] || Icons.paths[name] || "") : (Icons.outlined[name] || Icons.rounded[name] || Icons.paths[name] || "")) : (Icons.paths[name] || "")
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
                fillRule: ShapePath.WindingFill
                strokeWidth: -1
                strokeColor: "transparent"
                PathSvg {
                    path: icon.svgPath
                }
            }
        }
    }
}
