pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

AnchoredPopup {
    id: popup
    objectName: "sourcePopup"
    padding: Theme.spacing.normal
    wanted: Theme.minimumPageWidth * 0.65
    onAboutToShow: scroller.contentY = 0
    readonly property var active: Store.activeSource
    readonly property bool waiting: !!active && Store.browserSource === active.id
    readonly property bool checking: !!Store.switchingTo || active?.state === "SOURCE_STATE_CHECKING"
    readonly property bool disconnected: ["SOURCE_STATE_AUTH_EXPIRED", "SOURCE_STATE_OFFLINE"].includes(active?.state)
    contentItem: ColumnLayout {
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        spacing: Theme.material ? Theme.spacing.small : Theme.unit
        ScrollHeader {
            Layout.fillWidth: true
            edges: indicator.edges
            AppText {
                Layout.fillWidth: true
                color: Theme.m3onSurface
                text: Api.t("sources") + "  " + Store.sources.length
                font.pixelSize: Theme.font.large
                font.weight: Theme.weighted(Font.DemiBold, Theme.font.large)
            }
        }
        Rectangle {
            visible: !!popup.active?.needsNetwork || popup.checking || popup.waiting
            Layout.fillWidth: true
            implicitHeight: statusRow.implicitHeight + (Theme.material ? 16 : 0)
            radius: Theme.material ? Theme.corner(12) : 0
            color: Theme.material ? (popup.disconnected ? Theme.errorContainer : Theme.surfaceContainer) : "transparent"
            RowLayout {
                id: statusRow
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                anchors.leftMargin: Theme.spacing.normal
                anchors.rightMargin: Theme.spacing.normal
                Loading { visible: popup.waiting; size: Theme.spacing.large }
                AppText {
                    Layout.fillWidth: true
                    text: Api.t(popup.waiting ? "waiting_for_browser" : popup.checking ? "connecting"
                        : popup.disconnected ? "disconnected" : "connected")
                    color: popup.disconnected ? (Theme.material ? Theme.m3onErrorContainer : Theme.error) : Theme.m3onSurfaceVariant
                    font.weight: Theme.material ? Font.Medium : Font.Normal
                    wrapMode: Text.Wrap
                }
                TextButton {
                    objectName: "sourceLogin"
                    text: Api.t("login")
                    kind: Theme.material && popup.disconnected ? "filled" : "tonal"
                    filledColor: popup.disconnected ? Theme.error : Theme.primary
                    visible: popup.disconnected && !popup.checking && !popup.waiting && Store.canSignIn(popup.active)
                    onClicked: {
                        popup.close()
                        Store.signIn(popup.active)
                    }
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
                spacing: Theme.material ? 2 : Theme.unit
                Repeater {
                    model: popup.visible ? Store.sources : []
                    delegate: Item {
                        id: row
                        required property var modelData
                        required property int index
                        readonly property bool isFirst: index === 0
                        readonly property bool isLast: index === Store.sources.length - 1
                        readonly property bool isActive: !!modelData.active
                        readonly property bool down: !!Store.network.internetDown && !modelData.worksOffline && !modelData.active
                        Layout.fillWidth: true
                        implicitHeight: Math.max(Theme.toolbarButton, line.implicitHeight + 2 * Theme.spacing.small)
                        opacity: down ? 0.62 : 1

                        Rectangle {
                            id: surface
                            anchors.fill: parent
                            readonly property real outer: Theme.corner(16)
                            readonly property real inner: Theme.corner(4)
                            readonly property real selectedRadius: Theme.corner(20)
                            readonly property real pressedRadius: Theme.corner(12)
                            radius: Theme.material ? inner : Theme.rounding.normal
                            topLeftRadius: !Theme.material ? radius : area.pressed ? pressedRadius : row.isActive ? selectedRadius : row.isFirst ? outer : inner
                            topRightRadius: topLeftRadius
                            bottomLeftRadius: !Theme.material ? radius : area.pressed ? pressedRadius : row.isActive ? selectedRadius : row.isLast ? outer : inner
                            bottomRightRadius: bottomLeftRadius
                            color: Theme.material
                                ? (row.isActive ? Theme.secondaryContainer : Theme.surfaceContainer)
                                : "transparent"

                            Behavior on topLeftRadius {
                                NumberAnimation {
                                    duration: Theme.anim.fastSpatial
                                    easing.type: Easing.BezierSpline
                                    easing.bezierCurve: Theme.curve.fastSpatial
                                }
                            }
                            Behavior on bottomLeftRadius {
                                NumberAnimation {
                                    duration: Theme.anim.fastSpatial
                                    easing.type: Easing.BezierSpline
                                    easing.bezierCurve: Theme.curve.fastSpatial
                                }
                            }
                            Behavior on color {
                                ColorAnimation {
                                    duration: Theme.anim.effects
                                    easing.type: Easing.BezierSpline
                                    easing.bezierCurve: Theme.curve.effects
                                }
                            }

                            StateLayer {
                                id: area
                                objectName: "select." + row.modelData.id
                                radius: surface.radius
                                color: row.isActive && Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                                label: row.modelData.name
                                Accessible.checked: row.isActive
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
                        }
                        RowLayout {
                            id: line
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.margins: Theme.spacing.normal
                            spacing: Theme.spacing.normal
                            ServiceIcon {
                                source: row.modelData.service?.icon || null
                                size: Theme.spacing.large
                                color: row.isActive && Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryIndicator
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: Theme.unit / 2
                                AppText {
                                    Layout.fillWidth: true
                                    text: row.modelData.name
                                    color: row.isActive && Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                                    font.weight: Theme.weighted(row.isActive ? Font.DemiBold : Font.Normal, Theme.font.normal)
                                    elide: Text.ElideRight
                                }
                                AppText {
                                    Layout.fillWidth: true
                                    text: Api.text(row.modelData.service?.name).toLocaleUpperCase()
                                    color: row.isActive && Theme.material ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                                    font.pixelSize: Theme.font.small
                                    elide: Text.ElideRight
                                }
                            }
                            Icon {
                                visible: row.isActive || row.down
                                name: row.down ? "wifi_off" : "check"
                                size: Theme.spacing.large
                                color: row.down ? Theme.m3onSurfaceVariant : (row.isActive && Theme.material ? Theme.m3onSecondaryContainer : Theme.primaryIndicator)
                            }
                        }
                    }
                }
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.material ? 2 : Theme.unit
            ListItem {
                Layout.fillWidth: true
                objectName: "offlineMode"
                segmented: true
                first: true
                last: false
                icon: "wifi_off"
                title: Api.t("offline_mode")
                highlighted: Store.offline
                trailing: Icon { name: "check"; visible: Store.offline; color: Theme.m3onSecondaryContainer }
                onClicked: { popup.close(); Store.toggleOffline() }
            }
            ListItem {
                Layout.fillWidth: true
                objectName: "manageSources"
                segmented: true
                first: false
                last: true
                icon: "tune"
                title: Api.t("manage_sources")
                onClicked: {
                    popup.close()
                    SettingsIndex.open("sources")
                }
            }
        }
    }
}
