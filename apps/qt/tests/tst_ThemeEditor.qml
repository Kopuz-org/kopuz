pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "ThemeEditor"
    width: 1080
    height: 720
    visible: true
    when: windowShown
    Component { id: dialog; ThemeEditor {} }
    SignalSpy { id: prompt; target:Nav; signalName:"promptRequested" }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    function open(data) {
        Theme.forced = data.tag
        Store.configView = {config:{reduceAnimations:true,theme:"demo",customThemes:{
            demo:{name:"Demo",vars:Palettes.named.nord},
            "custom-moon":{name:"Moon",vars:Palettes.named.default}
        }}}
        prompt.clear()
        Api.waiting = []
        const view = createTemporaryObject(dialog,test)
        view.start("demo")
        tryVerify(() => view.opened)
        return view
    }
    function cleanup() {
        Store.configView = {config:{}}
        Theme.forced = ""
        UiPrefs.load([])
        Api.waiting = []
        Daemon.themeFile = ""
    }
    function test_colors_data() { return styles }
    function test_colors(data) {
        const view = open(data)
        const draft = view.model
        compare(draft.keys.length,13)
        compare(draft.saved.length,2)
        verify(!draft.dirty)
        const colors = findChild(view.contentItem, "themeColors")
        compare(colors.text, Api.t("colors"))
        const old = Theme.surface.toString()
        draft.preview = true
        draft.change("bg","#abC")
        compare(colors.text, Api.t("colors") + " •")
        compare(draft.vars.bg,"#aabbcc")
        compare(Theme.surface.toString(),"#aabbcc")
        draft.change("bg","bad value")
        compare(draft.vars.bg,"#aabbcc")
        draft.change("text","abc")
        compare(draft.ratio,1)
        verify(findChild(view.contentItem,"contrastWarning").visible)
        verify(draft.dirty)
        draft.preview = false
        compare(Theme.surface.toString(),old)
        draft.reset()
        compare(colors.text, Api.t("colors"))
        verify(!draft.dirty)
        draft.seed = "#010203"
        draft.dark = false
        draft.generate(draft.seed,false)
        compare(draft.vars.accent,draft.seed)
        draft.image("art")
        compare(draft.vars.accent,"#123456")
        const beforeFailure = draft.vars
        draft.image("other")
        compare(Store.notice,"theme_image_failed")
        compare(draft.vars,beforeFailure)
        draft.discardThen(() => draft.load("custom-moon"))
        compare(prompt.count,1)
        compare(draft.selected,"demo")
        prompt.signalArguments[0][0].done()
        compare(draft.selected,"custom-moon")
        verify(!draft.dirty)
        draft.name = "Draft"
        draft.preview = true
        view.leave()
        compare(prompt.count,2)
        verify(view.opened)
        prompt.signalArguments[1][0].done()
        tryVerify(() => !view.opened)
        compare(Theme.preview,null)
    }
    function test_editField() {
        const view = open({tag:"material"})
        const draft = view.model
        const field = findChild(view.contentItem,"hex.accent")
        const saved = draft.vars.accent
        field.text = "too long"
        field.committed(field.text)
        compare(field.text,saved)
        field.text = "F00"
        field.committed(field.text)
        compare(draft.vars.accent,"#ff0000")
        compare(field.text,"#ff0000")
        draft.reset()
        compare(field.text,saved)
        draft.change("accent","fff")
        keyClick(Qt.Key_Escape)
        tryCompare(prompt,"count",1)
        verify(view.opened)
        prompt.signalArguments[0][0].done()
        tryVerify(() => !view.opened)
    }
    function test_storage_data() { return styles }
    function test_storage(data) {
        const view = open(data)
        const draft = view.model
        draft.name = "Blue/White"
        compare(draft.fileName,"Blue_White.kopuz-theme.json")
        draft.exportTo("saved")
        const exported = JSON.parse(Daemon.themeFile)
        compare(exported.name,"Blue/White")
        compare(exported.vars,draft.vars)
        draft.reset()
        draft.importFrom("saved")
        compare(draft.selected,"")
        verify(draft.dirty)
        compare(draft.name,"Blue/White")
        Daemon.themeFile = '{"name":"oops","vars":{"bg":"#fff"}}'
        draft.importFrom("saved")
        compare(Store.notice,"theme_import_failed")
        verify(draft.failed)
        compare(draft.status,"theme_import_failed")
        compare(draft.name,"Blue/White")
        draft.duplicate()
        compare(draft.name,"theme_copy_of")
        draft.name = ""
        draft.save()
        verify(draft.missingName)
        draft.name = "Moon"
        draft.save()
        const call = Api.waiting.find(req => req.name === "EditConfig")
        compare(call.request.edits[0].customThemes.put.name,"custom-moon-2")
        call.done({outcomes:[{applied:{}}],view:{config:{theme:"custom-moon-2",
            customThemes:{"custom-moon-2":{name:"Moon",vars:draft.vars}}}}})
        verify(!draft.dirty)
        compare(draft.selected,"custom-moon-2")
        draft.remove()
        compare(prompt.count,1)
        prompt.signalArguments[0][0].done()
        const deletion = Api.waiting.filter(req => req.name === "EditConfig")[1]
        compare(deletion.request.edits[1].theme,"default")
        deletion.done({view:{config:{theme:"default"}}})
        compare(draft.selected,"")
        verify(!draft.dirty)
    }
}
