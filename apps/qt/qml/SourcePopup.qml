pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Controls.Popup {
    id: popup
    objectName: "sourcePopup"
    focus: true
    // Its own button closes it, instead of closing and reopening it.
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
    readonly property Item area: Controls.Overlay.overlay
    margins: Theme.spacing.normal + (parent?.Window.window?.shadowMargin || 0)
    x: parent && !Api.rtl ? parent.width - width : 0
    property bool above: false
    y: !parent ? 0 : above ? -height - Theme.unit : parent.height + Theme.unit
    padding: Theme.spacing.normal
    width: Math.min(Theme.minimumPageWidth * 0.65, Math.max(0, ((area?.width || 0) - 2 * margins) / Desktop.uiScale))
    height: Math.min(implicitHeight, Math.max(0, ((area?.height || 0) - 2 * margins) / Desktop.uiScale))
    scale: Desktop.uiScale
    transformOrigin: Controls.Popup.TopLeft
    readonly property var active: Store.activeSource
    readonly property bool waiting: !!active && Store.browserSource === active.id
    readonly property bool checking: !!Store.switchingTo || active?.state === "SOURCE_STATE_CHECKING"
    readonly property bool disconnected: ["SOURCE_STATE_AUTH_EXPIRED", "SOURCE_STATE_OFFLINE"].includes(active?.state)
    function show(anchor) {
        parent = anchor
        above = anchor.mapToItem(area, 0, 0).y > area.height / 2
        scroller.contentY = 0
        open()
    }
    onAboutToShow: Nav.openPopups += 1
    onClosed: Nav.openPopups = Math.max(0, Nav.openPopups - 1)
    Component.onDestruction: if (visible) Nav.openPopups = Math.max(0, Nav.openPopups - 1)
    background: Rectangle { radius: Theme.rounding.large; color: Theme.surfaceContainerHigh }
    contentItem: ColumnLayout {
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        spacing: Theme.unit
        ScrollHeader {
            Layout.fillWidth: true
            edges: indicator.edges
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurface
                text: Api.t("sources") + "  " + Store.sources.length
                font.pixelSize: Theme.font.large
                font.weight: Font.DemiBold
            }
        }
        RowLayout {
            visible: !!popup.active?.needsNetwork || popup.checking || popup.waiting
            Layout.fillWidth: true
            Layout.leftMargin: Theme.spacing.normal
            Layout.rightMargin: Theme.spacing.normal
            Loading { visible: popup.waiting; size: Theme.spacing.large }
            AppText {
                Layout.fillWidth: true
                text: Api.t(popup.waiting ? "waiting_for_browser" : popup.checking ? "connecting"
                    : popup.disconnected ? "disconnected" : "connected")
                color: popup.disconnected ? Theme.error : Theme.m3onSurfaceVariant
                wrapMode: Text.Wrap
            }
            TextButton {
                objectName: "sourceLogin"
                text: Api.t("login")
                kind: "tonal"
                visible: popup.disconnected && !popup.checking && !popup.waiting && Store.canSignIn(popup.active)
                onClicked: {
                    popup.close()
                    Store.signIn(popup.active)
                }
            }
        }
        AppText {
            Layout.fillWidth: true
            visible: !Store.sources.length
            color: Theme.m3onSurfaceVariant
            text: Api.t("no_saved_servers")
        }
        Flickable {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: Math.min(rows.implicitHeight, (popup.area?.height || 0) * 0.48)
            contentHeight: rows.implicitHeight
            visible: !!Store.sources.length
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: scroller; inPopup: true }
            Controls.ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surfaceContainerHigh }
            ColumnLayout {
                id: rows
                width: parent.width
                spacing: Theme.unit
                Repeater {
                    model: popup.visible ? Store.sources : []
                    delegate: Item {
                        id: row
                        required property var modelData
                        readonly property bool down: !!Store.network.internetDown && !modelData.worksOffline && !modelData.active
                        Layout.fillWidth: true
                        implicitHeight: Math.max(Theme.toolbarButton, line.implicitHeight + 2 * Theme.spacing.small)
                        opacity: down ? 0.62 : 1
                        StateLayer {
                            id: area
                            objectName: "select." + row.modelData.id
                            radius: Theme.rounding.normal
                            label: row.modelData.name
                            Accessible.checked: !!row.modelData.active
                            onActivated: {
                                popup.close()
                                Store.selectSource(row.modelData.id)
                            }
                            onActiveFocusChanged: if (activeFocus) {
                                const y = row.mapToItem(scroller.contentItem, 0, 0).y
                                scroller.contentY = Math.max(y + row.height - scroller.height, Math.min(scroller.contentY, y))
                            }
                            Tooltip { text: Api.t("error_network_down"); shown: row.down && (area.containsMouse || area.activeFocus) }
                        }
                        RowLayout {
                            id: line
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.margins: Theme.spacing.normal
                            spacing: Theme.spacing.normal
                            ServiceIcon { source: row.modelData.service?.icon || null; size: Theme.spacing.large; color: Theme.primaryIndicator }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: Theme.unit / 2
                                AppText {
                                    Layout.fillWidth: true
                                    text: row.modelData.name
                                    color: Theme.m3onSurface
                                    font.weight: row.modelData.active ? Font.DemiBold : Font.Normal
                                    elide: Text.ElideRight
                                }
                                AppText {
                                    Layout.fillWidth: true
                                    text: Api.text(row.modelData.service?.name).toLocaleUpperCase()
                                    color: Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.small
                                    elide: Text.ElideRight
                                }
                            }
                            Icon {
                                visible: !!row.modelData.active || row.down
                                name: row.down ? "wifi_off" : "check"
                                size: Theme.spacing.large
                                color: row.down ? Theme.m3onSurfaceVariant : Theme.primaryIndicator
                            }
                        }
                    }
                }
            }
        }
        ListItem {
            Layout.fillWidth: true
            objectName: "offlineMode"
            icon: "wifi_off"
            title: Api.t("offline_mode")
            highlighted: Store.offline
            trailing: Icon { name: "check"; visible: Store.offline; color: Theme.m3onSecondaryContainer }
            onClicked: { popup.close(); Store.toggleOffline() }
        }
        ListItem {
            Layout.fillWidth: true
            objectName: "manageSources"
            icon: "tune"
            title: Api.t("manage_sources")
            onClicked: {
                popup.close()
                Nav.settings = "sources"
                Nav.go("settings")
            }
        }
    }
}
