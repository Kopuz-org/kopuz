pragma Singleton
import QtQuick
import Kopuz

// A queued write must survive the user leaving Playback before its predecessor completes.
QtObject {
    readonly property var latest: new Map()
    property var fields: []
    property var edits: []
    property bool loading: false
    property string failure
    readonly property var answers: {
        const next = Api.formAnswers(fields)
        for (const edit of edits) next[edit.key] = edit.value
        return next
    }
    function refresh() {
        if (loading || edits.length) return
        loading = true
        failure = ""
        Api.call("GetArtworkSettings", {}, reply => {
            fields = reply.fields || []
            loading = false
        }, error => {
            failure = error.message || Api.t("settings_read_failed")
            loading = false
        })
    }
    function save(key, value) {
        if (answers[key] === value) return
        const edit = { key, value }
        latest.set(key, edit)
        edits = edits.concat([edit])
        if (edits.length === 1) send()
    }
    function send() {
        const edit = edits[0]
        const finish = reply => {
            if (reply) fields = reply.fields || []
            edits = edits.slice(1)
            if (edits.length) send()
        }
        Api.call("SetArtworkSettings", { values: [edit] }, finish, error => {
            finish(null)
            if (latest.get(edit.key) === edit)
                Store.retryError(error, () => {
                    if (latest.get(edit.key) === edit) save(edit.key, edit.value)
                })
        })
    }
}
