import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Rectangle {
    color: Theme.chrome
    id: rail
    clip: true
    property bool onRight: false
    LayoutMirroring.enabled: Api.rtl
    LayoutMirroring.childrenInherit: true
    readonly property bool compactHeight: height > 0 && height < 420
    readonly property bool iconsOnly: compactHeight || (scroller.height > 0 && scroller.height < 52 * Math.max(1, strip.count))
    readonly property bool expanded: UiPrefs.values.railExpanded
    readonly property real minimumExpandedWidth: 24 + 44 + 4 + Theme.unit + history.implicitWidth
    FontMetrics {
        id: metrics
        font.family: Theme.interfaceFont
        font.pixelSize: Theme.font.smaller
        font.weight: Font.Medium
        font.letterSpacing: Theme.tracking(Theme.font.smaller, Font.Medium)
    }
    readonly property int compactWidth: {
        const inset = Math.max(12, metrics.font.pixelSize)
        return Math.min(UiPrefs.defaults.panelWidth, Math.max(96,
            ...strip.model.map(item => Math.ceil(metrics.advanceWidth(item.label)) + 2 * inset),
            Nav.hasBar ? 0 : Math.ceil(metrics.advanceWidth(Api.t("settings"))) + 2 * inset))
    }
    implicitWidth: expanded ? Math.max(UiPrefs.defaults.panelWidth, UiPrefs.values.panelWidth) : iconsOnly ? 96 : compactWidth
    implicitHeight: railLayout.implicitHeight + Theme.spacing.normal * 2
    property real slideOffset: 0
    onExpandedChanged: {
        if (Theme.spatial) {
            slideOffset = (expanded ? -1 : 1) * (onRight ? -18 : 18)
            slideAnim.restart()
        } else {
            slideAnim.stop()
            slideOffset = 0
        }
    }
    NumberAnimation {
        id: slideAnim
        target: rail
        property: "slideOffset"
        to: 0
        duration: Theme.anim.fastSpatial
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.curve.emphasizedDecel
    }

    readonly property var browse: Nav.sourcePages
        .map(page => ({ id: "page:" + page.id, icon: Api.glyph(page.icon, "explore"), label: Api.text(page.label), page: page }))

    ColumnLayout {
        id: railLayout
        anchors.fill: parent
        anchors.leftMargin: rail.expanded ? 12 : 6
        anchors.rightMargin: rail.expanded ? 12 : 6
        anchors.topMargin: rail.compactHeight ? 6 : Nav.hasBar ? 10 : 12
        anchors.bottomMargin: rail.compactHeight ? 6 : 12
        spacing: 2
        transform: Translate { x: rail.slideOffset }

        RowLayout {
            visible: !Nav.hasBar
            Layout.fillWidth: rail.expanded
            Layout.alignment: rail.expanded ? Qt.AlignLeft : Qt.AlignHCenter
            spacing: Theme.unit
            IconButton {
                disabled: UiPrefs.locked("railExpanded")
                objectName: visible ? "toggleRail" : ""
                Layout.alignment: rail.expanded ? Qt.AlignLeft : Qt.AlignHCenter
                Layout.leftMargin: rail.expanded ? 4 : 0
                icon: rail.expanded ? "menu_open" : "menu"
                tip: rail.expanded ? Api.t("qt_collapse") : Api.t("qt_expand")
                size: rail.compactHeight && !rail.expanded ? 36 : 44
                onClicked: UiPrefs.set("railExpanded", !rail.expanded)
            }
            Item { Layout.fillWidth: true; visible: rail.expanded }
            HistoryControls {
                id: history
                visible: rail.expanded
            }
        }
        SearchTrigger {
            visible: !Nav.hasBar
            Layout.fillWidth: rail.expanded
            Layout.preferredWidth: rail.expanded ? implicitWidth : (rail.compactHeight ? 36 : implicitHeight)
            Layout.preferredHeight: !rail.expanded && rail.compactHeight ? 36 : implicitHeight
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: rail.compactHeight ? 0 : 4
            Layout.bottomMargin: rail.compactHeight ? 0 : 4
        }
        Flickable {
            id: scroller
            Controls.ScrollBar.vertical: ThemedScrollBar {
                surface: rail.color
                policy: rail.expanded ? Controls.ScrollBar.AsNeeded : Controls.ScrollBar.AlwaysOff
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 44
            Layout.topMargin: 0
            property Wheel wheel: Wheel { flick: scroller }
            clip: true
            implicitHeight: more.implicitHeight
            contentHeight: more.implicitHeight
            bottomMargin: contentHeight > height ? Theme.spacing.normal : 0
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: more
                width: scroller.width
                spacing: 2

                RovingStrip {
                    id: strip
                    objectName: "railDestinations"
                    width: more.width
                    vertical: true
                    viewport: scroller
                    model: Nav.visibleDestinations.filter(item => item.id !== "search")
                    delegate: DrawerItem {
                        required property var modelData
                        objectName: "nav." + modelData.id
                        width: strip.width
                        icon: modelData.icon
                        label: modelData.label
                        hint: Commands.tip("nav." + modelData.id, label)
                        selected: Nav.selected(modelData.id)
                        roving: true
                        onClicked: Nav.destination(modelData.id)
                    }
                }
                Column {
                    visible: rail.expanded && rail.browse.length > 0
                    width: more.width
                    spacing: 2
                    Item {
                        width: parent.width
                        height: 34
                        AppText {
                            anchors.left: parent.left
                            anchors.leftMargin: Theme.navInset
                            anchors.bottom: parent.bottom
                            anchors.bottomMargin: 6
                            text: Api.t("browse")
                            color: Theme.m3onSurfaceVariant
                            font.pixelSize: Theme.font.smaller
                            font.weight: Theme.weighted(Font.DemiBold, Theme.font.smaller)
                        }
                    }
                    Repeater {
                        model: rail.browse
                        delegate: DrawerItem {
                            required property var modelData
                            width: more.width
                            small: true
                            icon: modelData.icon || ""
                            label: modelData.label || ""
                            selected: Nav.section === modelData.id
                            onClicked: modelData.page ? Nav.goPage(modelData.page.id, modelData.label) : Nav.go(modelData.id)
                        }
                    }
                }
                Item {
                    id: inlineFooterSlot
                    visible: rail.compactHeight && !Nav.hasBar
                    width: more.width
                    height: visible ? footer.implicitHeight : 0
                }
            }
            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: Theme.spacing.extraLarge
                visible: scroller.contentY + scroller.height < scroller.contentHeight - 1
                z: 2
                gradient: Gradient {
                    GradientStop { position: 0; color: "transparent" }
                    GradientStop { position: 1; color: rail.color }
                }
            }
        }

        Item {
            id: pinnedFooterSlot
            visible: !rail.compactHeight && !Nav.hasBar
            Layout.fillWidth: true
            Layout.preferredHeight: visible ? footer.implicitHeight : 0
        }
        PanelToggle { Layout.alignment: Qt.AlignHCenter }
    }

    // On short rails the source and settings scroll with destinations, leaving
    // the playlist toggle reachable directly above the list.
    ColumnLayout {
        id: footer
        parent: rail.compactHeight ? inlineFooterSlot : pinnedFooterSlot
        visible: !Nav.hasBar
        width: parent ? parent.width : 0
        spacing: 2
        Rectangle {
            visible: rail.expanded
            Layout.fillWidth: true
            Layout.topMargin: 4
            Layout.bottomMargin: 4
            implicitHeight: 1
            color: Theme.alpha(Theme.outlineVariant, 0.5)
        }
        OfflineChip {
            visible: Store.offline
            compact: !rail.expanded
            Layout.alignment: Qt.AlignHCenter
        }
        StatusCluster {
            compact: !rail.expanded
            Layout.alignment: Qt.AlignHCenter
        }
        SourceButton {
            objectName: "railSource"
            visible: Store.config.showSourceToggle !== false
            railOnly: !rail.expanded
            Layout.alignment: Qt.AlignHCenter
            Layout.fillWidth: rail.expanded
            Layout.preferredWidth: rail.expanded ? implicitWidth : (rail.compactHeight ? 36 : implicitWidth)
            Layout.preferredHeight: !rail.expanded && rail.compactHeight ? 36 : implicitHeight
            Layout.topMargin: rail.compactHeight ? 0 : 2
            Layout.bottomMargin: rail.compactHeight ? 0 : 2
        }
        DrawerItem {
            Layout.fillWidth: true
            Layout.preferredHeight: !rail.expanded && rail.compactHeight ? 38 : implicitHeight
            icon: "settings"
            label: Api.t("settings")
            hint: Commands.tip("app.settings", label)
            selected: Nav.section === "settings"
            onClicked: Nav.go("settings")
        }
    }

    component DrawerItem: Item {
        id: item
        property alias focusTarget: target
        property bool roving: false
        property string hint: label
        property string icon
        property string label
        property bool selected: false
        property bool small: false
        signal clicked
        signal menu(real x, real y)
        onMenu: (x,y) => Nav.menu(Nav.customizeMenu(), item, x, y)

        readonly property bool stacked: !rail.expanded && !small
        implicitHeight: !stacked ? (small ? 44 : Theme.navRowHeight) : rail.iconsOnly ? 44 : 64

        Column {
            anchors.centerIn: parent
            visible: item.stacked
            spacing: 4
            Item {
                width: 56
                height: 32
                anchors.horizontalCenter: parent.horizontalCenter
                Rectangle {
                    anchors.centerIn: parent
                    width: item.selected ? 56 : 24
                    height: 32
                    radius: 16
                    color: Theme.secondaryContainer
                    opacity: item.selected ? 1 : 0
                    Behavior on width {
                        NumberAnimation {
                            duration: Theme.anim.fastSpatial
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastSpatial
                        }
                    }
                    Behavior on opacity {
                        NumberAnimation {
                            duration: Theme.anim.fastEffects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.fastEffects
                        }
                    }
                    Behavior on color {
                        ColorAnimation {
                            duration: Theme.anim.effects
                            easing.type: Easing.BezierSpline
                            easing.bezierCurve: Theme.curve.effects
                        }
                    }
                }
                Icon {
                    anchors.centerIn: parent
                    name: item.icon
                    filled: item.selected
                    size: 24
                    color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                }
            }
            AppText {
                id: caption
                objectName: "railLabel"
                visible: !rail.iconsOnly
                width: item.width - 2
                text: item.label
                color: item.selected ? Theme.readable(Theme.secondary, rail.color) : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.smaller
                font.weight: Font.Medium
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
            }
        }

        Rectangle {
            anchors.fill: parent
            radius: height / 2
            color: "transparent"
            Rectangle {
                visible: !item.stacked
                anchors.centerIn: parent
                width: item.selected ? parent.width : Math.round(parent.width * 0.72)
                height: parent.height
                radius: height / 2
                color: Theme.secondaryContainer
                opacity: item.selected ? 1 : 0
                Behavior on width {
                    NumberAnimation {
                        duration: Theme.anim.fastSpatial
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastSpatial
                    }
                }
                Behavior on opacity {
                    NumberAnimation {
                        duration: Theme.anim.fastEffects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.fastEffects
                    }
                }
                Behavior on color {
                    ColorAnimation {
                        duration: Theme.anim.effects
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.curve.effects
                    }
                }
            }
            StateLayer {
                id: target
                focusable: !item.roving
                role: focusable ? Accessible.Button : Accessible.PageTab
                radius: parent.radius
                color: Theme.m3onSecondaryContainer
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                label: item.label
                Tooltip { text: item.hint; shown: item.stacked && (rail.iconsOnly || caption.truncated) && (target.containsMouse || target.activeFocus) }
                onActivated: item.clicked()
                onMenuRequested: (x, y) => item.menu(x, y)
            }
        }

        RowLayout {
            visible: !item.stacked
            anchors.fill: parent
            anchors.leftMargin: Theme.navInset
            anchors.rightMargin: Theme.navInset
            spacing: 8
            Icon {
                name: item.icon
                filled: item.selected
                size: item.small && !Theme.material ? 20 : Theme.navIcon
                color: item.selected ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
            }
            AppText {
                Layout.fillWidth: true
                text: item.label
                color: item.selected ? Theme.readable(Theme.secondary, Theme.secondaryContainer) : Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                font.weight: Font.Medium
                elide: Text.ElideRight
            }
        }
    }
}
