pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes

// Rectangle.clip is rectangular. Cover only the four corners so scrolling
// content and blurred artwork need no full-size offscreen texture.
Item {
    id: corners
    anchors.fill: parent
    z: 10
    required property real radius
    property color fill: Theme.chrome
    property bool leading: true
    property bool trailing: true
    property bool horizontal: false

    Repeater {
        model: corners.radius > 0 ? 4 : 0
        delegate: Shape {
            required property int index
            visible: (corners.horizontal ? index === 0 || index === 3 : index < 2) ? corners.leading : corners.trailing
            width: corners.radius
            height: width
            x: index === 1 || index === 2 ? corners.width - width : 0
            y: index >= 2 ? corners.height - height : 0
            rotation: index * 90
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: -1
                fillColor: corners.fill
                PathLine { x: corners.radius; y: 0 }
                PathArc {
                    x: 0
                    y: corners.radius
                    radiusX: corners.radius
                    radiusY: corners.radius
                    direction: PathArc.Counterclockwise
                }
                PathLine { x: 0; y: 0 }
            }
        }
    }
}
