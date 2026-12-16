import QtQuick
import QtQuick.Layouts

Dialog {
    id: dialog
    property var services: []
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
        password.text = offer.fields.get("password") || ""
    }
    onClosed: {
        ++serial
        check.stop()
        offered = null
        login.text = ""
        password.text = ""
        answers = {}
    }

    property var probe: []
    property bool probing: false
    function runProbe() {
        probing = true
        probe = []
        Api.call("ProbeSourceDraft", draft(), reply => {
            dialog.probing = false
            if (reply.folders)
                dialog.probe = (reply.folders.folders || []).map(folder => ({
                    ok: folder.exists && folder.readable && folder.audioFiles > 0,
                    text: !folder.exists ? qsTr("%1 doesn't exist").arg(folder.path)
                        : !folder.readable ? qsTr("%1 can't be read").arg(folder.path)
                        : qsTr("%1: %2%3 audio files").arg(folder.path).arg(folder.audioFiles || 0).arg(folder.atLeast ? "+" : "")
                }))
            else if (reply.server)
                dialog.probe = [reply.server.reachable !== undefined ? { ok: true, text: qsTr("The server answers") }
                    : reply.server.unreachable !== undefined ? { ok: false, text: qsTr("The server can't be reached") }
                    : { ok: false, text: qsTr("The server answered with status %1").arg(reply.server.status) }]
            else
                dialog.probe = [{ ok: true, text: qsTr("Nothing to try before signing in") }]
        }, failure => {
            dialog.probing = false
            dialog.probe = [{ ok: false, text: failure.message }]
        })
    }

    width: Math.min(680, (parent ? parent.width : 700) - 48)
    title: service ? qsTr("Add %1").arg(Api.text(service.name)) : qsTr("Add a Source")

    function reset() {
        check.stop()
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
            dialog.services = reply.services || []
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
        check.restart()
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
        onTriggered: Api.call("CheckSourceDraft", dialog.draft(), reply => {
            dialog.problems = reply.problems || []
            dialog.signIn = reply.signIn || "SIGN_IN_KIND_NONE"
        }, () => {})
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
        touched = true
        busy = true
        error = ""
        const request = draft()
        Api.call("CheckSourceDraft", request, reply => {
            const problem = (reply.problems || [])[0]
            if (problem) {
                dialog.busy = false
                dialog.error = Api.text(problem.label)
                return
            }
            Api.call("UpsertSource", request, source => {
                const done = () => {
                    dialog.busy = false
                    Store.loadSources()
                    if (!Store.activeSource && !dialog.offered)
                        Store.selectSource(source.id)
                    dialog.added(source.id)
                    dialog.close()
                }
                if (dialog.offered && reply.signIn === "SIGN_IN_KIND_PASSWORD" && login.text && password.text) {
                    Api.call("LoginSource", { serverId: source.id, username: login.text, password: password.text }, done, failure => {
                        Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
                        done()
                    })
                } else if (reply.signIn === "SIGN_IN_KIND_BROWSER")
                    Api.call("AuthenticateSource", { id: source.id }, done, done)
                else
                    done()
            }, failure => {
                dialog.busy = false
                dialog.error = failure.message
            })
        }, failure => {
            dialog.busy = false
            dialog.error = failure.message
        })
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
                Layout.preferredHeight: 120
                radius: 16
                color: Theme.surfaceContainerHighest
                StateLayer {
                    radius: tile.radius
                    label: Api.text(tile.modelData.name)
                    onActivated: dialog.choose(tile.modelData)
                }
                ColumnLayout {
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
                            visible: !!tile.modelData.experimental
                            implicitWidth: beta.implicitWidth + 12
                            implicitHeight: 20
                            radius: 10
                            color: Theme.tertiaryContainer
                            AppText {
                                id: beta
                                anchors.centerIn: parent
                                text: qsTr("Beta")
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
        SettingRow {
            title: Api.t("source_name")
            TextInputField {
                id: name
                Layout.preferredWidth: 260
                placeholder: dialog.service ? Api.text(dialog.service.name) : ""
                onEdited: {
                    dialog.touched = true
                    dialog.probe = []
                    check.restart()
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
        visible: !!dialog.service
        fields: dialog.service ? dialog.service.fields || [] : []
        answers: dialog.answers
        problems: dialog.fieldProblems
        onAnswer: (key, value) => {
            const next = Object.assign({}, dialog.answers)
            next[key] = value
            dialog.answers = next
            dialog.touched = true
            dialog.probe = []
            check.restart()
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
        visible: !!dialog.service && dialog.error.length > 0
        text: dialog.error
        color: Theme.error
        wrapMode: Text.Wrap
    }

    actions: [
        TextButton {
            visible: !!dialog.service
            kind: "text"
            text: Api.t("go_back")
            onClicked: { dialog.offered = null; dialog.reset() }
        },
        TextButton {
            visible: !!dialog.service
            kind: "text"
            text: dialog.probing ? qsTr("Trying…") : qsTr("Try It")
            disabled: dialog.probing
            onClicked: dialog.runProbe()
        },
        TextButton { kind: "text"; text: Api.t("cancel"); onClicked: dialog.close() },
        TextButton {
            visible: !!dialog.service
            text: dialog.signIn === "SIGN_IN_KIND_BROWSER" ? qsTr("Add and Sign In") : Api.t("add")
            disabled: dialog.busy || (dialog.touched && dialog.problems.length > 0)
            onClicked: dialog.submit()
        }
    ]
}
