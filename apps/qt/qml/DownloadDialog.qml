pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Dialog {
    id: dialog
    title: Api.t("downloader_url_title")
    property var formats: []
    property string format: ""
    property var candidates: null
    property string query: ""
    property string failure: ""
    property bool searching: false
    property bool starting: false
    property var pending: new Set()
    property var fetched: new Set()
    property int serial: 0
    property int session: 0
    property var fields: []
    property var answers: ({})
    property var saved: ({})
    property var edits: []
    property bool expanded: false
    property alias text: field.text

    function show() {
        ++session
        const mine = session
        formats = []
        format = ""
        text = ""
        failure = ""
        starting = false
        searching = false
        candidates = null
        fetched = new Set()
        pending = new Set()
        expanded = false
        fields = []
        Api.call("GetDownloadFormats", {}, reply => {
            if (mine !== session) return
            formats = reply.formats || []
            format = formats.find(option => !option.unavailable)?.value || ""
        }, error => { if (mine === session) failure = error.message })
        open()
    }
    onOpened: field.focusInput()
    onClosed: { ++serial; ++session }
    function search() {
        if (!text.trim()) return
        const mine = ++serial
        searching = true
        query = text.trim()
        failure = ""
        candidates = null
        Api.call("SearchDownloads", { query }, reply => {
            if (mine !== serial) return
            searching = false
            candidates = reply.candidates || []
        }, error => {
            if (mine !== serial) return
            searching = false
            failure = error.message
        })
    }
    function fetch(url, single) {
        if (!url || starting || fetched.has(url) || pending.has(url)) return
        const mine = session
        pending = new Set(pending).add(url)
        failure = ""
        starting = single
        const request = serial
        Api.call("DownloadUrl", { url, format }, () => finish(null), finish)
        function finish(error) {
            if (mine !== session) return
            const next = new Set(pending)
            next.delete(url)
            pending = next
            if (single) starting = false
            if (error) {
                if (request === serial) failure = error.message
            } else if (single && request === serial) {
                close()
            } else {
                fetched = new Set(fetched).add(url)
            }
        }
    }
    function options() {
        expanded = !expanded
        if (!expanded || fields.length) return
        const mine = session
        Api.call("GetDownloaderSettings", {}, reply => {
            if (mine !== session) return
            fields = reply.fields || []
            saved = Api.formAnswers(fields)
            applyEdits()
        }, error => { if (mine === session) failure = error.message })
    }
    function applyEdits() {
        const next = Object.assign({}, saved)
        for (const edit of edits)
            next[edit.key] = edit.value
        answers = next
    }
    function save(key, value) {
        if (answers[key] === value) return
        edits = edits.concat([{ key, value }])
        applyEdits()
        if (edits.length === 1) send()
    }
    function send() {
        const edit = edits[0]
        Api.call("SetDownloaderSettings", { values: [edit] }, reply => {
            saved = Object.assign({}, saved, { [edit.key]: edit.value }, Api.formAnswers(reply.fields))
            advance()
        }, error => {
            failure = error.message
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            advance()
        })
        function advance() {
            edits = edits.slice(1)
            applyEdits()
            if (edits.length) send()
        }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: Theme.spacing.small
        TextInputField {
            id: field
            Layout.fillWidth: true
            placeholder: Api.t("downloader_url_placeholder")
            onTextChanged: {
                dialog.failure = ""
                dialog.searching = false
                dialog.candidates = null
                ++dialog.serial
            }
            onAccepted: value => dialog.fetch(value.trim(), true)
        }
        Loading { visible: dialog.searching; size: Theme.font.large }
        IconButton {
            visible: !dialog.searching
            icon: "search"
            tip: Api.t("search")
            disabled: !field.text.trim()
            onClicked: dialog.search()
        }
    }
    Flow {
        Layout.fillWidth: true
        spacing: Theme.spacing.small
        Repeater {
            model: dialog.formats
            delegate: Chip {
                required property var modelData
                text: (Api.text(modelData.label) || modelData.value) + (modelData.unavailable ? " (" + Api.text(modelData.unavailable) + ")" : "")
                enabled: !modelData.unavailable
                opacity: enabled ? 1 : 0.5
                selected: modelData.value === dialog.format
                onClicked: dialog.format = modelData.value
            }
        }
    }
    Chip {
        text: Api.t("downloader_options")
        icon: "tune"
        selected: dialog.expanded
        onClicked: dialog.options()
    }
    SchemaForm {
        visible: dialog.expanded
        fields: dialog.fields
        answers: dialog.answers
        onAnswer: (key, value) => dialog.save(key, value)
    }
    Rectangle {
        Layout.fillWidth: true
        visible: !!dialog.failure
        implicitHeight: reason.implicitHeight + 2 * Theme.spacing.normal
        radius: Theme.rounding.normal
        color: Theme.errorContainer
        AppText {
            id: reason
            anchors.centerIn: parent
            width: parent.width - Theme.spacing.normal * 2
            color: Theme.m3onErrorContainer
            text: dialog.failure
            wrapMode: Text.Wrap
            Accessible.role: Accessible.AlertMessage
        }
    }
    AppText {
        Layout.fillWidth: true
        visible: dialog.candidates?.length === 0
        text: Api.t("no_results_found", { query: dialog.query })
        color: Theme.m3onSurfaceVariant
        wrapMode: Text.Wrap
    }
    Repeater {
        model: dialog.candidates || []
        delegate: RowLayout {
            id: hit
            required property var modelData
            readonly property bool sending: dialog.pending.has(modelData.url)
            readonly property bool done: dialog.fetched.has(modelData.url)
            Layout.fillWidth: true
            spacing: Theme.spacing.normal
            ColumnLayout {
                Layout.fillWidth: true
                AppText {
                    Layout.fillWidth: true
                    color: Theme.m3onSurface
                    text: hit.modelData.title || ""
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    text: [hit.modelData.artist, hit.modelData.album].filter(Boolean).join(" · ")
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.small
                    elide: Text.ElideRight
                }
            }
            AppText { text: Api.clock((hit.modelData.durationSecs || 0) * 1000); color: Theme.m3onSurfaceVariant }
            Loading { visible: hit.sending; size: Theme.toolbarButton }
            IconButton {
                visible: !hit.sending
                icon: hit.done ? "check" : "download"
                disabled: hit.done
                tip: Api.t(hit.done ? "job_done" : "downloader_download")
                onClicked: dialog.fetch(hit.modelData.url, false)
            }
        }
    }
    actions: [
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: dialog.close() },
        TextButton {
            text: Api.t("downloader_download")
            disabled: !field.text.trim() || dialog.starting || dialog.fetched.has(field.text.trim())
            onClicked: dialog.fetch(field.text.trim(), true)
        }
    ]
}
