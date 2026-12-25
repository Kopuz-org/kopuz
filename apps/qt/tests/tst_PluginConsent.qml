import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "PluginConsent"
    width: 900
    height: 700
    visible: true
    when: windowShown

    Component { id: plugins; SettingsPlugins { width: 900; height: 700 } }
    property var pane
    property var dialog

    function init() {
        Store.configView = { config: { uiStyle: "UI_STYLE_MATERIAL3", reduceAnimations: true } }
        pane = createTemporaryObject(plugins, test)
        dialog = findChild(pane, "pluginConsent")
        Api.waiting = []
    }

    function clickAction(plugin, action) {
        pane.catalog = { plugins: [plugin] }
        const button = findChild(pane, action + "." + plugin.id)
        tryVerify(() => button && button.visible && button.width > 0)
        waitForRendering(pane)
        mouseClick(button)
        tryCompare(dialog, "opened", true)
    }

    function confirm() {
        tryCompare(dialog, "opened", true)
        compare(Api.waiting.length, 0)
        const button = findChild(dialog.contentItem, "allowPlugin")
        mouseClick(button)
        tryCompare(dialog, "opened", false)
        compare(Api.waiting.length, 1)
        const call = Api.waiting.shift()
        compare(call.name, "InstallPlugin")
        return call.request
    }

    function test_smart_mix() {
        const plugin = { id: "smart-mix", name: "Smart Mix", network: ["$server"],
            readsLibrary: true, readsAudio: true, keepsStorage: true }
        clickAction(plugin, "installPlugin")
        const labels = findChild(dialog.contentItem, "pluginAccess").text
        verify(labels.includes(Api.t("mac_reads_your_library")))
        verify(labels.includes(Api.t("mac_reads_audio")))
        verify(labels.includes(Api.t("mac_keeps_its_own_data")))
        verify(!labels.includes("$"))
        compare(confirm(), { id: plugin.id, network: ["$server", "$library:read", "$audio:read", "$storage:own"] })
        compare(plugin.network, ["$server"])
    }

    function test_update() {
        const plugin = { id: "example", name: "Example", installedVersion: "1.0", network: ["old.test"], readsLibrary: true,
            keepsStorage: true, update: { network: ["new.test"], addedHosts: ["new.test", "$playback:control", "$folders:read"] } }
        clickAction(plugin, "updatePlugin")
        const labels = findChild(dialog.contentItem, "pluginAccess").text
        verify(labels.includes("new.test") && !labels.includes("old.test"))
        verify(labels.includes(Api.t("mac_controls_playback")) && labels.includes(Api.t("mac_reads_music_folders")))
        verify(!labels.includes(Api.t("mac_reads_your_library")))
        compare(confirm(), { id: plugin.id, network: ["new.test", "$playback:control", "$library:read", "$storage:own", "$folders:read"] })
    }

    function test_no_new_access() {
        pane.install({ id: "existing", readsLibrary: true, update: { network: ["$server"] } })
        verify(!dialog.visible)
        compare(Api.waiting.shift().request, { id: "existing", network: ["$server", "$library:read"] })
    }

    function test_local_only_cancel_then_network_only() {
        pane.install({ id: "local", name: "Local", readsAudio: true })
        tryCompare(dialog, "opened", true)
        keyClick(Qt.Key_Escape)
        tryCompare(pane, "pending", null)
        compare(Api.waiting.length, 0)
        pane.install({ id: "music", name: "Music", network: ["music.test"] })
        compare(confirm(), { id: "music", network: ["music.test"] })
    }
}
