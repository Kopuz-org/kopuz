import QtQuick
import QtQuick.Shapes

Shape {
    id: glow
    anchors.left: parent.left
    height: parent.height
    width: height * 2
    visible: Theme.wash.a > 0
    opacity: Theme.wash.a
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
        strokeWidth: -1
        fillGradient: RadialGradient {
            centerX: glow.height / 2
            centerY: glow.height / 2
            focalX: centerX
            focalY: centerY
            centerRadius: glow.height
            GradientStop { position: 0; color: Theme.alpha(Theme.wash, 0.32) }
            GradientStop { position: 1; color: Theme.alpha(Theme.wash, 0) }
        }
        PathRectangle { width: glow.width; height: glow.height }
    }
}
