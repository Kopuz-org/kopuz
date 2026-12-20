import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Guide"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: guide; Setup { anchors.fill: parent } }
    Component { id: dialog; AddSourceDialog {} }
    readonly property var local: ({id:"local",authenticated:true,permanent:true,service:{id:"files"},
        capabilities:{scanFolders:true},state:"SOURCE_STATE_ONLINE",worksOffline:true,
        settings:[{key:"directories",value:'["/Records"]',kind:{tag:"FIELD_KIND_TAG_DIRECTORIES"}}]})
    readonly property var service: ({id:"files",name:{value:"Library"},fields:local.settings})
    readonly property var remote: ({id:"new",name:"Studio",authenticated:true,state:"SOURCE_STATE_CHECKING",capabilities:{sync:true}})
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    function init() {
        Store.sources = [local]
        Store.activeSource = local
        Store.capabilities = local.capabilities
        Store.configView = {config:{coverArtDarkening:60,reduceAnimations:true}}
        Store.network = {}
        UiPrefs.saved = UiPrefs.defaults
        Api.waiting = []
    }
    function last(name) {
        const call = Api.waiting.filter(row => row.name === name).pop()
        verify(!!call, name)
        return call
    }
    function test_library_data() { return styles }
    function test_library(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(guide,test)
        pane.forward()
        verify(!pane.connection.canPass)
        last("GetTracks").done({total:1})
        verify(pane.connection.canPass)
        Store.activeSource = Object.assign({},local,{settings:[]})
        verify(!pane.connection.canPass)
        Store.activeSource = local
        last("GetTracks").done({total:1})
        last("GetServices").fail({message:"Offline"})
        compare(pane.draft.error,"Offline")
        pane.draft.begin()
        last("GetServices").done({services:[service]})
        const hit = findChild(pane,"service.files")
        verify(!!hit)
        tryCompare(hit,"activeFocus",true)
        hit.activated()
        compare(pane.step,2)
        compare(pane.draft.answers.directories,'["/Records"]')
        pane.draft.answers = {directories:'["/Albums"]'}
        pane.forward()
        last("CheckSourceDraft").done({})
        last("ProbeSourceDraft").done({folders:{folders:[{exists:true,readable:true,audioFiles:3}]}})
        verify(pane.connection.busy)
        last("GetJobs").done({})
        const save = last("SetSourceSettings")
        compare(save.request.values[0].value,'["/Albums"]')
        save.done(local)
        compare(pane.step,3)
        last("GetJobs").done({})
        compare(last("StartJob").request.kind,"JOB_KIND_SCAN")
        last("StartJob").done({jobId:"x"})
        last("GetJobs").done({jobs:[{id:"x",kind:"JOB_KIND_SCAN",state:"JOB_STATE_FAILED"}]})
        last("GetTracks").done({total:0})
        last("GetAlbums").done({})
        verify(!pane.connection.outcome.ok)
        pane.connection.beginFill(true)
        last("GetJobs").done({})
        last("StartJob").done({jobId:"y"})
        last("GetJobs").done({jobs:[{id:"y",kind:"JOB_KIND_SCAN",state:"JOB_STATE_FINISHED"}]})
        last("GetTracks").done({total:3})
        last("GetAlbums").done({total:1})
        compare(pane.connection.outcome,{ok:true,tracks:3,albums:1})
        pane.forward()
        pane.back()
        compare(pane.step,3)
        pane.back()
        const undo = last("SetSourceSettings")
        compare(undo.request.values[0].value,'["/Records"]')
        undo.done(local)
        verify(!Api.waiting.some(row => row.name === "DeleteSource"))
        compare(pane.step,2)
        compare(pane.draft.answers.directories,'["/Albums"]')
    }
    function test_connection_data() { return styles }
    function test_connection(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(guide,test,{step:2})
        const music = pane.connection
        music.save({service:"server"})
        last("GetJobs").done({jobs:[{id:"old"}]})
        last("UpsertSource").done(remote)
        compare(last("SelectSource").request.id,"new")
        last("SelectSource").done(remote)
        music.delay.triggered()
        verify(music.slow)
        last("ValidateSource").done({state:"SOURCE_STATE_OFFLINE"})
        compare(music.blocker,"offline")
        Store.network = {internetDown:true}
        compare(music.blocker,"network")
        Store.network = {}
        Store.activeSource = Object.assign({},remote,{authenticated:false,state:"SOURCE_STATE_AUTH_EXPIRED"})
        compare(music.blocker,"expired")
        Store.activeSource = Object.assign({},remote,{authenticated:false,state:"SOURCE_STATE_ONLINE"})
        compare(music.blocker,"login")
        compare(pane.step,2)
        Store.activeSource = Object.assign({},remote,{state:"SOURCE_STATE_ONLINE"})
        compare(pane.step,3)
        last("GetJobs").done({jobs:[
            {id:"old",state:"JOB_STATE_FAILED",kind:"JOB_KIND_LIBRARY_SYNC"},
            {id:"a",state:"JOB_STATE_RUNNING",kind:"JOB_KIND_LIBRARY_SYNC",current:1,total:2},
            {id:"b",state:"JOB_STATE_RUNNING",kind:"JOB_KIND_PLAYLIST_SYNC",current:2,total:8}]})
        compare(music.progress,0.375)
        music.inspect(false)
        const stale = last("GetJobs")
        pane.back()
        compare(last("SelectSource").request.id,"local")
        last("SelectSource").done(local)
        compare(last("DeleteSource").request.id,"new")
        last("DeleteSource").done({})
        stale.done({jobs:[]})
        compare(pane.step,2)
        verify(!music.added && !music.filling && !music.outcome)
    }
    function openSection(pane, key) {
        const tab = findChild(pane, "setupSection." + key)
        verify(tab && tab.visible, key)
        tab.clicked()
        compare(pane.section, key)
        const details = findChild(pane, "setupDetails")
        compare(details.visible, !!key)
        if (key) {
            verify(!!details.item)
            tryVerify(() => details.item.height > 100 && details.item.contentHeight > 0)
        }
        return details.item
    }
    function test_sourcePlugins_data() { return styles }
    function test_sourcePlugins(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(guide, test, {step:1})
        last("GetServices").done({services:[]})
        verify(!Api.waiting.some(row => row.name === "GetPlugins"))
        const market = openSection(pane, "plugins")
        const source = {id:"local", name:"Local", services:["files"], sandboxed:true,
            origin:"PLUGIN_ORIGIN_COMMUNITY"}
        last("GetPlugins").done({plugins:[source, {id:"links", name:"Links", integration:true}]})
        verify(!findChild(market, "installPlugin.links"))
        findChild(market, "installPlugin.local").clicked()
        last("InstallPlugin").done({})
        const refreshed = last("GetServices")
        last("GetPlugins").done({plugins:[Object.assign({}, source, {installedVersion:"1"})]})
        const configure = findChild(market, "setupPlugin.local")
        verify(configure.visible)
        configure.clicked()
        compare(pane.step, 1)
        refreshed.done({services:[service]})
        tryCompare(pane, "step", 2)
        compare(pane.draft.service.id, service.id)
        compare(pane.section, "")
    }
    function test_servicePlugins_data() { return styles }
    function test_servicePlugins(data) {
        Theme.forced = data.tag
        SettingsIndex.themes = true
        const previous = Nav.settings
        try {
            const pane = createTemporaryObject(guide, test, {step:6})
            const stale = last("GetIntegrations")
            verify(!Api.waiting.some(row => row.name === "GetPlugins"))
            const market = openSection(pane, "plugins")
            verify(!market.themes && !findChild(market, "marketSegments").visible)
            verify(!Api.waiting.some(row => row.name === "GetCommunityThemes"))
            const plugin = {id:"links", name:"Links", integration:true, network:["music.test"],
                readsLibrary:true, sandboxed:true, origin:"PLUGIN_ORIGIN_COMMUNITY"}
            last("GetPlugins").done({plugins:[plugin]})
            const install = findChild(market, "installPlugin.links")
            install.clicked()
            const dialog = findChild(market, "pluginConsent")
            tryCompare(dialog, "opened", true)
            verify(!Api.waiting.some(row => row.name === "InstallPlugin"))
            findChild(dialog.contentItem, "allowPlugin").clicked()
            const call = last("InstallPlugin")
            compare(call.request.network, ["music.test", "$library:read"])
            call.done({})
            const refreshed = last("GetIntegrations")
            verify(refreshed !== stale)
            last("GetPlugins").done({plugins:[Object.assign({}, plugin, {installedVersion:"1"})]})
            findChild(market, "setupPlugin.links").clicked()
            compare(pane.section, "")
            refreshed.done({integrations:[{id:"plugin:links", name:{value:"Links"}}]})
            stale.done({integrations:[]})
            const card = findChild(pane, "integration.plugin:links")
            tryCompare(card, "collapsed", false)
            compare(Nav.settings, previous)
            verify(SettingsIndex.themes)
            pane.forward()
            compare(pane.step, 7)
        } finally {
            SettingsIndex.themes = false
        }
    }
    function test_pluginRefreshKeepsDraft() {
        const pane = createTemporaryObject(guide, test, {step:6})
        const integration = {id:"history", name:{value:"History"}}
        last("GetIntegrations").done({integrations:[integration]})
        findChild(pane, "integration.history").stage("enabled", "true")
        const market = openSection(pane, "plugins")
        last("GetPlugins").done({plugins:[]})
        Plugins.catalogChanged()
        last("GetIntegrations").done({integrations:[{id:"plugin:new"}, integration]})
        openSection(pane, "")
        const card = findChild(pane, "integration.history")
        compare(card.answers.enabled, "true")
        verify(card.dirty && !card.collapsed)
    }
    function test_skipMarketplace() {
        const pane = createTemporaryObject(guide, test, {step:6})
        const market = openSection(pane, "plugins")
        last("GetPlugins").fail({message:"Offline"})
        verify(findChild(market, "pluginFailure").visible)
        pane.forward()
        compare(pane.step, 7)
        verify(!Api.waiting.some(row => row.name === "InstallPlugin"))
    }
    function test_customization_data() { return styles }
    function test_customization(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(guide, test, {step:4})
        const theme = openSection(pane, "theme")
        verify(findChild(theme, "themeSource").visible)
        verify(!findChild(theme, "settingsLanguage").visible)
        verify(!Api.waiting.some(row => row.name === "GetOfflineCacheStatus"))
        const general = openSection(pane, "interface")
        verify(findChild(general, "copyQtToml").visible)
        verify(!findChild(general, "resetInterface").visible)
        general.contentY = 200
        const sidebar = openSection(pane, "sidebar")
        compare(sidebar.contentY, sidebar.originY)
        verify(findChild(sidebar, "interfaceGroup.interface_sidebar").visible)
        verify(!findChild(sidebar, "interfaceGroup.home").visible)
        const home = findChild(openSection(pane, "home"), "interfaceGroup.home")
        verify(home.visible)
        const height = Array.from(home.rows).find(row => row.preference === "homeHeroHeight")
        height.commit(420)
        compare(last("SetFrontendPrefs").request.entries[0].key, "ui.homeHeroHeight")
        verify(findChild(openSection(pane, "player"), "interfaceGroup.interface_player").visible)
        pane.forward()
        compare(pane.step, 5)
        compare(pane.section, "")
        verify(!Api.waiting.some(row => row.name === "GetOutputDevices"))
        verify(findChild(openSection(pane, "library"), "syncInterval").visible)
        last("GetOfflineCacheStatus").done({})
        openSection(pane, "playback")
        last("GetOutputDevices").done({devices:[]})
        verify(openSection(pane, "sound").matches("equalizer", "sound").length > 0)
        verify(openSection(pane, "lyrics").matches("prefer_local_lyrics", "lyrics").length > 0)
        pane.back()
        compare(pane.step, 4)
        compare(pane.section, "")
        compare(UiPrefs.values.homeHeroHeight, 420)
        openSection(pane, "interface")
        openSection(pane, "")
        compare(findChild(pane, "setupDetails").item, null)
    }
    function test_managedSetup() {
        Store.configView = {config:{uiStyle:"UI_STYLE_NORMAL"}, locks:[
            {key:"SETTING_KEY_UI_STYLE", managedFile:"settings.toml"}]}
        Daemon.customization = JSON.stringify({values:{dialRows:3}, locks:{dialRows:"qt.toml"}})
        try {
            const pane = createTemporaryObject(guide, test, {step:4})
            verify(!findChild(pane, "setupStyles").enabled)
            const home = findChild(openSection(pane, "home"), "interfaceGroup.home")
            const dial = Array.from(home.rows).find(row => row.preference === "dialRows")
            verify(dial.inactive && dial.lock.includes("qt.toml"))
            home.reset()
            compare(dial.value, 3)
            verify(!last("SetFrontendPrefs").request.entries.some(entry => entry.key === "ui.dialRows"))
        } finally {
            Daemon.customization = ""
        }
    }
    function test_rerun_data() { return styles }
    function test_rerun(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(guide,test)
        pane.forward()
        last("GetTracks").done({total:12})
        pane.forward()
        compare(pane.step,4)
        verify(!Api.waiting.some(row => row.name === "EditConfig"))
        pane.back()
        compare(pane.step,1)
        const first = createTemporaryObject(guide,test,{unprompted:true})
        first.step = 4
        compare(Store.config.coverArtBlur,40)
        Store.configView = {config:{}}
        first.back()
        first.step = 4
        pane.step = 4
        compare(Api.waiting.filter(row => row.name === "EditConfig").length,1)
        pane.forward()
        pane.forward()
        last("GetIntegrations").done({integrations:[{name:{value:"Music"}}]})
        pane.forward()
        pane.forward()
        compare(pane.step,8)
        pane.forward()
        last("SetFrontendPrefs").fail({message:"Refused"})
        compare(pane.failure,"Refused")
        verify(!pane.finishing)
        pane.forward()
        compare(last("SetFrontendPrefs").request.entries[0].value,"true")
        last("SetFrontendPrefs").done({})
    }
    function test_offerReopen() {
        const add = createTemporaryObject(dialog,test)
        add.startOffer({service:"files",fields:new Map()})
        tryCompare(add,"opened",true)
        last("GetServices").done({services:[service]})
        add.close()
        tryCompare(add,"visible",false)
        add.open()
        tryCompare(add,"opened",true)
        last("GetServices").done({services:[service]})
        tryVerify(() => !!findChild(add.contentItem,"service.files"))
        add.close()
    }
}
