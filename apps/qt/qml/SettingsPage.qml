import QtQuick
import QtQuick.Layouts

/// Settings: the categories down the side as a list of pills, the chosen one's cards beside them.
Item {
    id: page
    property string category: Nav.settings
    onCategoryChanged: Nav.settings = category

    readonly property var categories: [
        { id: "general", icon: "settings", label: qsTr("General"), page: "SettingsGeneral.qml" },
        { id: "playback", icon: "play", label: qsTr("Playback"), page: "SettingsPlayback.qml" },
        { id: "sound", icon: "tune", label: qsTr("Sound"), page: "SettingsSound.qml" },
        { id: "lyrics", icon: "lyrics", label: qsTr("Lyrics"), page: "SettingsLyrics.qml" },
        { id: "sources", icon: "library", label: qsTr("Sources"), page: "SettingsSources.qml" },
        { id: "account", icon: "person", label: qsTr("Account"), page: "SettingsAccount.qml" },
        { id: "integrations", icon: "link", label: qsTr("Integrations"), page: "SettingsIntegrations.qml" },
        { id: "plugins", icon: "extension", label: qsTr("Plugins"), page: "SettingsPlugins.qml" },
        { id: "advanced", icon: "build", label: qsTr("Advanced"), page: "SettingsAdvanced.qml" }
    ]

    RowLayout {
        anchors.fill: parent
        spacing: 0

        ColumnLayout {
            Layout.preferredWidth: 232
            Layout.maximumWidth: 232
            Layout.fillWidth: false
            Layout.fillHeight: true
            Layout.leftMargin: 16
            Layout.topMargin: Theme.spacing.extraLarge
            spacing: 2

            Text {
                Layout.leftMargin: 12
                Layout.bottomMargin: 18
                text: qsTr("Settings")
                color: Theme.m3onSurface
                font.pixelSize: Theme.font.headline
                font.weight: Font.Bold
            }

            Repeater {
                model: page.categories
                delegate: Item {
                    id: entry
                    required property var modelData
                    readonly property bool selected: page.category === modelData.id
                    Layout.fillWidth: true
                    implicitHeight: 48

                    Rectangle {
                        anchors.fill: parent
                        radius: height / 2
                        color: entry.selected ? Theme.secondaryContainer : "transparent"
                        Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                        StateLayer {
                            radius: parent.radius
                            color: entry.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            onClicked: page.category = entry.modelData.id
                        }
                    }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 16
                        spacing: 12
                        Icon {
                            name: entry.modelData.icon
                            size: 20
                            color: entry.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                        }
                        Text {
                            Layout.fillWidth: true
                            text: entry.modelData.label
                            color: entry.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: 14
                            font.weight: entry.selected ? Font.Bold : Font.Medium
                        }
                    }
                }
            }

            Item { Layout.fillHeight: true }
        }

        Loader {
            id: pane
            Layout.fillWidth: true
            Layout.fillHeight: true
            source: (page.categories.find(item => item.id === page.category) || page.categories[0]).page
            onLoaded: fade.restart()
            NumberAnimation { id: fade; target: pane; property: "opacity"; from: 0; to: 1; duration: Theme.anim.normal; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.standard }
        }
    }
}
