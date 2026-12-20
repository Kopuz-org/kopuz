pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: library
    readonly property var saved: Store.config.customThemes || ({})
    readonly property bool locked: !!Store.lockFor("theme") || !!Store.lockFor("customThemes")
    property bool busy: false
    signal editRequested(string themeId)

    function edit(edits, done) {
        if (busy || locked) return
        busy = true
        Api.call("EditConfig", { edits }, report => {
            busy = false
            if (report.view) Store.configView = report.view
            const failure = (report.outcomes || []).find(result => result.applied === undefined)
            if (failure) {
                Store.raise(failure.invalid?.reason || Api.t("error_setting_locked"), "NOTICE_LEVEL_ERROR")
                return
            }
            if (edits.some(item => !!item.theme)) UiPrefs.set("themeSource", "palette")
            if (done) done()
        }, error => {
            busy = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    function save(id, name, vars, done) {
        edit([{customThemes:{put:{name:id, theme:{name,vars}}}}, {theme:id}], done)
    }
    function apply(id) { edit([{theme:id}]) }
    function remove(id, done) {
        const edits = [{customThemes:{delete:{name:id}}}]
        if (Store.config.theme === id) edits.push({theme:"default"})
        edit(edits,done)
    }
}
