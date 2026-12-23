import QtQuick
import QtQuick.Layouts

SettingsPane {
    id: pane
    property string selected: Store.activeSource ? Store.activeSource.id : ""
    readonly property var source: Store.sources.find(item => item.id === pane.selected) || null
    readonly property var fields: (source?.settings || []).filter(field =>
        field.key !== "directories" || !source.capabilities?.browseFolders)
    property var answers: ({})
    property var report: []
    property bool testing: false

    property string editingSource: ""
    property var saved: ({})
    onFieldsChanged: {
        const next = Api.formAnswers(fields)
        if (editingSource !== selected || Api.sameAnswers(answers, saved))
            answers = next
        editingSource = selected
        saved = next
    }
    property var quota: null
    property int quotaRead: 0
    function loadQuota() {
        const mine = ++quotaRead
        quota = null
        if (!source?.capabilities?.storageQuota) return
        Api.call("GetStorageQuota", { id: source.id }, reply => {
            if (pane && mine === pane.quotaRead) pane.quota = reply
        }, error => {
            if (pane && mine === pane.quotaRead)
                Store.retryError(error, () => { if (pane) pane.loadQuota() })
        })
    }
    Connections {
        target: Store
        function onUploaded(sourceId) {
            if (sourceId === pane.selected) pane.loadQuota()
        }
    }
    Component.onCompleted: {
        loadQuota()
        loadAccounts()
    }
    property var accounts: []
    readonly property var activeAccount: accounts.find(item => item.active) || null
    function loadAccounts() {
        accounts = []
        if (!source?.capabilities?.accounts) return
        const id = source.id
        Api.call("GetSourceAccounts", { id }, reply => {
            if (pane && id === pane.selected) pane.accounts = reply.accounts || []
        }, error => {
            if (pane && id === pane.selected)
                Store.retryError(error, () => { if (pane) pane.loadAccounts() })
        })
    }
    function switchAccount() {
        Nav.menu(accounts.map(item => ({
            label: item.name + (item.handle ? " · " + item.handle : ""),
            icon: "person",
            checked: item.active,
            action: () => Api.call("SwitchSourceAccount", item.id ? { id: pane.source.id, account: item.id } : { id: pane.source.id }, () => {
                Store.raise(Api.t("qt_switched", { name: item.name }))
                Store.loadSources()
                Store.reload()
                pane.loadAccounts()
            })
        })), accountSwitch, 0, accountSwitch.height + 4)
    }
    property bool validating: false
    function validate() {
        validating = true
        Api.call("ValidateSource", { id: source.id }, () => {
            pane.validating = false
            Store.loadSources()
        }, error => {
            if (!pane) return
            pane.validating = false
            Store.retryError(error, () => { if (pane && pane.source) pane.validate() })
        })
    }
    onSelectedChanged: {
        loadQuota()
        loadAccounts()
        report = []
    }
    readonly property bool dirty: !!source && !Api.sameAnswers(answers, saved)

    function stateTitle(state) {
        switch (state) {
        case "SOURCE_STATE_ONLINE": return Api.t("source_state_online")
        case "SOURCE_STATE_AUTH_EXPIRED": return Api.t("mac_signed_out")
        case "SOURCE_STATE_OFFLINE": return Api.t("offline_mark")
        case "SOURCE_STATE_CHECKING": return Api.t("source_state_checking")
        default: return ""
        }
    }

    function stateColor(state) {
        switch (state) {
        case "SOURCE_STATE_ONLINE": return Theme.success
        case "SOURCE_STATE_CHECKING": return Theme.warning
        case "SOURCE_STATE_AUTH_EXPIRED": return Theme.error
        case "SOURCE_STATE_OFFLINE": return Theme.error
        default: return Theme.outline
        }
    }

    function test() {
        const id = source.id
        testing = true
        Api.call("TestSourceConnection", { id }, reply => {
            if (!pane) return
            pane.testing = false
            if (id !== pane.selected) return
            pane.report = (reply.checks || []).map(check => ({
                passed: check.outcome === "CHECK_OUTCOME_PASSED",
                failed: check.outcome === "CHECK_OUTCOME_FAILED",
                text: ({
                    CHECK_STEP_REACH: Api.t("mac_reach_the_server"),
                    CHECK_STEP_SESSION: Api.t("mac_session"),
                    CHECK_STEP_SIGNED_IN_PLAYBACK: Api.t("mac_playback_when_signed_in"),
                    CHECK_STEP_ANONYMOUS_PLAYBACK: Api.t("mac_playback_when_signed_out"),
                    CHECK_STEP_PLAYBACK_TOKEN: Api.t("connection_step_playback_token")
                }[check.step] || "") + (check.detail ? ": " + check.detail : "")
            }))
        }, error => {
            if (!pane) return
            pane.testing = false
            if (id !== pane.selected) return
            Store.retryError(error, () => { if (pane && pane.source) pane.test() })
        })
    }

    RowLayout {
        Layout.fillWidth: true
        AppText {
            Layout.fillWidth: true
            text: Api.t("sources")
            color: Theme.primaryText
            font.pixelSize: Theme.font.normal
            font.weight: Font.DemiBold
        }
        TextButton {
            kind: "tonal"
            icon: "add"
            text: Api.t("add_source")
            onClicked: adder.open()
        }
    }

    EmptyState {
        Layout.alignment: Qt.AlignHCenter
        visible: !Store.sources.length
        title: Api.t("no_saved_servers")
        icon: "library"
    }
    HostAccessWarning {
        visible: !!pane.source?.capabilities?.browserPlayback && Store.browserAvailable === false
        message: Api.t("browser_playback_needs_host")
    }
    Flow {
        Layout.fillWidth: true
        Layout.topMargin: -16
        spacing: 10
        Repeater {
            model: Store.sources
            delegate: Rectangle {
                id: card
                required property var modelData
                readonly property bool chosen: pane.selected === modelData.id
                width: 228
                height: 84
                radius: chosen ? 20 : 16
                color: chosen ? Theme.secondaryContainer : Theme.surfaceContainerLow
                border.width: modelData.active ? 2 : 0
                border.color: Theme.primaryIndicator
                Behavior on radius { NumberAnimation { duration: Theme.anim.fastSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.fastSpatial } }
                Behavior on color { ColorAnimation { duration: Theme.anim.effects } }
                StateLayer {
                    radius: card.radius
                    label: card.modelData.name || ""
                    onActivated: pane.selected = card.modelData.id
                }
                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 12
                    ServiceIcon {
                        source: card.modelData.service ? card.modelData.service.icon : null
                        color: card.modelData.service && card.modelData.service.accent ? card.modelData.service.accent : Theme.primaryIndicator
                        size: 26
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        AppText {
                            Layout.fillWidth: true
                            text: card.modelData.name
                            color: card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurface
                            font.pixelSize: Theme.font.larger
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                        RowLayout {
                            spacing: 6
                            Rectangle {
                                visible: !!card.modelData.state
                                Layout.preferredWidth: 8
                                Layout.preferredHeight: 8
                                radius: 4
                                color: pane.stateColor(card.modelData.state)
                            }
                            AppText {
                                Layout.fillWidth: true
                                text: card.modelData.active ? Api.t("qt_current") : (pane.stateTitle(card.modelData.state) || Api.text(card.modelData.service.name))
                                color: card.chosen ? Theme.m3onSecondaryContainer : Theme.m3onSurfaceVariant
                                font.pixelSize: Theme.font.smaller
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
            }
        }
    }

    SettingsCard {
        visible: !!pane.source
        title: pane.source ? pane.source.name : ""
        SettingRow {
            title: Api.t("mac_service")
            subtitle: pane.source && pane.source.service ? Api.text(pane.source.service.name) + (pane.source.detail ? "  ·  " + pane.source.detail : "") : ""
            TextButton {
                visible: !!pane.source && !pane.source.active
                text: Api.t(Store.switchingTo === pane.source?.id ? "connecting" : "source_use")
                disabled: !!Store.switchingTo
                onClicked: Store.selectSource(pane.source.id)
            }
        }
        SettingRow {
            visible: !!pane.source?.capabilities?.uploads
            title: Api.t("upload_music")
            TextButton {
                text: Api.t("upload_choose_files")
                icon: "open_new"
                onClicked: Nav.uploadRequested(pane.source)
            }
        }
        SettingRow {
            title: Api.t("mac_status")
            subtitle: pane.source ? pane.stateTitle(pane.source.state) || Api.t("library_group_unknown") : ""
            IconButton {
                icon: "refresh"
                size: 36
                tip: Api.t("source_validate")
                disabled: pane.validating
                onClicked: pane.validate()
            }
            TextButton {
                kind: "outlined"
                text: pane.testing ? Api.t("connection_testing") : Api.t("connection_test")
                disabled: pane.testing
                onClicked: pane.test()
            }
        }
        Repeater {
            model: pane.report
            delegate: RowLayout {
                required property var modelData
                Layout.leftMargin: 20
                Layout.rightMargin: 20
                Layout.bottomMargin: 6
                spacing: 8
                Icon {
                    name: modelData.passed ? "check" : modelData.failed ? "error" : "remove"
                    size: 16
                    color: modelData.passed ? Theme.success : modelData.failed ? Theme.error : Theme.m3onSurfaceVariant
                }
                AppText {
                    Layout.fillWidth: true
                    text: modelData.text
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    wrapMode: Text.Wrap
                }
            }
        }
        SettingRow {
            id: account
            visible: Store.canSignIn(pane.source) || ["SIGN_IN_KIND_BROWSER", "SIGN_IN_KIND_PASSWORD"].includes(pane.source?.reauth)
            readonly property bool signedIn: !!pane.source?.authenticated && pane.source.state !== "SOURCE_STATE_AUTH_EXPIRED"
            title: Api.t("source_account")
            subtitle: signedIn ? Api.t("signed_in") : Api.t("mac_signed_out")
            TextButton {
                visible: account.signedIn
                kind: "outlined"
                text: Api.t("sign_out")
                onClicked: Api.call("ClearCredentials", { id: pane.source.id }, () => Store.loadSources())
            }
            TextButton {
                visible: !account.signedIn
                disabled: !!Store.browserSource
                text: Api.t(Store.browserSource === pane.source?.id ? "waiting_for_browser" : "login")
                onClicked: Store.signIn(pane.source)
            }
        }
        SettingRow {
            visible: pane.accounts.length > 1
            title: Api.t("source_account")
            subtitle: pane.activeAccount ? pane.activeAccount.name + (pane.activeAccount.handle ? " · " + pane.activeAccount.handle : "") : ""
            TextButton {
                id: accountSwitch
                kind: "outlined"
                text: Api.t("qt_account")
                onClicked: pane.switchAccount()
            }
        }
        SettingRow {
            visible: !!pane.source && !pane.source.permanent
            title: Api.t("mac_remove_the_selected_source")
            subtitle: Api.t("mac_its_library_goes_with_it_music")
            TextButton {
                kind: "outlined"
                icon: "delete"
                text: Api.t("remove")
                onClicked: removeDialog.open()
            }
        }
    }

    SettingsCard {
        visible: !!pane.quota && pane.quota.quotaBytes > 0
        title: Api.t("mac_storage")
        SettingRow {
            title: pane.quota ? Api.t("offline_cache_used", { used: Api.bytes(pane.quota.usedBytes), max: Api.bytes(pane.quota.quotaBytes) }) : ""
            subtitle: pane.quota ? Api.t("qt_free", { size: Api.bytes(pane.quota.remainingBytes) }) : ""
            LinearProgress {
                Layout.preferredWidth: 200
                value: pane.quota && pane.quota.quotaBytes ? pane.quota.usedBytes / pane.quota.quotaBytes : 0
            }
        }
    }

    RemoteFolders { source: pane.source }

    SchemaForm {
        stageText: true
        visible: pane.fields.length > 0
        fields: pane.fields
        answers: pane.answers
        onAnswer: (key, value) => {
            const next = Object.assign({}, pane.answers)
            next[key] = value
            pane.answers = next
        }
    }

    RowLayout {
        Layout.alignment: Qt.AlignRight
        visible: pane.dirty
        spacing: 8
        TextButton {
            kind: "text"
            text: Api.t("undo")
            onClicked: pane.answers = pane.saved
        }
        TextButton {
            text: Api.t("save")
            onClicked: {
                const id = pane.source.id
                Api.call("SetSourceSettings", {
                    id, values: Api.formValues(pane.fields, pane.answers, false).concat(Api.formValues(pane.fields, pane.answers, true))
                }, reply => {
                    // Secrets are never sent back, so comparing with a reload would stay dirty.
                    if (pane && pane.selected === id)
                        pane.saved = pane.answers = Api.formAnswers(reply.settings)
                    Store.loadSources()
                })
            }
        }
    }

    Dialog {
        id: removeDialog
        icon: "delete"
        title: pane.source ? Api.t("qt_remove", { name: pane.source.name }) : ""
        AppText {
            Layout.fillWidth: true
            text: Api.t("mac_its_library_goes_with_it_music")
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.larger
            wrapMode: Text.Wrap
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: removeDialog.close() },
            TextButton {
                text: Api.t("remove")
                onClicked: {
                    const id = pane.source.id
                    removeDialog.close()
                    Api.call("DeleteSource", { id: id }, () => {
                        Store.loadSources()
                        pane.selected = Store.activeSource ? Store.activeSource.id : ""
                    })
                }
            }
        ]
    }

    AddSourceDialog {
        id: adder
        onAdded: id => pane.selected = id
    }
}
