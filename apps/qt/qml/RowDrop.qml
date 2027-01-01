import QtQuick

DropArea {
    id: area
    property var accepts: null
    property bool after: false
    signal placed(var payload, bool after)
    anchors.fill: parent
    onEntered: event => {
        event.accepted = !!event.source && (!accepts || accepts(event.source))
        after = event.y >= height / 2
    }
    onPositionChanged: event => after = event.y >= height / 2
    onDropped: event => {
        if (!event.source || (accepts && !accepts(event.source)))
            return
        event.acceptProposedAction()
        placed(event.source, event.y >= height / 2)
    }
    Rectangle {
        width: area.width
        height: Theme.spacing.smaller
        y: area.after ? area.height - height : 0
        radius: height / 2
        color: Theme.primaryIndicator
        visible: area.containsDrag
    }
}
