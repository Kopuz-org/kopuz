import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Rectangle {
    id: bar
    property bool dragWindow: false
    implicitHeight: 48
    color: Theme.surface

    WindowDrag { visible: bar.dragWindow }

    readonly property bool sidebar: Nav.position === "left"
    readonly property var sections: Nav.visibleDestinations.filter(item => ["search", "stats", "downloads"].indexOf(item.id) < 0)
    readonly property var browse: (Store.capabilities.pages || [])
        .filter(page => !(page.label && page.label.value === "home"))

    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.rightMargin: bar.parent ? bar.width - bar.parent.width : 0
        anchors.bottom: parent.bottom
        height: 1
        color: Theme.outlineVariant
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 10
        spacing: 4

        IconButton {
            visible: bar.sidebar
            icon: "menu"
            size: 30
            tip: Nav.sidebarHidden ? qsTr("Show sidebar") : qsTr("Hide sidebar")
            onClicked: Nav.sidebarHidden = !Nav.sidebarHidden
        }
        IconButton {
            icon: "back"
            size: 30
            disabled: !Nav.canGoBack
            tip: Api.t("go_back")
            onClicked: Nav.back()
        }

        Item { Layout.preferredWidth: 6 }

        Repeater {
            model: bar.sidebar ? [] : bar.sections
            delegate: Tab {
                required property var modelData
                icon: modelData.icon
                label: modelData.label
                selected: modelData.id === "playlists" || modelData.id === "favorites"
                    ? (Nav.section === "library" && Nav.libraryTab === modelData.id)
                    : modelData.id === "library"
                    ? (Nav.section === "library" && Nav.libraryTab !== "playlists" && Nav.libraryTab !== "favorites")
                    : Nav.section === modelData.id
                onClicked: Nav.destination(modelData.id)
            }
        }
        Tab {
            id: browseTab
            visible: !bar.sidebar && bar.browse.length > 0
            icon: "explore"
            label: Api.t("browse")
            chevron: true
            selected: Nav.section.startsWith("page:")
            onClicked: Nav.menu(bar.browse.map(page => ({
                label: Api.text(page.label),
                icon: Api.glyph(page.icon, "explore"),
                checked: Nav.section === "page:" + page.id,
                action: () => Nav.goPage(page.id, Api.text(page.label))
            })), browseTab, 0, browseTab.height + 4)
        }

        Item { Layout.fillWidth: true; Layout.minimumWidth: 12 }

        Rectangle {
            id: search
            Layout.preferredWidth: 440
            Layout.minimumWidth: bar.width < 920 ? 96 : 160
            Layout.fillWidth: true
            Layout.maximumWidth: 440
            Layout.preferredHeight: 32
            radius: Theme.rounding.small
            color: field.activeFocus ? Theme.surfaceContainerHigh : Theme.surfaceContainerLow
            border.width: field.activeFocus ? 2 : 1
            border.color: field.activeFocus ? Theme.primary : Theme.outlineVariant

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 6
                spacing: 8
                Icon {
                    name: "search"
                    size: 16
                    color: Theme.m3onSurfaceVariant
                }
                TextField {
                    id: field
                    Layout.fillWidth: true
                    background: null
                    color: Theme.m3onSurface
                    placeholderText: Api.t("search_placeholder")
                    placeholderTextColor: Theme.m3onSurfaceVariant
                    selectionColor: Theme.alpha(Theme.primary, 0.4)
                    selectedTextColor: Theme.m3onSurface
                    font.pixelSize: Theme.font.normal
                    leftPadding: 0
                    rightPadding: 0
                    topPadding: 0
                    bottomPadding: 0
                    Keys.onPressed: event => { if (event.key === Qt.Key_K && (event.modifiers & Qt.ControlModifier)) { event.accepted = true; Nav.paletteRequested("") } }
                    onTextEdited: {
                        Nav.query = text
                        if (Nav.section !== "search")
                            Nav.go("search")
                    }
                    onAccepted: {
                        Nav.query = text
                        Nav.go("search")
                    }
                    Keys.onEscapePressed: {
                        text = ""
                        Nav.query = ""
                        focus = false
                    }
                }
                Rectangle {
                    visible: search.width >= 160 && !field.activeFocus && field.text.length === 0
                    implicitWidth: keys.implicitWidth + 10
                    implicitHeight: 20
                    radius: 4
                    color: "transparent"
                    border.width: 1
                    border.color: Theme.outlineVariant
                    AppText {
                        id: keys
                        anchors.centerIn: parent
                        text: Qt.platform.os === "osx" ? "⌘F" : "Ctrl F"
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                    }
                }
                IconButton {
                    tip: Api.t("clear")
                    visible: field.text.length > 0
                    icon: "close"
                    size: 24
                    onClicked: {
                        field.text = ""
                        Nav.query = ""
                    }
                }
            }

            Connections {
                target: Nav
                function onQueryChanged() {
                    if (!field.activeFocus && field.text !== Nav.query)
                        field.text = Nav.query
                }
                function onFocusSearchRequested() {
                    field.forceActiveFocus()
                    field.selectAll()
                }
            }
        }

        Item { Layout.fillWidth: true; Layout.minimumWidth: 12 }

        IconButton {
            visible: !bar.sidebar && !UiPrefs.values.hiddenNav.includes("stats")
            icon: "stats"
            size: 32
            toggle: true
            checked: Nav.section === "stats"
            tip: qsTr("Listening")
            onClicked: Nav.go("stats")
        }
        IconButton {
            visible: !bar.sidebar && !UiPrefs.values.hiddenNav.includes("downloads")
            icon: "download"
            size: 32
            toggle: true
            checked: Nav.section === "downloads"
            tip: Api.t("downloads")
            onClicked: Nav.go("downloads")
        }
        IconButton {
            id: bell
            icon: "notifications"
            size: 32
            tip: Store.unreadNotices > 0 ? qsTr("Notifications (%1 new)").arg(Store.unreadNotices) : Api.t("notifications")
            onClicked: Nav.menu(Nav.noticesMenu(), bell, 0, bell.height + 4)
            Rectangle {
                visible: Store.unreadNotices > 0
                anchors.top: parent.top
                anchors.right: parent.right
                width: 8
                height: 8
                radius: 4
                color: Theme.error
            }
        }
        SourceButton {
            visible: Store.config.showSourceToggle !== false
            compact: !railOnly
            railOnly: bar.width < 840
            Layout.leftMargin: 4
        }
        IconButton {
            icon: "settings"
            size: 32
            toggle: true
            checked: Nav.section === "settings"
            tip: Api.t("settings")
            onClicked: Nav.go("settings")
        }
    }

    component Tab: Item {
        id: tab
        property string icon
        property string label
        property bool selected: false
        property bool chevron: false
        signal clicked

        implicitWidth: row.implicitWidth + 20
        implicitHeight: 32

        Rectangle {
            anchors.fill: parent
            radius: Theme.rounding.small
            color: tab.selected ? Theme.surfaceContainerHigh : "transparent"
            StateLayer {
                id: tabArea
                radius: parent.radius
                label: tab.label
                Tooltip { text: tab.label; shown: bar.width < 960 && (tabArea.containsMouse || tabArea.activeFocus) }
                onActivated: tab.clicked()
            }
        }
        Rectangle {
            visible: tab.selected
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 1
            width: parent.width - 20
            height: 2
            radius: 1
            color: Theme.m3onSurface
        }
        RowLayout {
            id: row
            anchors.centerIn: parent
            spacing: 6
            Icon {
                name: tab.icon
                size: 16
                color: tab.selected ? Theme.m3onSurface : Theme.m3onSurfaceVariant
            }
            AppText {
                visible: bar.width >= 960
                text: tab.label
                color: tab.selected ? Theme.m3onSurface : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                font.weight: tab.selected ? Font.DemiBold : Font.Normal
            }
            Icon {
                visible: tab.chevron
                name: "expand_more"
                size: 14
                color: Theme.m3onSurfaceVariant
            }
        }
    }
}
