import QtQuick
import Kopuz

// Listed only while Hyprland is running: everything here talks to its IPC.
SettingsPane {
    SettingsCard {
        title: Api.t("qt_hypr")
        footer: Api.t("qt_ipc")

        SettingSwitch {
            title: Api.t("qt_rounding")
            readonly property bool overridden: Theme.material || UiPrefs.values.cornerRadius >= 0
            subtitle: overridden ? Api.t("qt_corner_radius") : Api.t("qt_radius", { radius: Hyprland.rounding })
            disabled: overridden
            preference: "hyprRounding"
        }
        SettingSwitch {
            title: Api.t("qt_accent")
            subtitle: Hyprland.accent
                ? Api.t("qt_border", { color: Hyprland.accent })
                : Api.t("qt_no_border")
            preference: "hyprAccent"
            disabled: !Hyprland.accent
        }
    }

    SettingsCard {
        title: Api.t("qt_lyrics")
        footer: Api.t("qt_overlay")

        SettingSwitch {
            title: Api.t("qt_synced")
            subtitle: Api.t("qt_workspaces")
            preference: "hyprLyrics"
        }
        SettingChoice {
            title: Api.t("mac_position")
            preference: "hyprLyricsEdge"
            disabled: !UiPrefs.values.hyprLyrics
            options: [
                { value: "bottom", label: Api.t("position_bottom") },
                { value: "top", label: Api.t("position_top") }
            ]
        }
    }

    SettingsCard {
        title: Api.t("qt_shortcuts")
        footer: Api.t("qt_bind")

        SettingSwitch {
            title: Api.t("qt_enable")
            subtitle: Api.t("qt_list")
            preference: "hyprShortcuts"
        }
        Repeater {
            model: UiPrefs.values.hyprShortcuts ? HyprlandShortcuts.list : []
            delegate: SettingRow {
                required property var modelData
                title: modelData.description
                subtitle: HyprlandShortcuts.name(modelData.id)
                TextButton {
                    text: Api.t("copy")
                    kind: "text"
                    onClicked: Nav.copy(HyprlandShortcuts.bindLine(modelData.id), Api.t("qt_copied"))
                }
            }
        }
        SettingRow {
            visible: UiPrefs.values.hyprShortcuts
            title: Api.t("search_filter_all")
            TextButton {
                text: Api.t("qt_copy_all")
                kind: "tonal"
                onClicked: Nav.copy(HyprlandShortcuts.list.map(entry => HyprlandShortcuts.bindLine(entry.id)).join("\n"),
                    Api.t("qt_copied"))
            }
        }
    }

    SettingsCard {
        id: colors
        readonly property string dir: Hyprland.colorsDir()
        title: Api.t("qt_colors")
        footer: UiPrefs.values.hyprExport
            ? Api.t("qt_write", { path: colors.dir })
            : ""

        SettingSwitch {
            title: Api.t("qt_share")
            subtitle: Api.t("qt_export")
            preference: "hyprExport"
        }
        SettingRow {
            visible: UiPrefs.values.hyprExport
            title: Api.t("qt_hyprland")
            subtitle: 'local kopuz = dofile("' + colors.dir + '/hyprland.lua")'
            TextButton {
                text: Api.t("copy")
                kind: "text"
                onClicked: Nav.copy('local kopuz = dofile("' + colors.dir + '/hyprland.lua")', Api.t("qt_copied"))
            }
        }
        SettingRow {
            visible: UiPrefs.values.hyprExport
            title: Api.t("qt_hyprlock")
            subtitle: "source = " + colors.dir + "/hyprland.conf"
            TextButton {
                text: Api.t("copy")
                kind: "text"
                onClicked: Nav.copy("source = " + colors.dir + "/hyprland.conf", Api.t("qt_copied"))
            }
        }
        SettingRow {
            visible: UiPrefs.values.hyprExport
            title: Api.t("qt_waybar")
            subtitle: '@import "' + colors.dir + '/colors.css";'
            TextButton {
                text: Api.t("copy")
                kind: "text"
                onClicked: Nav.copy('@import "' + colors.dir + '/colors.css";', Api.t("qt_copied"))
            }
        }
    }
}
