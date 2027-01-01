pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Marketplace"
    width: 900
    height: 720
    visible: true
    when: windowShown
    Component { id: plugins; SettingsPlugins { width:test.width; height:test.height } }
    SignalSpy { id: confirm; target:Nav; signalName:"promptRequested" }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    function open(data) {
        Theme.forced = data.tag
        Store.configView = {config:{reduceAnimations:true}}
        Api.waiting = []
        confirm.clear()
        Nav.settings = "plugins"
        return createTemporaryObject(plugins,test)
    }
    function cleanup() {
        Store.configView = {config:{}}
        Theme.forced = ""
        Nav.settings = "general"
        SettingsIndex.themes = false
        UiPrefs.load([])
        Api.waiting = []
    }
    function take(name) {
        const index = Api.waiting.findIndex(call => call.name === name)
        verify(index >= 0,name)
        return Api.waiting.splice(index,1)[0]
    }
    function test_plugin_data() { return styles }
    function test_plugin(data) {
        const pane = open(data)
        take("GetPlugins").fail({message:"Try again"})
        const failure = findChild(pane,"pluginFailure")
        verify(failure.visible)
        failure.action()
        take("GetPlugins").done({plugins:[]})
        verify(!failure.visible)
        const plugin = {id:"links", name:"Links", installedVersion:"1", integration:true, origin:"PLUGIN_ORIGIN_COMMUNITY"}
        const system = Object.assign({},plugin,{id:"sys",system:true})
        const extra = {id:"albums",name:"Albums",sandboxed:true,origin:"PLUGIN_ORIGIN_COMMUNITY"}
        pane.catalog = {plugins:[plugin,system,extra]}
        verify(!pane.removable(system))
        verify(!pane.removable(Object.assign({},plugin,{origin:"PLUGIN_ORIGIN_OFFICIAL"})))
        verify(pane.onDisk({update:{}}))
        compare(pane.badges(system),["plugin_community","plugin_system","plugin_native","plugin_integration"])
        findChild(pane,"setupPlugin.links").clicked()
        compare(Nav.settings,"integrations")
        findChild(pane,"removePlugin.links").clicked()
        compare(confirm.count,1)
        verify(!Api.waiting.some(call => call.name === "UninstallPlugin"))
        confirm.signalArguments[0][0].done()
        verify(findChild(pane,"installPlugin.albums").disabled)
        take("UninstallPlugin").fail({message:"Offline"})
        verify(!pane.working)
    }
    function test_themes_data() { return styles }
    function test_themes(data) {
        const pane = open(data)
        pane.themes = true
        const gallery = findChild(pane,"communityThemes")
        const stale = take("GetCommunityThemes")
        gallery.load()
        take("GetCommunityThemes").fail({message:"Unavailable"})
        stale.done({themes:[]})
        compare(gallery.failure,"Unavailable")
        findChild(gallery,"themeStatus").action()
        const theme = {id:"birch",name:"Birch",vars:Palettes.named.default}
        take("GetCommunityThemes").done({themes:[theme]})
        findChild(gallery,"applyTheme.community-birch").clicked()
        const save = take("EditConfig")
        compare(save.request.edits[0].customThemes.put.name,"community-birch")
        compare(save.request.edits[1].theme,"community-birch")
        save.done({view:{config:{theme:"community-birch",customThemes:{"community-birch":theme}}}})
        compare(Theme.source,"palette")
        verify(findChild(gallery,"activeTheme.community-birch").visible)
        findChild(gallery,"removeTheme.community-birch").clicked()
        const deletion = take("EditConfig")
        compare(deletion.request.edits,[{customThemes:{delete:{name:"community-birch"}}},{theme:"default"}])
        deletion.done({view:{config:{theme:"default"}}})
        verify(!findChild(gallery,"activeTheme.community-birch").visible)
    }
}
