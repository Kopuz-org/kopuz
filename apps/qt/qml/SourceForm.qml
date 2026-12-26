import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: dialog
    Layout.fillWidth: true
    spacing: Theme.spacing.normal
    property bool guided: false
    property bool reading: false
    signal picked(var service)
    signal acceptedDraft(var request)
    property var services: []
    readonly property bool canSubmit: !busy && !blocked && !!service && !(touched && problems.length)
    property var service: null
    property var answers: ({})
    property var problems: []
    property string signIn: "SIGN_IN_KIND_NONE"
    property bool touched: false
    property bool busy: false
    property string error
    property string checkError
    signal added(string id)
    property var offered: null
    property int serial: 0

    function prefill(offer) {
        const chosen = services.find(item => item.id === offer.service)
        if (!chosen) {
            error = Api.t("link_unknown")
            offered = null
            return
        }
        choose(chosen)
        name.text = offer.fields.get("name") || ""
        const next = Object.assign({}, answers)
        for (const field of chosen.fields || []) {
            if (["FIELD_KIND_TAG_TEXT", "FIELD_KIND_TAG_TOGGLE", "FIELD_KIND_TAG_URL", "FIELD_KIND_TAG_RADIO", "FIELD_KIND_TAG_CHOICE"].includes(field.kind.tag)
                    && offer.fields.has(field.key) && !["name", "username", "password"].includes(field.key))
                next[field.key] = offer.fields.get(field.key)
        }
        answers = next
        login.text = offer.fields.get("username") || ""
        password.text = ""
    }
    function clear() {
        ++revision
        ++serial
        probed = -1
        warned = -1
        check.stop()
        checkError = ""
        offered = null
        login.text = ""
        password.text = ""
        answers = {}
    }

    property var probe: []
    property bool probing: false
    property int revision: 0
    property int probed: -1
    property int warned: -1
    readonly property bool blocked: service !== null && signIn === "SIGN_IN_KIND_BROWSER" && Store.browserAvailable === false

    function changed() {
        ++revision
        probe = []
        problems = []
        probing = false
        checkError = ""
        check.restart()
    }
    function runProbe(after) {
        const mine = revision
        const request = draft()
        probing = true
        Api.call("ProbeSourceDraft", request, reply => {
            if (mine !== revision) return
            probing = false
            probed = mine
            probe = []
            if (reply.folders) {
                const count = (reply.folders.folders || []).reduce((n, folder) =>
                    n + (folder.exists && folder.readable ? Number(folder.audioFiles || 0) : 0), 0)
                probe = [{ok:count > 0, text:Api.t(count ? "onboarding_probe_found" : "onboarding_probe_empty", {count})}]
            } else if (reply.server && (reply.server.unreachable !== undefined || reply.server.status >= 500)) {
                const url = (service.fields || []).find(field => field.kind.tag === "FIELD_KIND_TAG_URL")
                probe = [{ok:false, text:Api.t("onboarding_probe_unreachable", {url: answers[url?.key] || request.name})}]
            }
            if (after) after(probe.some(item => !item.ok))
        }, failure => {
            if (mine !== revision) return
            probing = false
            probed = mine
            probe = [{ok:false, text:failure.message}]
            if (after) after(true)
        })
    }

    function reset() {
        ++revision
        probed = -1
        warned = -1
        check.stop()
        checkError = ""
        login.text = password.text = ""
        signIn = "SIGN_IN_KIND_NONE"
        service = null
        answers = ({})
        problems = []
        probe = []
        touched = false
        error = ""
        busy = false
        probing = false
    }

    function begin() {
        reading = true
        reset()
        const mine = ++serial
        Api.call("GetServices", {}, reply => {
            if (!dialog || mine !== dialog.serial)
                return
            dialog.reading = false
            dialog.services = reply.services || []
            if (dialog.offered)
                dialog.prefill(dialog.offered)
        }, failure => {
            if (dialog && mine === dialog.serial) {
                dialog.reading = false
                dialog.error = failure.message
            }
        })
    }

    property bool permanent: false
    function choose(chosen, existing = null) {
        permanent = !!existing?.permanent
        service = chosen
        answers = Object.assign(Api.formAnswers(chosen.fields), Api.formAnswers(existing?.settings))
        name.text = existing?.name || ""
        problems = []
        probe = []
        touched = false
        error = ""
        signIn = "SIGN_IN_KIND_NONE"
        changed()
    }

    function draft() {
        const fields = service ? service.fields || [] : []
        return {
            service: service ? service.id : "",
            name: name.text.trim() || (service ? Api.text(service.name) : ""),
            values: Api.formValues(fields, answers, false),
            secrets: Api.formValues(fields, answers, true)
        }
    }

    Timer {
        id: check
        interval: 250
        onTriggered: {
            const mine = dialog.revision
            Api.call("CheckSourceDraft", dialog.draft(), reply => {
                if (mine !== dialog.revision || dialog.busy) return
                dialog.checkError = ""
                dialog.problems = reply.problems || []
                dialog.signIn = reply.signIn || "SIGN_IN_KIND_NONE"
                if (!dialog.problems.length && !dialog.blocked && !dialog.offered) dialog.runProbe()
            }, failure => {
                if (dialog && mine === dialog.revision && !dialog.busy)
                    dialog.checkError = failure.message || Api.t("settings_read_failed")
            })
        }
    }

    readonly property var fieldProblems: {
        const map = {}
        if (touched) {
            for (const problem of problems) {
                if (problem.field && !map[problem.field])
                    map[problem.field] = Api.text(problem.label)
            }
        }
        return map
    }

    function submit() {
        if (busy || !service || blocked) return
        check.stop()
        checkError = ""
        const hadProbe = probed === revision
        const hadWarning = probe.some(item => !item.ok)
        const confirmed = warned === revision
        const mine = ++revision
        probing = false
        touched = true
        busy = true
        error = ""
        const request = draft()
        Api.call("CheckSourceDraft", request, reply => {
            if (mine !== revision) return
            signIn = reply.signIn || "SIGN_IN_KIND_NONE"
            problems = reply.problems || []
            if (blocked) {
                busy = false
                return
            }
            const problem = problems[0]
            if (problem) {
                dialog.busy = false
                dialog.error = Api.text(problem.label)
                return
            }
            if (confirmed || (hadProbe && !hadWarning)) save(request, reply, mine)
            else runProbe(warning => {
                if (mine !== revision) return
                if (warning) {
                    warned = mine
                    busy = false
                } else {
                    save(request, reply, mine)
                }
            })
        }, failure => {
            if (mine !== revision) return
            dialog.busy = false
            dialog.error = failure.message
        })
    }

    function save(request, reply, attempt = revision) {
        if (attempt !== revision) return
        if (guided) {
            busy = false
            acceptedDraft(request)
            return
        }
        const hadOffer = !!dialog.offered
        const signInKind = reply.signIn
        const username = login.text.trim()
        const secret = password.text
        Api.call("UpsertSource", request, source => {
            if (!dialog || attempt !== dialog.revision) return
            const done = () => {
                if (!dialog || attempt !== dialog.revision) return
                dialog.busy = false
                Store.loadSources()
                if (!Store.activeSource && !hadOffer)
                    Store.selectSource(source.id)
                else if (signInKind === "SIGN_IN_KIND_BROWSER" || signInKind === "SIGN_IN_KIND_PASSWORD")
                    Store.signIn(Object.assign({}, source, {signIn: signInKind}))
                dialog.added(source.id)
            }
            if (hadOffer && signInKind === "SIGN_IN_KIND_PASSWORD" && username && secret) {
                Api.call("LoginSource", {serverId:source.id, username:username, password:secret}, () => {
                    if (!dialog || attempt !== dialog.revision) return
                    Store.loadSources()
                    dialog.busy = false
                    dialog.added(source.id)
                }, failure => {
                    if (!dialog || attempt !== dialog.revision) return
                    Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
                    done()
                })
            } else {
                done()
            }
        }, failure => {
            if (!dialog || attempt !== dialog.revision) return
            dialog.busy = false
            dialog.error = failure.message
        })
    }

    HostAccessWarning {
        visible: dialog.blocked
        message: Api.t("browser_sign_in_needs_host")
    }
    ServicePicker {
        visible: !dialog.service
        services: dialog.services
        reading: dialog.reading
        failure: dialog.error
        onRetry: dialog.begin()
        onChosen: service => dialog.guided ? dialog.picked(service) : dialog.choose(service)
    }

    SettingsCard {
        visible: !!dialog.service && !dialog.permanent
        enabled: !dialog.busy
        SettingRow {
            title: Api.t("source_name")
            TextInputField {
                id: name
                Layout.preferredWidth: Theme.font.normal * 16
                placeholder: dialog.service ? Api.text(dialog.service.name) : ""
                onEdited: {
                    dialog.touched = true
                    dialog.changed()
                }
            }
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        visible: !!dialog.offered && dialog.signIn === "SIGN_IN_KIND_PASSWORD"
        TextInputField {
            id: login
            Layout.fillWidth: true
            placeholder: Api.t("username")
        }
        TextInputField {
            id: password
            Layout.fillWidth: true
            placeholder: Api.t("password")
            secret: true
        }
    }

    SchemaForm {
        stageText: true
        enabled: !dialog.busy
        visible: !!dialog.service
        fields: dialog.service ? dialog.service.fields || [] : []
        answers: dialog.answers
        problems: dialog.fieldProblems
        onAnswer: (key, value) => {
            const next = Object.assign({}, dialog.answers)
            next[key] = value
            dialog.answers = next
            dialog.touched = true
            dialog.changed()
        }
    }

    Repeater {
        model: dialog.touched ? dialog.problems.filter(problem => !problem.field) : []
        delegate: RowLayout {
            required property var modelData
            spacing: 8
            Icon { name: "info"; size: 18; color: Theme.m3onSurfaceVariant }
            AppText {
                Layout.fillWidth: true
                text: Api.text(modelData.label)
                color: Theme.m3onSurfaceVariant
                wrapMode: Text.Wrap
            }
        }
    }

    Repeater {
        model: dialog.service ? dialog.probe : []
        delegate: RowLayout {
            required property var modelData
            spacing: 8
            Icon {
                name: modelData.ok ? "check" : "error"
                size: 18
                color: modelData.ok ? Theme.success : Theme.error
            }
            AppText {
                Layout.fillWidth: true
                text: modelData.text
                color: Theme.m3onSurfaceVariant
                wrapMode: Text.Wrap
            }
        }
    }

    RowLayout {
        visible: !!dialog.service && !!dialog.checkError
        AppText {
            Layout.fillWidth: true
            text: dialog.checkError
            color: Theme.error
            wrapMode: Text.Wrap
        }
        TextButton {
            objectName: "retryDraft"
            text: Api.t("retry")
            kind: "text"
            onClicked: dialog.changed()
        }
    }
    AppText {
        Layout.fillWidth: true
        visible: !!dialog.service && dialog.error.length > 0
        text: dialog.error
        color: Theme.error
        wrapMode: Text.Wrap
    }

}
