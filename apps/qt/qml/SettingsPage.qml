import QtQuick
import QtQuick.Layouts

/// Settings: the sources to play from, going offline, and what this daemon is.
ScrollPage {
    id: page
    property var status: null

    Component.onCompleted: Api.call("GetStatus", {}, reply => page.status = reply, () => {})

    Text {
        Layout.leftMargin: Theme.spacing.extraLarge
        text: qsTr("Settings")
        color: Theme.m3onSurface
        font.pixelSize: Theme.font.display
        font.weight: Font.Bold
    }

    Section {
        title: qsTr("Sources")
        Repeater {
            model: Store.sources
            delegate: ListItem {
                required property var modelData
                Layout.fillWidth: true
                icon: modelData.active ? "check" : "library"
                highlighted: modelData.active
                title: modelData.name
                subtitle: modelData.detail || (modelData.authenticated || modelData.anonymous ? qsTr("Ready") : qsTr("Not signed in"))
                onClicked: if (!modelData.active) Store.selectSource(modelData.id)
            }
        }
    }

    Section {
        title: qsTr("Network")
        ListItem {
            Layout.fillWidth: true
            icon: "wifi_off"
            title: qsTr("Work offline")
            subtitle: Store.network.internetDown ? qsTr("The internet is down; downloaded music still plays") : qsTr("Play only what is downloaded or local")
            trailing: Switch {
                checked: Store.network.offlineMode === "OFFLINE_MODE_REQUESTED"
                onToggled: value => Api.call("SetOffline", { offline: value }, reply => Store.network = reply)
            }
        }
    }

    Section {
        title: qsTr("About")
        ListItem {
            Layout.fillWidth: true
            icon: "note"
            title: page.status && page.status.version ? qsTr("Kopuz %1").arg(page.status.version) : qsTr("Kopuz")
            subtitle: page.status ? qsTr("Daemon running for %1").arg(Api.clock(page.status.uptimeSecs * 1000)) : ""
        }
    }

    component Section: ColumnLayout {
        id: section
        property string title
        default property alias rows: card.data
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.maximumWidth: 820
        spacing: 10
        Text {
            text: section.title
            color: Theme.primary
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: card.implicitHeight + 12
            radius: Theme.rounding.large
            color: Theme.surfaceContainerLow
            ColumnLayout {
                id: card
                x: 6
                y: 6
                width: parent.width - 12
                spacing: 2
            }
        }
    }
}
