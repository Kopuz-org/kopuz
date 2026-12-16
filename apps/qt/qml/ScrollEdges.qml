pragma ComponentBehavior: Bound
import QtQuick

// Attach to the viewport, outside the moving content. Only the two exposed edges
// need painting, even with the software renderer.
Item {
    id: edges
    required property Flickable viewport
    required property bool horizontal
    property color surface: Theme.surface
    property real barInset: 0
    property real leadingInset: 0
    property real sideInset: 0
    readonly property string policy: {
        const session = (Desktop.hints.session || "").toLowerCase().split(":")
        if (Theme.system && session.includes("kde"))
            return "breeze"
        if (Theme.system && session.includes("gnome"))
            return "adwaita"
        return Theme.material ? "material" : "kopuz"
    }
    readonly property bool before: !!viewport && !(horizontal ? viewport.atXBeginning : viewport.atYBeginning)
    readonly property bool after: !!viewport && !(horizontal ? viewport.atXEnd : viewport.atYEnd)
    readonly property color headerTone: policy !== "material" || !before ? surface
        : surface === Theme.surface ? Theme.surfaceContainer : Theme.surfaceContainerHighest
    parent: viewport
    anchors.fill: parent
    anchors.topMargin: leadingInset + barInset
    anchors.leftMargin: sideInset
    anchors.rightMargin: sideInset
    z: 2
    enabled: false

    PaneCorners {
        radius: edges.policy === "material" ? Math.min(Theme.spacing.larger, width / 2, height / 2) : 0
        fill: edges.surface
        leading: edges.before
        trailing: edges.after
        horizontal: edges.horizontal
    }

    component Undershoot: Rectangle {
        required property bool end
        readonly property bool shadow: edges.policy === "adwaita"
        readonly property bool soften: edges.policy === "kopuz"
        readonly property real depth: soften ? Math.min(Theme.spacing.extraLarge,
            (edges.horizontal ? edges.width : edges.height) / 4) : shadow ? Theme.spacing.small : 1
        visible: (soften || shadow || edges.policy === "breeze") && (end ? edges.after : edges.before)
        width: edges.horizontal ? depth : parent.width
        height: edges.horizontal ? parent.height : depth
        x: end ? parent.width - width : 0
        y: end ? parent.height - height : 0
        rotation: end ? 180 : 0
        color: Theme.outlineVariant
        gradient: soften ? fade : shadow ? undershoot : null
        property Gradient fade: Gradient {
            orientation: edges.horizontal ? Gradient.Horizontal : Gradient.Vertical
            GradientStop { position: 0; color: edges.surface }
            GradientStop { position: 0.18; color: edges.surface }
            GradientStop { position: 1; color: Theme.alpha(edges.surface, 0) }
        }
        property Gradient undershoot: Gradient {
            orientation: edges.horizontal ? Gradient.Horizontal : Gradient.Vertical
            GradientStop { position: 0; color: Theme.alpha(Theme.scrim, 0.18) }
            GradientStop { position: 1; color: Theme.alpha(Theme.scrim, 0) }
        }
    }

    Undershoot { end: false }
    Undershoot { end: true }
}
