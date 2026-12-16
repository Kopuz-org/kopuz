import QtQuick
import QtQuick.Layouts

Dialog {
    id: dialog
    property var services: []
    readonly property bool canSubmit: !busy && !blocked && !!service && !(touched && problems.length)
    property var service: null
    property var answers: ({})
    property var problems: []
    property string signIn: "SIGN_IN_KIND_NONE"
    property bool touched: false
    property bool busy: false
    property string error
    signal added(string id)
    property var offered: null
    property int serial: 0

    function startOffer(offer) {
        if (visible) {
            Store.raise(Api.t("link_unknown"), "NOTICE_LEVEL_ERROR")
            return
        }
        offered = offer
        open()
    }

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
    onClosed: {
        ++revision
        ++serial
        check.stop()
        offered = null
        login.text = ""
        password.text = ""
        answers = {}
    }

    property var probe: []
    property bool probing: false
    property int revision: 0
    property int probed: -1
    readonly property bool blocked: service !== null && signIn === "SIGN_IN_KIND_BROWSER" && Store.browserAvailable === false

    function changed() {
        ++revision
        probe = []
        problems = []
        probing = false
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

    width: Math.min(680, (parent ? parent.width : 700) - 48)
    title: service ? qsTr("Add %1").arg(Api.text(service.name)) : qsTr("Add a Source")

    function reset() {
        ++revision
        check.stop()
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

    onOpened: {
        reset()
        const mine = ++serial
        Api.call("GetServices", {}, reply => {
            if (!dialog || mine !== dialog.serial)
                return
            dialog.services = (reply.services || []).slice().sort((a,b) => Api.text(a.name).toLowerCase().localeCompare(Api.text(b.name).toLowerCase()))
            if (dialog.offered)
                dialog.prefill(dialog.offered)
        }, failure => {
            if (dialog && mine === dialog.serial)
                dialog.error = failure.message
        })
    }

    function choose(chosen) {
        service = chosen
        answers = Api.formAnswers(chosen.fields)
        name.text = ""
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
                dialog.problems = reply.problems || []
                dialog.signIn = reply.signIn || "SIGN_IN_KIND_NONE"
                if (!dialog.problems.length && !dialog.blocked && !dialog.offered) dialog.runProbe()
            }, () => {})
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
        const mine = ++revision
        const tried = probed === mine - 1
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
            if (tried) save(request, reply)
            else runProbe(warning => {
                if (warning) busy = false
                else save(request, reply)
            })
        }, failure => {
            if (mine !== revision) return
            dialog.busy = false
            dialog.error = failure.message
        })
    }

    function save(request, reply) {
        Api.call("UpsertSource", request, source => {
            const done = () => {
                dialog.busy = false
                Store.loadSources()
                if (!Store.activeSource && !dialog.offered)
                    Store.selectSource(source.id)
                else if (reply.signIn === "SIGN_IN_KIND_BROWSER" || reply.signIn === "SIGN_IN_KIND_PASSWORD")
                    Store.signIn(Object.assign({}, source, {signIn: reply.signIn}))
                dialog.added(source.id)
                dialog.close()
            }
            if (dialog.offered && reply.signIn === "SIGN_IN_KIND_PASSWORD" && login.text.trim() && password.text) {
                Api.call("LoginSource", {serverId:source.id, username:login.text.trim(), password:password.text}, () => {
                    Store.loadSources()
                    dialog.busy = false
                    dialog.added(source.id)
                    dialog.close()
                }, failure => {
                    Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
                    done()
                })
            } else {
                done()
            }
        }, failure => {
            dialog.busy = false
            dialog.error = failure.message
        })
    }

    HostAccessWarning {
        visible: dialog.blocked
        message: Api.t("browser_sign_in_needs_host")
    }
    AppText {
        Layout.fillWidth: true
        visible: !dialog.service
        text: qsTr("Choose where your music comes from. You can add as many as you like and switch between them.")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.normal
        wrapMode: Text.Wrap
    }

    GridLayout {
        Layout.fillWidth: true
        visible: !dialog.service
        columns: Math.max(1, Math.floor(width / 180))
        columnSpacing: 10
        rowSpacing: 10
        Repeater {
            model: dialog.services
            delegate: Rectangle {
                id: tile
                required property var modelData
                Layout.fillWidth: true
                Layout.preferredHeight: Math.max(Theme.spacing.large * 6, content.implicitHeight + 2 * Theme.spacing.normal)
                radius: 16
                color: Theme.surfaceContainerHighest
                StateLayer {
                    radius: tile.radius
                    label: Api.text(tile.modelData.name)
                    onActivated: dialog.choose(tile.modelData)
                }
                ColumnLayout {
                    id: content
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 4
                    RowLayout {
                        ServiceIcon {
                            source: tile.modelData.icon
                            color: tile.modelData.accent || Theme.primary
                            size: 24
                        }
                        Item { Layout.fillWidth: true }
                        Rectangle {
                            Layout.maximumWidth: Math.max(0, tile.width - Theme.spacing.extraLarge * 3)
                            visible: !!tile.modelData.experimental || !!tile.modelData.sponsored
                            implicitWidth: beta.implicitWidth + 12
                            implicitHeight: 20
                            radius: 10
                            color: Theme.tertiaryContainer
                            AppText {
                                id: beta
                                width: parent.width - Theme.spacing.small
                                elide: Text.ElideRight
                                anchors.centerIn: parent
                                text: [tile.modelData.sponsored ? Api.t("sponsored") : "", tile.modelData.experimental ? Api.t("experimental") : ""].filter(Boolean).join(" · ")
                                color: Theme.m3onTertiaryContainer
                                font.pixelSize: Theme.font.small
                                font.weight: Font.Bold
                            }
                        }
                    }
                    AppText {
                        Layout.fillWidth: true
                        text: Api.text(tile.modelData.name)
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.larger
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    AppText {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        text: Api.text(tile.modelData.summary)
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.smaller
                        wrapMode: Text.Wrap
                        elide: Text.ElideRight
                        maximumLineCount: 3
                    }
                }
            }
        }
    }

    SettingsCard {
        visible: !!dialog.service
        enabled: !dialog.busy
        SettingRow {
            title: Api.t("source_name")
            TextInputField {
                id: name
                Layout.preferredWidth: 260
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

    AppText {
        Layout.fillWidth: true
        visible: dialog.error.length > 0
        text: dialog.error
        color: Theme.error
        wrapMode: Text.Wrap
    }

    actions: [
        TextButton {
            visible: !!dialog.service
            kind: "text"
            text: Api.t("go_back")
            disabled: dialog.busy
            onClicked: { dialog.offered = null; dialog.reset() }
        },
        Loading { visible: dialog.probing; size: Theme.spacing.large },
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: dialog.close() },
        TextButton {
            visible: !!dialog.service
            text: dialog.signIn === "SIGN_IN_KIND_BROWSER" ? qsTr("Add and Sign In") : Api.t("add")
            disabled: !dialog.canSubmit
            onClicked: dialog.submit()
        }
    ]
}
