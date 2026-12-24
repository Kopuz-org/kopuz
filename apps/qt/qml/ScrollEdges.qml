pragma ComponentBehavior: Bound
import QtQuick

// Attach to the viewport, outside the moving content. Only the two exposed edges
// need painting, even with the software renderer.
Item {
    id: edges
    required property Flickable viewport
    required property bool horizontal
    property bool divider: policy === "breeze" || policy === "adwaita"
    property real fadeDepth: divider ? Theme.spacing.normal : Theme.spacing.large
    property color surface: Theme.surface
    property real barInset: 0
    property real leadingInset: 0
    property real sideInset: 0
    property real endRadius: 0
    readonly property string policy: Theme.material ? "material"
        : Theme.system && Desktop.plasma ? "breeze"
        : Theme.system && Desktop.gnome ? "adwaita" : "kopuz"
    readonly property bool before: !!viewport && !(horizontal ? viewport.atXBeginning : viewport.atYBeginning)
    readonly property bool after: !!viewport && !(horizontal ? viewport.atXEnd : viewport.atYEnd)
    readonly property color headerTone: policy !== "material" || !before ? surface
        : surface === Theme.surface ? Theme.washed(Theme.surfaceContainer) : Theme.surfaceContainerHighest
    // A flat fade would show as a band over a page that is not one colour.
    readonly property bool paints: Theme.flat || surface !== Theme.surface
    parent: viewport
    anchors.fill: parent
    anchors.topMargin: leadingInset + barInset
    anchors.leftMargin: sideInset
    anchors.rightMargin: sideInset
    z: 2
    enabled: false

    PaneCorners {
        radius: edges.policy === "kopuz" ? 0
            : Math.max(0, Math.min(Theme.rounding.normal, width / 2, height / 2))
        fill: edges.surface
        leading: edges.paints && edges.before
        trailing: edges.paints && edges.after && edges.endRadius === 0
        horizontal: edges.horizontal
    }

    component Undershoot: Rectangle {
        required property bool end
        objectName: end ? "edgeEnd" : "edgeStart"
        readonly property real depth: Math.max(0, Math.min(edges.fadeDepth,
            (edges.horizontal ? edges.width : edges.height) / 4))
        visible: edges.paints && (end ? edges.after : edges.before)
        width: edges.horizontal ? depth : parent.width
        height: edges.horizontal ? parent.height : depth
        x: end ? parent.width - width : 0
        y: end ? parent.height - height : 0
        rotation: end ? 180 : 0
        topLeftRadius: end ? edges.endRadius : 0
        topRightRadius: topLeftRadius
        gradient: Gradient {
            orientation: edges.horizontal ? Gradient.Horizontal : Gradient.Vertical
            GradientStop { position: 0; color: edges.surface }
            GradientStop { position: edges.divider || edges.policy === "material" ? 0.4 : 0.25; color: edges.surface }
            GradientStop { position: 1; color: Theme.alpha(edges.surface, 0) }
        }
        Rectangle {
            visible: edges.divider
            width: edges.horizontal ? 1 : parent.width
            height: edges.horizontal ? parent.height : 1
            color: edges.policy === "adwaita" ? Theme.alpha(Theme.m3onSurface, 0.14) : Theme.outlineVariant
        }
    }

    Undershoot { end: false }
    Undershoot { end: true }
}
