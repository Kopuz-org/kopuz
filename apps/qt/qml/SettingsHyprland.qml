import QtQuick
import Kopuz
import QtQuick.Layouts

// Listed only while Hyprland is running: everything here talks to its IPC.
SettingsPane {
    SettingsCard {
        title: qsTr("Only available on Hyprland")
        footer: qsTr("These options are only available on Hyprland. Kopuz found it running and talks to it over its IPC socket; on any other desktop this section is hidden and none of this runs.")

        SettingSwitch {
            title: qsTr("Match Hyprland's corner rounding")
            subtitle: qsTr("Round corners like your windows, %1 px in your Hyprland config. Follows the config when Hyprland reloads it.").arg(Hyprland.rounding)
            preference: "hyprRounding"
        }
        SettingSwitch {
            title: qsTr("Use Hyprland's border color as the accent")
            subtitle: Hyprland.accent
                ? qsTr("Take the accent from the first color of general:col.active_border, %1 now. Replaces the cover's accent.").arg(Hyprland.accent)
                : qsTr("Your general:col.active_border has no color Kopuz can read.")
            preference: "hyprAccent"
            disabled: !Hyprland.accent
        }
    }

    SettingsCard {
        title: qsTr("Lyrics on the desktop")
        footer: qsTr("Hyprland floats and pins the line through a window rule Kopuz adds while it is shown, and adds again when Hyprland reloads its config. Clicks go through to what's underneath.")

        SettingSwitch {
            title: qsTr("Show synced lyrics over the desktop")
            subtitle: qsTr("The line being sung, on every workspace, while a song with synced lyrics plays.")
            preference: "hyprLyrics"
        }
        SettingChoice {
            title: qsTr("Position")
            preference: "hyprLyricsEdge"
            disabled: !UiPrefs.values.hyprLyrics
            options: [
                { value: "bottom", label: qsTr("Bottom of the screen") },
                { value: "top", label: qsTr("Top of the screen") }
            ]
        }
    }

    SettingsCard {
        title: qsTr("Global shortcuts")
        footer: qsTr("Kopuz offers these to Hyprland through the desktop portal; they do nothing until you bind a key to them in your Hyprland config. Copy a line and pick the key.")

        SettingSwitch {
            title: qsTr("Offer global shortcuts")
            subtitle: qsTr("Listed by hyprctl globalshortcuts while Kopuz runs.")
            preference: "hyprShortcuts"
        }
        Repeater {
            model: UiPrefs.values.hyprShortcuts ? HyprlandShortcuts.list : []
            delegate: SettingRow {
                required property var modelData
                title: modelData.description
                subtitle: HyprlandShortcuts.name(modelData.id)
                TextButton {
                    text: qsTr("Copy bind")
                    kind: "text"
                    onClicked: Nav.copy(HyprlandShortcuts.bindLine(modelData.id), qsTr("Copied the line for hyprland.lua"))
                }
            }
        }
        SettingRow {
            visible: UiPrefs.values.hyprShortcuts
            title: qsTr("All of them")
            TextButton {
                text: qsTr("Copy all binds")
                kind: "tonal"
                onClicked: Nav.copy(HyprlandShortcuts.list.map(entry => HyprlandShortcuts.bindLine(entry.id)).join("\n"),
                    qsTr("Copied the lines for hyprland.lua"))
            }
        }
    }

    SettingsCard {
        id: colors
        readonly property string dir: Hyprland.colorsDir()
        title: qsTr("Colors for your setup")
        footer: UiPrefs.values.hyprExport
            ? qsTr("Written to %1 whenever Kopuz's colors change: colors.json, colors.css for Waybar, hyprland.conf for Hyprlock and hyprland.lua for Hyprland.").arg(colors.dir)
            : ""

        SettingSwitch {
            title: qsTr("Share Kopuz's colors")
            subtitle: qsTr("The colors Kopuz is using, including the ones taken from the playing cover, as files your bar, lock screen and Hyprland config can read.")
            preference: "hyprExport"
        }
        SettingRow {
            visible: UiPrefs.values.hyprExport
            title: qsTr("Hyprland")
            subtitle: 'local kopuz = dofile("' + colors.dir + '/hyprland.lua")'
            TextButton {
                text: qsTr("Copy")
                kind: "text"
                onClicked: Nav.copy('local kopuz = dofile("' + colors.dir + '/hyprland.lua")', qsTr("Copied"))
            }
        }
        SettingRow {
            visible: UiPrefs.values.hyprExport
            title: qsTr("Hyprlock")
            subtitle: "source = " + colors.dir + "/hyprland.conf"
            TextButton {
                text: qsTr("Copy")
                kind: "text"
                onClicked: Nav.copy("source = " + colors.dir + "/hyprland.conf", qsTr("Copied"))
            }
        }
        SettingRow {
            visible: UiPrefs.values.hyprExport
            title: qsTr("Waybar")
            subtitle: '@import "' + colors.dir + '/colors.css";'
            TextButton {
                text: qsTr("Copy")
                kind: "text"
                onClicked: Nav.copy('@import "' + colors.dir + '/colors.css";', qsTr("Copied"))
            }
        }
    }
}
