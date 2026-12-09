import QtQuick
import QtQuick.Layouts

/// The active source at the head of the drawer: its initial in a tertiary container with a state
/// dot, its name and state beside it. Clicking opens the other sources to switch to.
Item {
    id: source
    implicitHeight: 64

    readonly property var active: Store.activeSource
    readonly property string stateName: active && active.state ? active.state : ""
    readonly property color stateColor: {
        if (stateName === "SOURCE_STATE_ONLINE") return "#7fd37f"
        if (stateName === "SOURCE_STATE_CHECKING") return "#e6c84f"
        if (stateName === "SOURCE_STATE_AUTH_EXPIRED") return "#f0a050"
        if (stateName === "SOURCE_STATE_OFFLINE") return Theme.error
        return Theme.outline
    }

    Rectangle {
        id: card
        anchors.fill: parent
        radius: area.pressed ? Theme.rounding.normal : Theme.rounding.large
        color: menu.visible ? Theme.surfaceContainerHighest : "transparent"
        Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }

        StateLayer {
            id: area
            radius: card.radius
            onClicked: menu.visible ? menu.close() : menu.open()
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 12
        spacing: 12

        Rectangle {
            Layout.preferredWidth: 44
            Layout.preferredHeight: 44
            radius: area.pressed ? 10 : 14
            color: Theme.tertiaryContainer
            Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
            Text {
                anchors.centerIn: parent
                text: source.active ? source.active.name.charAt(0).toUpperCase() : "?"
                color: Theme.m3onTertiaryContainer
                font.pixelSize: 20
                font.weight: Font.Bold
            }
            Rectangle {
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: -3
                width: 14
                height: 14
                radius: 7
                color: source.stateColor
                border.width: 3
                border.color: Theme.surfaceContainer
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0
            Text {
                Layout.fillWidth: true
                text: source.active ? source.active.name : qsTr("No source")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.larger
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                text: source.stateName === "SOURCE_STATE_OFFLINE" ? qsTr("Offline")
                    : source.stateName === "SOURCE_STATE_AUTH_EXPIRED" ? qsTr("Sign in again")
                    : source.stateName === "SOURCE_STATE_CHECKING" ? qsTr("Checking")
                    : qsTr("Switch source")
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                elide: Text.ElideRight
            }
        }

        Icon {
            name: "unfold"
            size: 20
            color: Theme.m3onSurfaceVariant
        }
    }

    Menu {
        id: menu
        x: 0
        y: source.height + 6
        width: source.width
        entries: Store.sources.map(item => ({ label: item.name, checked: item.active, action: () => Store.selectSource(item.id) }))
    }
}
