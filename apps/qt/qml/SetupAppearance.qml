pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: look
    Layout.fillWidth: true
    spacing: Theme.spacing.large
    readonly property var sides: [
        {value:"left",label:Api.t("interface_sheet_side_left")},
        {value:"right",label:Api.t("interface_sheet_side_right")}
    ]
    readonly property string styleLock: Store.lockFor("uiStyle") || UiPrefs.lockFor("customStyle")
    property int previousBlur: Store.config.coverArtBlur || 40
    function backdrop(value) {
        if (Store.config.coverArtBlur) previousBlur = Store.config.coverArtBlur
        Store.writeConfig({coverArtBackground:value !== "off", coverArtBlur:value === "blurred" ? previousBlur : 0})
    }

    function pickStyle(value) {
        if (!styleLock)
            Theme.selectStyle(value)
    }

    function baseNote(base) {
        if (base === "material") return Api.t("qt_material")
        if (base === "vaxry") return Api.t("ui_vaxry")
        return Api.t("ui_style_kopuz")
    }

    AppText {
        Layout.fillWidth: true
        visible: !!look.styleLock
        text: look.styleLock
        wrapMode: Text.Wrap
        color: Theme.m3onSurfaceVariant
    }
    GridLayout {
        id: styles
        objectName: "setupStyles"
        columns: look.width < Theme.font.normal * 38 ? 1 : Math.min(4, 3 + UiPrefs.customStyleList.length)
        enabled: !look.styleLock
        Layout.fillWidth: true
        columnSpacing: Theme.spacing.larger
        rowSpacing: Theme.spacing.small
        StyleCard {
            title: Api.t("ui_style_kopuz")
            note: Api.t("qt_classic")
            chosen: !UiPrefs.activeStyle && !Theme.material && !Theme.sectioned
            material: false
            onPicked: look.pickStyle("UI_STYLE_NORMAL")
        }
        StyleCard {
            title: Api.t("ui_vaxry")
            note: [Api.t("settings_layout_sidebar"), Api.t("library_density_compact")].join(" · ")
            chosen: !UiPrefs.activeStyle && Theme.sectioned
            sectioned: true
            onPicked: look.pickStyle("UI_STYLE_VAXRY")
        }
        StyleCard {
            title: Api.t("qt_material")
            note: Api.t("qt_expressive")
            chosen: !UiPrefs.activeStyle && Theme.material
            material: true
            onPicked: look.pickStyle("UI_STYLE_MATERIAL3")
        }
        Repeater {
            model: UiPrefs.customStyleList
            delegate: StyleCard {
                required property var modelData
                objectName: "customStyleCard." + modelData.id
                title: modelData.name || modelData.id
                note: look.baseNote(modelData.base)
                chosen: Theme.styleValue === "custom:" + modelData.id
                material: modelData.base === "material"
                sectioned: modelData.base === "vaxry"
                accentOverride: modelData.values?.accentColor || modelData.defaults?.accentColor || ""
                onPicked: look.pickStyle("custom:" + modelData.id)
            }
        }
    }
    SettingsCard {
        SettingRow {
            title: Api.t("settings_group_theme")
            setting: "theme"
            preferenceLock: Theme.source === "palette" ? "" : "themeSource"
            Dropdown {
                text: gallery.label(gallery.names.includes(Theme.themeName) ? Theme.themeName : "default")
                onClicked: gallery.open()
            }
            ThemeGallery {
                id: gallery
                onPicked: UiPrefs.set("themeSource", "palette")
            }
        }
        SettingChoice {
            visible: Theme.supportsBackdrop
            title: Api.t("cover_art_background")
            lockKey: Store.lockFor("coverArtBackground") ? "coverArtBackground" : "coverArtBlur"
            value: !Store.config.coverArtBackground ? "off" : Store.config.coverArtBlur ? "blurred" : "cover"
            options: ["off","cover","blurred"].map(key => ({value:key, label:Api.t("cover_art_background_" + key)}))
            onChosen: choice => look.backdrop(choice)
        }
    }
    SettingsCard {
        SettingChoice {
            visible: !Theme.sectioned
            title: Api.t("interface_nav_position")
            preferenceLock: "navPosition"
            value: Nav.preferredPosition
            options: [
                {value:"top",label:Api.t("interface_nav_position_top")},
                {value:"left",label:Api.t("interface_nav_position_left")}
            ]
            onChosen: value => Nav.setPosition(value)
        }
        SettingSwitch {
            visible: Nav.effectivePosition === "left"
            title: Api.t("interface_nav_controls_up_top")
            preferenceLock: "controlsUpTop"
            value: Store.materialTopBar
            onToggled: value => Store.setMaterialTopBar(value)
        }
        SettingChoice {
            title: Api.t("interface_panel")
            preference: "panelAlwaysVisible"
            options: [
                { value: false, label: Api.t("qt_panel_button") },
                { value: true, label: Api.t("qt_panel_always") }
            ]
        }
        SettingChoice {
            title: Api.t("interface_panel_side")
            preference: "panelSide"
            options: look.sides
        }
        SettingChoice {
            title: Api.t("interface_queue_side")
            preference: "queueSide"
            options: look.sides
        }
    }

    component StyleCard: Rectangle {
        id: card
        property string title
        property string note
        property bool chosen: false
        property bool material: false
        property bool sectioned: false
        property string accentOverride: ""
        signal picked

        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: styles.columns === 1 ? caption.implicitHeight + 32 : Math.max(220, caption.implicitHeight + 164)
        Layout.fillHeight: true
        opacity: look.styleLock && !chosen ? 0.55 : 1
        radius: Theme.material ? (cardArea.pressed ? Theme.corner(16) : Theme.corner(28)) : Theme.rounding.extraLarge
        color: Theme.material ? (chosen ? Theme.secondaryContainer : Theme.surfaceContainer) : Theme.surfaceContainerLow
        border.width: Theme.material ? (chosen ? 2 : 0) : (chosen ? 2 : 1)
        border.color: chosen ? Theme.primaryIndicator : Theme.outlineVariant

        Behavior on radius {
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
            id: cardArea
            radius: card.radius
            color: Theme.material && card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
            label: card.title
            onActivated: card.picked()
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 16
            spacing: 12

            Rectangle {
                Layout.fillWidth: true
                visible: styles.columns > 1
                Layout.fillHeight: true
                radius: Theme.material ? Theme.corner(16) : Theme.rounding.normal
                clip: true
                color: card.material ? "#211f26" : "#111113"

                Rectangle {
                    visible: !card.material && !card.sectioned
                    anchors.left: parent.left
                    anchors.right: parent.right
                    height: 18
                    color: "#111113"
                    Row {
                        anchors.verticalCenter: parent.verticalCenter
                        x: 10
                        spacing: 6
                        Repeater {
                            model: 4
                            Rectangle {
                                required property int index
                                width: 22
                                height: 6
                                radius: 2
                                color: index === 0 ? "#f4f4f5" : "#52525b"
                            }
                        }
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        width: parent.width * 0.32
                        height: 9
                        radius: 3
                        color: "#18181b"
                        border.width: 1
                        border.color: "#27272a"
                    }
                    Rectangle {
                        anchors.bottom: parent.bottom
                        width: parent.width
                        height: 1
                        color: "#27272a"
                    }
                }
                Column {
                    visible: card.material || card.sectioned
                    x: 10
                    y: 14
                    spacing: 6
                    Repeater {
                        model: 5
                        Rectangle {
                            required property int index
                            width: 46
                            height: 12
                            radius: 6
                            color: card.sectioned ? (index === 0 ? Theme.primary : Theme.outline) : index === 0 ? "#4a4458" : "#2b2930"
                        }
                    }
                }
                Rectangle {
                    id: pagePane
                    x: card.material || card.sectioned ? 64 : 0
                    y: card.material || card.sectioned ? 8 : 19
                    width: parent.width - x - (card.material ? 8 : 0)
                    height: parent.height - y - 34
                    radius: card.material ? 12 : 0
                    color: card.material ? "#141218" : "#111113"
                    Grid {
                        x: 12
                        y: 12
                        columns: 3
                        spacing: 8
                        Repeater {
                            model: 6
                            Rectangle {
                                required property int index
                                width: (pagePane.width - 40) / 3
                                height: 22
                                radius: card.material ? 10 : 4
                                color: card.material ? "#2b2930" : "#18181b"
                                border.width: card.material ? 0 : 1
                                border.color: "#27272a"
                            }
                        }
                    }
                }
                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width
                    height: 30
                    color: card.material ? "#211f26" : "#111113"
                    Rectangle {
                        visible: !card.material && !card.sectioned
                        width: parent.width
                        height: 1
                        color: "#27272a"
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        width: card.material ? 26 : 18
                        height: 18
                        radius: card.material ? 6 : 9
                        color: card.accentOverride || (card.material ? "#d0bcff" : "#f4f4f5")
                    }
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        x: 10
                        width: 18
                        height: 18
                        radius: card.material ? 5 : 3
                        color: card.accentOverride ? Theme.alpha(card.accentOverride, 0.5) : (card.material ? "#4f378b" : "#d9842f")
                    }
                }
            }

            RowLayout {
                id: caption
                Layout.fillWidth: true
                spacing: 10
                Rectangle {
                    implicitWidth: 20
                    implicitHeight: 20
                    radius: 10
                    color: card.chosen ? Theme.primary : "transparent"
                    border.width: card.chosen ? 0 : 2
                    border.color: Theme.outline
                    Icon {
                        anchors.centerIn: parent
                        visible: card.chosen
                        name: "check"
                        size: 14
                        color: Theme.m3onPrimary
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    AppText {
                        Layout.fillWidth: true
                        text: card.title
                        wrapMode: Text.Wrap
                        color: Theme.material && card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                        font.pixelSize: Theme.font.large
                        font.weight: Theme.weighted(Font.Bold, Theme.font.large)
                    }
                    AppText {
                        Layout.fillWidth: true
                        text: card.note
                        color: Theme.material && card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                        wrapMode: Text.Wrap
                    }
                }
            }
        }
    }
}
