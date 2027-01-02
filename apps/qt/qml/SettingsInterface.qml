import QtQuick
import QtQuick.Layouts
import QtQuick.Dialogs as Native

SettingsPane {
    id: pane
    property string setupSection: ""
    readonly property var sides: [
        { value: "left", label: Api.t("interface_sheet_side_left") },
        { value: "right", label: Api.t("interface_sheet_side_right") }
    ]
    readonly property var sizes: [
        { value: "small", label: Api.t("interface_player_cover_small") },
        { value: "medium", label: Api.t("interface_player_cover_medium") },
        { value: "large", label: Api.t("interface_player_cover_large") }
    ]

    function resetInterface() {
        const changes = {}
        for (const group of Array.from(cards)) {
            if (group.resettable) Object.assign(changes, group.defaults())
        }
        UiPrefs.save(changes)
        Nav.resetPosition()
        Store.setMaterialTopBar(UiPrefs.defaults.controlsUpTop)
    }

    component Group: SettingsCard {
        id: group
        objectName: "interfaceGroup." + title
        property string section: "interface"
        readonly property bool inSection: !pane.setupSection || pane.setupSection === section
        visible: inSection
        property var extraKeys: []
        resettable: true
        function defaults() {
            const changes = {}
            const keys = Array.from(rows).filter(row => row?.preference).map(row => row.preference)
            for (const key of keys.concat(extraKeys)) changes[key] = UiPrefs.defaults[key]
            return changes
        }
        onReset: {
            UiPrefs.save(defaults())
            if (group === navigation) {
                Nav.resetPosition()
                Store.setMaterialTopBar(UiPrefs.defaults.controlsUpTop)
            }
        }
    }

    component OrderRows: Repeater {
        id: order
        required property string orderKey
        required property string hiddenKey
        delegate: SettingRow {
            required property int index
            required property var modelData
            title: modelData.label
            IconButton {
                icon: "arrow_up"
                tip: Api.t("move_up")
                disabled: UiPrefs.locked(order.orderKey) || index === 0
                onClicked: UiPrefs.move(order.orderKey, order.model, index, index - 1)
            }
            IconButton {
                icon: "arrow_down"
                tip: Api.t("move_down")
                disabled: UiPrefs.locked(order.orderKey) || index === order.count - 1
                onClicked: UiPrefs.move(order.orderKey, order.model, index, index + 1)
            }
            Switch {
                enabled: !UiPrefs.locked(order.hiddenKey)
                opacity: enabled ? 1 : 0.38
                checked: !UiPrefs.values[order.hiddenKey].includes(modelData.id)
                onToggled: value => UiPrefs.show(order.hiddenKey, modelData.id, value)
            }
        }
    }

    Group {
        title: Api.t("interface_general")
        extraKeys: ["font", "automaticFrame", "accentColor"]
        SettingRow {
            title: Api.t("qt_interface_file")
            subtitle: [UiPrefs.config.path, UiPrefs.config.error].filter(Boolean).join("\n")
            TextButton {
                objectName: "copyQtToml"
                text: Api.t("qt_copy_toml")
                kind: "tonal"
                onClicked: UiPrefs.copyToml()
            }
        }
        SettingChoice {
            title: Api.t("interface_motion")
            subtitle: disabled ? Api.t("interface_motion_overridden") : ""
            disabled: !!Store.config.reduceAnimations
            preference: "motion"
            options: [
                { value: "full", label: Api.t("interface_motion_full") },
                { value: "reduced", label: Api.t("interface_motion_reduced") },
                { value: "off", label: Api.t("interface_motion_off") }
            ]
        }
        SettingSwitch {
            title: Api.t("interface_snow")
            subtitle: Api.t("interface_snow_description")
            preference: "snow"
        }
        SettingChoice {
            title: Api.t("interface_accent")
            value: Theme.accentMode
            preference: "accent"
            options: [
                { value: "on", label: Api.t("interface_accent_on") },
                { value: "sheet", label: Api.t("interface_accent_sheet") },
                { value: "off", label: Api.t("interface_accent_off") }
            ]
        }
        SettingRow {
            title: Api.t("accent")
            preference: "accentColor"
            Rectangle {
                implicitWidth: Theme.toolbarButton
                implicitHeight: Theme.toolbarButton
                radius: Theme.rounding.small
                color: UiPrefs.values.accentColor || Theme.primary
                border.width: 1
                border.color: Theme.outline
                StateLayer {
                    label: Api.t("accent")
                    radius: parent.radius
                    onActivated: {
                        accentPicker.selectedColor = UiPrefs.values.accentColor || Theme.primary
                        accentPicker.open()
                    }
                }
            }
            TextInputField {
                id: accentInput
                objectName: "accentColorInput"
                Layout.preferredWidth: 120
                placeholder: "#RRGGBB"
                text: UiPrefs.values.accentColor
                onCommitted: value => {
                    const cleaned = value.trim()
                    if (!cleaned || /^#[0-9a-fA-F]{6}$/.test(cleaned))
                        UiPrefs.set("accentColor", cleaned)
                    text = Qt.binding(() => UiPrefs.values.accentColor)
                }
            }
            TextButton {
                visible: !!UiPrefs.values.accentColor
                kind: "text"
                text: Api.t("clear")
                onClicked: UiPrefs.set("accentColor", "")
            }
            Native.ColorDialog {
                id: accentPicker
                title: Api.t("accent")
                onAccepted: UiPrefs.set("accentColor", selectedColor.toString())
            }
        }
        SettingChoice {
            visible: Theme.accentMode === "on"
            title: Api.t("interface_ambient")
            preference: "ambient"
            options: [
                { value: "glow", label: Api.t("interface_ambient_glow") },
                { value: "full", label: Api.t("interface_ambient_full") },
                { value: "off", label: Api.t("interface_ambient_off") }
            ]
        }
        SettingChoice {
            title: Api.t("interface_scale")
            preference: "scale"
            readonly property var presets: UiPrefs.scaleSteps
            options: (presets.includes(value) ? presets : [value].concat(presets))
                .map(size => ({ value: size, label: size + "%" }))
        }
        SettingSlider {
            title: Api.t("qt_corner_radius")
            preference: "cornerRadius"
            from: -1
            to: 36
            format: value => value < 0 ? Api.t("default_theme") : value + " px"
        }
        SettingSlider {
            title: Api.t("qt_spacing")
            preference: "spacingUnit"
            to: 12
            format: value => value ? value + " px" : Api.t("default_theme")
        }
        SettingSlider {
            title: Api.t("qt_scroll_sensitivity")
            subtitle: Api.t("qt_scroll_sensitivity_description")
            preference: "scrollSensitivity"
            from: 20
            to: 300
            step: 10
            format: value => value + "%"
        }
        SettingChoice {
            title: Api.t("interface_page_width")
            preference: "pageWidth"
            options: [
                { value: "standard", label: Api.t("interface_page_width_standard") },
                { value: "wide", label: Api.t("interface_page_width_wide") },
                { value: "full", label: Api.t("interface_page_width_full") }
            ]
        }
        SettingRow {
            title: Api.t("interface_font")
            preferenceLock: "font"
            subtitle: UiPrefs.values.font && !Theme.namedFont ? Api.t("interface_font_missing", { font: UiPrefs.values.font })
                : Theme.namedFont && Store.config.customFontPath ? Api.t("interface_font_overrides_file") : ""
            TextInputField {
                Layout.preferredWidth: 200
                placeholder: Api.t("interface_font_placeholder")
                text: UiPrefs.values.font
                onCommitted: value => {
                    UiPrefs.set("font", value.trim())
                    text = Qt.binding(() => UiPrefs.values.font)
                }
            }
        }
        SettingSwitch { title: Api.t("interface_similar_artists"); preference: "similarArtists" }
        SettingSwitch { title: Api.t("show_source_toggle"); setting: "showSourceToggle"; fallback: true }
        SettingSwitch { title: Api.t("show_row_images"); setting: "showRowImages"; fallback: true }
        SettingChoice {
            title: Api.t("settings_layout")
            setting: "settingsLayout"
            options: [
                { value: "SETTINGS_LAYOUT_CD", label: Api.t("settings_layout_sidebar") },
                { value: "SETTINGS_LAYOUT_TOP_BAR", label: Api.t("settings_layout_topbar") }
            ]
        }
        SettingChoice {
            visible: !Desktop.mac
            title: Api.t("titlebar_mode")
            lockKey: "titlebarMode"
            value: Desktop.automatic ? "auto" : Store.config.titlebarMode || "TITLEBAR_MODE_CUSTOM"
            onChosen: choice => {
                UiPrefs.set("automaticFrame", choice === "auto")
                Store.setConfig("titlebarMode", choice === "auto" ? "TITLEBAR_MODE_CUSTOM" : choice)
            }
            options: [
                { value: "auto", label: Api.t("mac_follow_the_system") },
                { value: "TITLEBAR_MODE_CUSTOM", label: Api.t("titlebar_custom") },
                { value: "TITLEBAR_MODE_SYSTEM", label: Api.t("titlebar_system") },
                { value: "TITLEBAR_MODE_OFF", label: Api.t("titlebar_off") }
            ]
        }
    }

    Group {
        id: navigation
        section: "sidebar"
        title: Api.t("interface_nav")
        SettingChoice {
            visible: !Theme.sectioned
            title: Api.t("interface_nav_position")
            preferenceLock: "navPosition"
            value: Nav.preferredPosition
            options: [
                { value: "top", label: Api.t("interface_nav_position_top") },
                { value: "left", label: Api.t("interface_nav_position_left") }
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
            title: Api.t("interface_nav_start")
            preference: "start"
            options: Nav.destinations.map(item => ({ value: item.id, label: item.label }))
        }
    }

    Group {
        section: "sidebar"
        title: Api.t("interface_sidebar")
        extraKeys: ["navOrder", "hiddenNav", "railExpanded"]
        footer: Array.from(new Set(extraKeys.map(key => UiPrefs.lockFor(key)).filter(Boolean))).join("\n")
        OrderRows { model: Theme.sectioned ? [] : Nav.destinations; orderKey: "navOrder"; hiddenKey: "hiddenNav" }
        SettingChoice {
            title: Api.t("interface_panel")
            preference: "panelAlwaysVisible"
            options: [
                { value: false, label: Api.t("qt_panel_button") },
                { value: true, label: Api.t("qt_panel_always") }
            ]
        }
        SettingSwitch { title: Api.t("interface_panel_show_pins"); preference: "pins" }
        SettingSwitch { title: Api.t("interface_panel_show_playlists"); preference: "playlists" }
        SettingSwitch { title: Api.t("interface_panel_playlist_covers"); preference: "playlistCovers" }
    }

    Group {
        section: "sidebar"
        title: Api.t("interface_panel")
        SettingSwitch { visible: !UiPrefs.values.panelAlwaysVisible; title: Api.t("interface_panel_shown"); preference: "panel" }
        SettingChoice { title: Api.t("interface_panel_side"); preference: "panelSide"; options: pane.sides }
        SettingChoice {
            title: Api.t("interface_panel_width")
            preference: "panelWidth"
            readonly property var sizes: [200, 260, 320, 380]
            options: (sizes.includes(value) ? sizes : [value].concat(sizes)).map(size => ({ value: size, label: size + " px" }))
        }
        SettingRow { visible: !Store.visiblePins.length; title: Api.t("interface_panel_no_pins") }
        Repeater {
            model: Store.visiblePins
            delegate: SettingRow {
                required property int index
                required property var modelData
                title: modelData.title
                subtitle: Store.pinType(modelData.kind)
                IconButton {
                    icon: "arrow_up"
                    tip: Api.t("move_up")
                    disabled: index === 0
                    onClicked: Store.movePin(index, index - 1)
                }
                IconButton {
                    icon: "arrow_down"
                    tip: Api.t("move_down")
                    disabled: index === Store.visiblePins.length - 1
                    onClicked: Store.movePin(index, index + 1)
                }
                IconButton {
                    icon: "close"
                    tip: Api.t("unpin_from_sidebar")
                    onClicked: Store.togglePin(modelData)
                }
            }
        }
    }

    Group {
        section: "home"
        title: Api.t("home")
        extraKeys: [UiPrefs.homeOrderKey, UiPrefs.homeHiddenKey]
        footer: Array.from(new Set(extraKeys.map(key => UiPrefs.lockFor(key)).filter(Boolean))).join("\n")
        SettingRow {
            title: Api.t("qt_hero_image")
            preference: "heroImage"
            subtitle: UiPrefs.values.heroImage
            TextButton {
                visible: !!UiPrefs.values.heroImage
                text: Api.t("clear")
                kind: "text"
                onClicked: UiPrefs.set("heroImage", "")
            }
            TextButton {
                objectName: "chooseHeroImage"
                text: Api.t("choose_image")
                kind: "tonal"
                onClicked: Nav.fileRequested({ title: Api.t("qt_hero_image"),
                    nameFilters: [Api.t("qt_images") + " (*.jpg *.jpeg *.png *.webp *.avif)"],
                    done: file => UiPrefs.set("heroImage", file) })
            }
        }
        SettingSlider {
            title: Api.t("qt_hero_height")
            preference: "homeHeroHeight"
            from: UiPrefs.heroHeight(0)
            to: UiPrefs.heroHeight(Infinity)
            step: 10
            format: value => value + " px"
        }
        SettingSlider {
            title: Api.t("qt_dial_rows")
            preference: "dialRows"
            from: 1
            to: 4
        }
        SettingSwitch {
            objectName: "quickDialRandom"
            visible: !UiPrefs.catalog && ("quickDialRandom" in UiPrefs.defaults)
            title: Api.t("qt_dial") + " · " + Api.t("shuffle")
            preference: ("quickDialRandom" in UiPrefs.defaults) ? "quickDialRandom" : ""
            value: !!UiPrefs.values.quickDialRandom
        }
        SettingChoice {
            visible: !UiPrefs.catalog
            title: Api.t("listen_now")
            preference: "listenLayout"
            options: [{ value: "cards", label: Api.t("layout_cards") }, { value: "list", label: Api.t("layout_list") }]
        }
        OrderRows { model: UiPrefs.home; orderKey: UiPrefs.homeOrderKey; hiddenKey: UiPrefs.homeHiddenKey }
    }

    Group {
        section: "home"
        title: Api.t("interface_library")
        extraKeys: ["facets"]
        SettingChoice {
            title: Api.t("library_density")
            preference: "density"
            options: [
                { value: "system", label: Api.t("mac_follow_the_system") },
                { value: "comfortable", label: Api.t("library_density_comfortable") },
                { value: "compact", label: Api.t("library_density_compact") }
            ]
            onChosen: UiPrefs.clearFacetKey("density")
        }
        SettingChoice {
            title: Api.t("library_default_view")
            preference: "view"
            options: [{ value: "grid", label: Api.t("view_grid") }, { value: "table", label: Api.t("view_list") }]
            onChosen: UiPrefs.clearFacetKey("view")
        }
        SettingChoice {
            title: Api.t("library_tile_size")
            preference: "tileSize"
            options: pane.sizes
            onChosen: UiPrefs.clearFacetKey("tileSize")
        }
    }

    Group {
        title: Api.t("interface_notifications")
        extraKeys: ["mutedJobs"]
        SettingSwitch { title: Api.t("interface_notifications_errors"); preference: "errors" }
        SettingChoice {
            title: Api.t("interface_notifications_track")
            preference: "trackToast"
            options: [
                { value: "off", label: Api.t("disabled") },
                { value: "app", label: Api.t("interface_notifications_track_in_app") },
                { value: "desktop", label: Api.t("interface_notifications_track_desktop") }
            ]
        }
        SettingRow {
            title: Api.t("notifications")
            TextButton {
                kind: "tonal"
                text: Api.t("view")
                disabled: Store.notices.length === 0
                onClicked: Nav.prompt({ title: Api.t("notifications"),
                    text: Store.notices.map(entry => new Date(entry.at).toLocaleTimeString() + "  " + entry.text).join("\n\n") })
            }
        }
        Repeater {
            model: UiPrefs.jobKinds
            delegate: SettingSwitch {
                required property var modelData
                title: modelData.label
                value: !UiPrefs.values.mutedJobs.includes(modelData.id)
                onToggled: value => UiPrefs.show("mutedJobs", modelData.id, value)
            }
        }
    }
    Group {
        title: Api.t("interface_palette")
        extraKeys: ["recentActions"]
        SettingSwitch { title: Api.t("palette_history"); preference: "history" }
        SettingChoice {
            objectName: "historyLimit"
            title: Api.t("palette_recents")
            disabled: !UiPrefs.values.history
            preference: "recents"
            options: [3, 5, 10, 20].map(count => ({ value: count, label: String(count) }))
        }
        SettingSwitch { title: Api.t("palette_current_track_first"); preference: "currentTrackFirst" }
    }

    Group {
        section: "player"
        title: Api.t("interface_player")
        extraKeys: ["wheelVolumeOff"]
        SettingChoice {
            title: Api.t("player_bar_position")
            setting: "playerBarPosition"
            options: [
                { value: "PLAYER_BAR_POSITION_TOP", label: Api.t("position_top") },
                { value: "PLAYER_BAR_POSITION_BOTTOM", label: Api.t("position_bottom") }
            ]
        }
        SettingChoice {
            title: Api.t("interface_player_size")
            preference: "playerSize"
            options: [pane.sizes[0], { value: "normal", label: Api.t("ui_normal") }, pane.sizes[2]]
        }
        SettingChoice { title: Api.t("interface_player_cover"); preference: "playerCover"; options: pane.sizes }
        SettingSwitch { title: Api.t("interface_player_shuffle"); preference: "shuffle" }
        SettingSwitch { title: Api.t("interface_player_repeat"); preference: "repeat" }
        SettingSwitch { title: Api.t("interface_player_volume"); preference: "volume" }
        SettingSwitch { title: Api.t("interface_player_queue"); preference: "queue" }
        SettingSwitch { title: Api.t("interface_player_lyrics"); preference: "lyrics" }
        SettingSwitch { title: Api.t("interface_player_favorite"); preference: "favorite" }
        SettingSwitch { title: Api.t("interface_player_quality"); preference: "quality" }
        SettingSwitch { title: Api.t("interface_player_mini_frameless"); preference: "miniFrameless" }
        SettingSwitch { title: Api.t("interface_player_mini_hides_main"); preference: "miniHidesMain" }
        SettingSwitch { title: Api.t("interface_player_tray_lyrics"); preference: "trayLyrics" }
    }

    Group {
        section: "player"
        title: Api.t("interface_sheet")
        SettingSwitch { title: Api.t("fullscreen_use_player_bar"); setting: "fullscreenUsePlayerBar" }
        SettingChoice {
            title: Api.t("interface_sheet_tab")
            preference: "sheetTab"
            options: [{ value: "queue", label: Api.t("up_next") }, { value: "lyrics", label: Api.t("lyrics") }]
                .concat(Plugins.panelsFor("PANEL_PLACE_NOW_PLAYING").length ? [{ value: "panels", label: Api.t("plugins") }] : [])
        }
        SettingChoice { title: Api.t("interface_sheet_side"); preference: "sheetSide"; options: pane.sides }
        SettingChoice { title: Api.t("interface_queue_side"); preference: "queueSide"; options: pane.sides }
        SettingSlider {
            title: Api.t("qt_queue_width")
            preference: "queueWidth"
            from: 280
            to: 600
            step: 10
        }
        SettingSlider {
            title: Api.t("qt_lyrics_width")
            preference: "lyricsWidth"
            from: 280
            to: 600
            step: 10
        }
        SettingChoice {
            title: Api.t("interface_queue_style")
            preference: "queueStyle"
            options: [
                { value: "sections", label: Api.t("interface_queue_style_sections") },
                { value: "classic", label: Api.t("interface_queue_style_classic") }
            ]
        }
        SettingSlider {
            title: Api.t("interface_lyrics_size")
            preference: "lyricsSize"
            from: 80
            to: 300
            step: 10
            format: value => value + "%"
        }
        SettingChoice {
            title: Api.t("interface_sheet_backdrop")
            preference: "backdrop"
            options: [
                { value: "artwork", label: Api.t("interface_sheet_backdrop_artwork") },
                { value: "palette", label: Api.t("interface_sheet_backdrop_palette") },
                { value: "solid", label: Api.t("interface_sheet_backdrop_solid") }
            ]
        }
        SettingChoice {
            title: Api.t("interface_player_cover")
            preference: "heroSize"
            options: [{ value: "auto", label: Api.t("replay_gain_mode_auto") }].concat(pane.sizes, [
                { value: "xl", label: Api.t("interface_player_cover_extra_large") }
            ])
        }
    }

    Group {
        section: "player"
        title: Api.t("visualizer")
        SettingChoice {
            objectName: "visualizerStyle"
            title: Api.t("visualizer")
            subtitle: UiPrefs.values.motion === "off" ? Api.t("visualizer_needs_motion") : ""
            disabled: UiPrefs.values.motion === "off"
            preference: "visualizer"
            options: [
                { value: "off", label: Api.t("disabled") },
                { value: "bars", label: Api.t("visualizer_bars") },
                { value: "wave", label: Api.t("visualizer_wave") },
                { value: "mirror", label: Api.t("visualizer_mirror") },
                { value: "radial", label: Api.t("visualizer_radial") }
            ]
        }
        SettingChoice {
            visible: UiPrefs.values.visualizer !== "off"
            disabled: UiPrefs.values.motion === "off"
            title: Api.t("visualizer_place")
            preference: "visualizerPlace"
            options: [
                { value: "now_playing", label: Api.t("now_playing") },
                { value: "bar", label: Api.t("visualizer_place_bar") },
                { value: "both", label: Api.t("visualizer_place_both") }
            ]
        }
        SettingSlider {
            visible: UiPrefs.values.visualizer !== "off"
            disabled: UiPrefs.values.motion === "off"
            title: Api.t("visualizer_intensity")
            preference: "visualizerIntensity"
            from: 20
            to: 100
            step: 5
            format: value => value + "%"
        }
    }

    Group {
        visible: inSection && !Desktop.touchNavigation
        title: Api.t("keyboard_shortcuts")
        extraKeys: ["shortcuts"]
        SettingRow {
            title: Api.t("shortcuts_editor_hint")
            preferenceLock: "shortcuts"
            TextButton {
                text: Api.t("edit")
                kind: "tonal"
                onClicked: Nav.shortcutEditorRequested()
            }
        }
    }

    TextButton {
        objectName: "resetInterface"
        visible: !pane.searching && !pane.setupSection
        Layout.alignment: Qt.AlignRight
        text: Api.t("reset_section", {section:Api.t("settings_interface")})
        onClicked: Nav.prompt({title:text, text:Api.t("reset_section_confirm", {section:Api.t("settings_interface")}),
            icon:"refresh", confirm:Api.t("reset_home"), done:() => pane.resetInterface()})
    }
}
