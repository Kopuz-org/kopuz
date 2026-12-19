import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts

Item {
    id: bar
    property bool dragWindow: false
    implicitHeight: 64

    MouseArea {
        anchors.fill: parent
        visible: bar.dragWindow
        onPressed: {
            if (bar.Window.window)
                bar.Window.window.startSystemMove()
        }
        onDoubleClicked: {
            if (bar.Window.window)
                bar.Window.window.toggleMaximized()
        }
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: 20
        anchors.rightMargin: 20
        spacing: 4

        IconButton {
            objectName: "toggleRail"
            icon: "menu"
            tip: UiPrefs.values.railExpanded ? qsTr("Collapse navigation") : qsTr("Expand navigation")
            onClicked: UiPrefs.set("railExpanded", !UiPrefs.values.railExpanded)
        }
        IconButton {
            icon: "back"
            disabled: !Nav.canGoBack
            tip: Api.t("go_back")
            onClicked: Nav.back()
        }
        IconButton {
            icon: "chevron_right"
            disabled: !Nav.canGoForward
            tip: Api.t("go_forward")
            onClicked: Nav.forward()
        }

        Item { Layout.fillWidth: true }

        Rectangle {
            Layout.fillWidth: true
            Layout.maximumWidth: 640
            Layout.preferredWidth: 520
            Layout.minimumWidth: 0
            Layout.preferredHeight: 48
            radius: 24
            color: field.activeFocus ? Theme.surfaceContainerHighest : Theme.surfaceContainerHigh
            Behavior on color { ColorAnimation { duration: Theme.anim.small } }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.IBeamCursor
                onClicked: field.forceActiveFocus()
            }

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 18
                anchors.rightMargin: 8
                spacing: 12

                Icon {
                    name: "search"
                    size: 22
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
                    font.pixelSize: Theme.font.normal + 1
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
                IconButton {
                    visible: field.text.length > 0
                    icon: "close"
                    size: 36
                    tip: Api.t("clear")
                    onClicked: {
                        field.text = ""
                        Nav.query = ""
                    }
                }
                Rectangle {
                    visible: field.text.length === 0
                    implicitWidth: hint.implicitWidth + 16
                    implicitHeight: 28
                    radius: 14
                    color: hintArea.containsMouse ? Theme.secondaryContainer : Theme.surfaceContainerHighest
                    AppText {
                        id: hint
                        anchors.centerIn: parent
                        text: Qt.platform.os === "osx" ? "⌘K" : "Ctrl K"
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.small
                        font.weight: Font.DemiBold
                    }
                    MouseArea {
                        id: hintArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Nav.paletteRequested("")
                    }
                }
            }
        }

        Item { Layout.fillWidth: true }

        // Three buttons on each side keep the search field centered.
        IconButton {
            icon: "lyrics"
            toggle: true
            checked: Nav.paneOpen("lyrics")
            disabled: !Store.track && !Nav.paneOpen("lyrics")
            tip: qsTr("Show Lyrics")
            onClicked: Nav.togglePane("lyrics")
        }
        IconButton {
            icon: "queue"
            toggle: true
            checked: Nav.paneOpen("queue")
            tip: qsTr("Show Queue")
            onClicked: Nav.togglePane("queue")
        }
        IconButton {
            id: bell
            icon: "notifications"
            size: 40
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
    }

    Connections {
        target: Nav
        enabled: bar.visible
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
