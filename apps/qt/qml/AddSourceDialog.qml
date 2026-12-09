import QtQuick
import QtQuick.Layouts

/// Add a source: pick a service from its cards, answer the form it publishes, and add it. The
/// daemon checks the answers as they change and says what's missing.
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

    width: Math.min(680, (parent ? parent.width : 700) - 48)
    title: service ? qsTr("Add %1").arg(Api.text(service.name)) : qsTr("Add a Source")

    onOpened: {
        service = null
        error = ""
        Api.call("GetServices", {}, reply => dialog.services = reply.services || [], () => {})
    }

    function choose(chosen) {
        service = chosen
        answers = Api.formAnswers(chosen.fields)
        name.text = ""
        problems = []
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
                    if (!Store.activeSource)
                        Store.selectSource(source.id)
                    dialog.added(source.id)
                    dialog.close()
                }
                if (dialog.signIn === "SIGN_IN_KIND_BROWSER")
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

    Text {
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
                    onClicked: dialog.choose(tile.modelData)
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
                            visible: tile.modelData.experimental
                            implicitWidth: beta.implicitWidth + 12
                            implicitHeight: 20
                            radius: 10
                            color: Theme.tertiaryContainer
                            Text {
                                id: beta
                                anchors.centerIn: parent
                                text: qsTr("Beta")
                                color: Theme.m3onTertiaryContainer
                                font.pixelSize: Theme.font.small
                                font.weight: Font.Bold
                            }
                        }
                    }
                    Text {
                        Layout.fillWidth: true
                        text: Api.text(tile.modelData.name)
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.larger
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Text {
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
            title: qsTr("Name")
            TextInputField {
                id: name
                Layout.preferredWidth: 260
                placeholder: dialog.service ? Api.text(dialog.service.name) : ""
            }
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
            check.restart()
        }
    }

    Repeater {
        model: dialog.touched ? dialog.problems.filter(problem => !problem.field) : []
        delegate: RowLayout {
            required property var modelData
            spacing: 8
            Icon { name: "info"; size: 18; color: Theme.m3onSurfaceVariant }
            Text {
                Layout.fillWidth: true
                text: Api.text(modelData.label)
                color: Theme.m3onSurfaceVariant
                wrapMode: Text.Wrap
            }
        }
    }

    Text {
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
            text: qsTr("Back")
            onClicked: dialog.service = null
        },
        TextButton { kind: "text"; text: qsTr("Cancel"); onClicked: dialog.close() },
        TextButton {
            visible: !!dialog.service
            text: dialog.signIn === "SIGN_IN_KIND_BROWSER" ? qsTr("Add and Sign In") : qsTr("Add")
            disabled: dialog.busy || (dialog.touched && dialog.problems.length > 0)
            onClicked: dialog.submit()
        }
    ]
}
