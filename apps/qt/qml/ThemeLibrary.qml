pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: library
    readonly property var saved: Store.config.customThemes || ({})
    readonly property bool locked: !!Store.lockFor("theme") || !!Store.lockFor("customThemes")
    property bool busy: false
    signal editRequested(string themeId)

    function edit(edits, done, fail) {
        if (busy || locked) return
        busy = true
        Api.call("EditConfig", { edits }, report => {
            busy = false
            if (report.view) Store.configView = report.view
            const failure = (report.outcomes || []).find(result => result.applied === undefined)
            if (failure) {
                const reason = failure.invalid?.reason || Api.t("error_setting_locked")
                Store.raise(reason, "NOTICE_LEVEL_ERROR")
                if (fail) fail(reason)
                return
            }
            if (edits.some(item => !!item.theme)) UiPrefs.set("themeSource", "palette")
            if (done) done()
        }, error => {
            busy = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            if (fail) fail(error.message)
        })
    }

    function save(id, name, vars, done, fail) {
        edit([{customThemes:{put:{name:id, theme:{name,vars}}}}, {theme:id}], done, fail)
    }
    function apply(id) { edit([{theme:id}]) }
    function remove(id, done, fail) {
        const edits = [{customThemes:{delete:{name:id}}}]
        if (Store.config.theme === id) edits.push({theme:"default"})
        edit(edits, done, fail)
    }
}
