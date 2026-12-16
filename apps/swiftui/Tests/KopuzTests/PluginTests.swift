import KopuzProto
import Testing
@testable import Kopuz

@Test @MainActor func pluginPromptRequiresAnAnswer() {
    #expect(!Plugins.canRun(with: " \t\n"))
    #expect(Plugins.canRun(with: " 0 "))
}

@Test func pluginUpdatesDistinguishAddedGrantsFromNetworkHosts() {
    let plugin = Kopuz_V1_PluginInfo.with {
        $0.network = ["existing.test"]
        $0.update.addedHosts = ["$library:read", "new.test", "$folders:read", "$audio:read", "$storage:own", "$playback:control"]
    }
    #expect(plugin.newPermissions.count == 6)
    #expect(plugin.newPermissions[1].contains("new.test"))
    #expect(!plugin.newPermissions.contains { $0.contains("$") || $0.contains("existing.test") })
}

@Test func pluginConsentCarriesExistingAndAddedGrantsOnce() {
    var plugin = Kopuz_V1_PluginInfo.with {
        $0.network = ["old.test"]
        $0.readsAudio = true
    }
    #expect(plugin.consent == ["old.test", "$audio:read"])
    plugin.update.network = ["$server", "new.test"]
    plugin.update.addedHosts = ["new.test", "$audio:read", "$folders:read"]
    #expect(plugin.consent == ["$server", "new.test", "$audio:read", "$folders:read"])
}

@Test @MainActor func pluginCommandsRequireTheAdvertisedTarget() {
    var action = PluginAction()
    action.places = [.track]
    #expect(!Plugins.applies(action))
    #expect(!Plugins.applies(action, tracks: [""]))
    #expect(Plugins.applies(action, tracks: ["a", "b"]))
    #expect(!Plugins.applies(action, tracks: ["a"], album: "album"))
    action.places = [.album, .artist]
    #expect(Plugins.applies(action, album: "album"))
    #expect(Plugins.applies(action, artist: "artist"))
    #expect(!Plugins.applies(action, tracks: ["a"]))
    action.places = [.palette]
    #expect(Plugins.applies(action))
    #expect(!Plugins.applies(action, artist: "artist"))
}
