pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Controls.Control {
    id: header
    property ScrollEdges edges: null
    default property alias items: row.data

    padding: 0
    contentItem: RowLayout { id: row; spacing: header.spacing }
    background: Rectangle {
        color: header.edges?.before ? header.edges.headerTone : Theme.alpha(Theme.surface, 0)
        radius: Theme.rounding.normal
        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
    }
}
