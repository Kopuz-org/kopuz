pragma Singleton
import QtQuick
import Kopuz

// The global shortcuts Kopuz offers Hyprland through the portal.
QtObject {
    readonly property var commands: [
        "player.toggle", "player.next", "player.previous", "player.volume_up", "player.volume_down",
        "player.mute", "player.favorite", "player.shuffle", "player.repeat", "view.mini_player"
    ]
    readonly property var list: commands.map(id => Commands.get(id)).filter(command => !!command)
        .map(command => ({ id: command.id, description: command.label }))
        .concat([
            { id: "app.window", description: qsTr("Show or Hide Kopuz") },
            { id: "hyprland.lyrics", description: qsTr("Show or Hide Lyrics on the Desktop") }
        ])

    function name(id) {
        return Hyprland.shortcutApp() + ":" + id
    }

    // A line for Hyprland's Lua config, with the key left for the listener to pick.
    function bindLine(id) {
        return 'hl.bind("SUPER + …", hl.dsp.global("' + name(id) + '"))'
    }
}
