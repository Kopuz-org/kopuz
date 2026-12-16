import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts

Rectangle {
    id: setup
    color: Theme.surface

    property int step: 0
    readonly property var steps: [qsTr("Welcome"), qsTr("Look"), Api.t("music"), qsTr("Ready")]
    readonly property bool material: Theme.material

    signal finished

    function finish() {
        Api.call("SetFrontendPrefs", { frontend: "qt", entries: [{ key: "setup_complete", value: "true" }] }, () => {}, () => {})
        finished()
    }

    function pickStyle(material) {
        const value = material ? "UI_STYLE_MATERIAL3" : "UI_STYLE_NORMAL"
        if (Store.config.uiStyle !== value)
            Store.setConfig("uiStyle", value)
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        onWheel: wheel => wheel.accepted = true
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 32
        spacing: 0

        ScrollHeader {
            edges: indicator.edges
            Layout.fillWidth: true
            horizontalPadding: Theme.spacing.small
            spacing: Theme.spacing.small
            Repeater {
                model: setup.steps
                delegate: Rectangle {
                    required property int index
                    implicitWidth: 28
                    implicitHeight: 6
                    radius: 3
                    color: index <= setup.step ? Theme.primary : Theme.surfaceContainerHighest
                    Behavior on color { ColorAnimation { duration: Theme.anim.small } }
                }
            }
            Item { Layout.fillWidth: true }
            TextButton {
                visible: setup.step < setup.steps.length - 1
                kind: "text"
                text: qsTr("Skip setup")
                onClicked: setup.finish()
            }
        }

        Flickable {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: width
            contentHeight: Math.max(height, body.implicitHeight)
            bottomMargin: contentHeight > height ? Theme.spacing.normal : 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            property Wheel wheel: Wheel { flick: scroller }
            Controls.ScrollBar.vertical: ThemedScrollBar { id: indicator; surface: Theme.surface }

            Item {
                width: scroller.width
                height: Math.max(scroller.height, body.implicitHeight)

                Loader {
                    id: body
                    anchors.centerIn: parent
                    width: Math.min(parent.width, 820)
                    sourceComponent: [welcome, look, music, ready][setup.step]
                    onLoaded: {
                        scroller.contentY = 0
                        enter.restart()
                    }
                    ParallelAnimation {
                        id: enter
                        NumberAnimation { target: body.item; property: "opacity"; from: 0; to: 1; duration: Theme.anim.normal }
                        NumberAnimation { target: body; property: "anchors.verticalCenterOffset"; from: 16; to: 0; duration: Theme.anim.defaultSpatial; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.curve.emphasizedDecel }
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            TextButton {
                visible: setup.step > 0
                kind: "text"
                icon: "back"
                text: Api.t("go_back")
                onClicked: setup.step -= 1
            }
            Item { Layout.fillWidth: true }
            TextButton {
                text: setup.step === setup.steps.length - 1 ? Api.t("start_listening") : Api.t("continue")
                icon: setup.step === setup.steps.length - 1 ? "play" : ""
                onClicked: {
                    if (setup.step === setup.steps.length - 1)
                        setup.finish()
                    else
                        setup.step += 1
                }
            }
        }
    }

    component Heading: ColumnLayout {
        property string title
        property string blurb
        Layout.fillWidth: true
        spacing: 10
        AppText {
            Layout.fillWidth: true
            text: parent.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.display
            font.weight: Font.Bold
            wrapMode: Text.Wrap
        }
        AppText {
            Layout.fillWidth: true
            visible: text.length > 0
            text: parent.blurb
            color: Theme.m3onSurfaceVariant
            font.pixelSize: Theme.font.large
            wrapMode: Text.Wrap
        }
    }

    Component {
        id: welcome
        ColumnLayout {
            spacing: 28
            Rectangle {
                implicitWidth: 72
                implicitHeight: 72
                radius: Theme.rounding.large
                color: Theme.primary
                Icon {
                    anchors.centerIn: parent
                    name: "note"
                    size: 38
                    color: Theme.m3onPrimary
                }
            }
            Heading {
                title: Api.t("first_run_title")
                blurb: qsTr("A music player for the library on your computer and the services you listen on. A few choices and you're listening.")
            }
        }
    }

    Component {
        id: look
        ColumnLayout {
            spacing: 24
            Heading {
                title: qsTr("Pick a look")
                blurb: qsTr("You can change it any time in Settings, General.")
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 16
                StyleCard {
                    title: qsTr("Kopuz")
                    note: qsTr("The original look: a top bar, flat panes and your theme's colors.")
                    chosen: !setup.material
                    material: false
                    onPicked: setup.pickStyle(false)
                }
                StyleCard {
                    title: qsTr("Material 3 Expressive")
                    note: qsTr("A side rail, rounded panes and colors drawn from the cover that's playing.")
                    chosen: setup.material
                    material: true
                    onPicked: setup.pickStyle(true)
                }
            }
            RowLayout {
                visible: !setup.material
                spacing: 8
                AppText {
                    Layout.rightMargin: 8
                    text: Api.t("interface_nav")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                }
                Chip {
                    text: qsTr("Top bar")
                    selected: Nav.position === "top"
                    onClicked: Nav.setPosition("top")
                }
                Chip {
                    text: Api.t("interface_sidebar")
                    selected: Nav.position === "left"
                    onClicked: Nav.setPosition("left")
                }
            }
            ColumnLayout {
                visible: !setup.material
                Layout.fillWidth: true
                spacing: 10
                AppText {
                    text: Api.t("settings_group_theme")
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    font.weight: Font.DemiBold
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: 8
                    Repeater {
                        model: Palettes.order
                        delegate: Swatch {
                            required property string modelData
                            name: modelData
                        }
                    }
                }
            }
        }
    }

    Component {
        id: music
        ColumnLayout {
            spacing: 24
            Heading {
                title: qsTr("Where's your music?")
                blurb: Store.sources.length > 0
                    ? qsTr("Kopuz plays from the source chosen here. Add more now or later in Settings, Sources.")
                    : qsTr("Add the folder your music lives in, or sign in to a service.")
            }
            Repeater {
                model: Store.sources
                delegate: Rectangle {
                    id: row
                    required property var modelData
                    Layout.fillWidth: true
                    implicitHeight: 64
                    radius: Theme.rounding.large
                    color: modelData.active ? Theme.secondaryContainer : Theme.surfaceContainerLow
                    border.width: Theme.material ? 0 : 1
                    border.color: modelData.active ? Theme.primary : Theme.outlineVariant
                    StateLayer {
                        radius: row.radius
                        label: row.modelData.name || ""
                        onActivated: Store.selectSource(row.modelData.id)
                    }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 18
                        anchors.rightMargin: 18
                        spacing: 14
                        ServiceIcon {
                            source: row.modelData.service ? row.modelData.service.icon : null
                            color: row.modelData.service && row.modelData.service.accent ? row.modelData.service.accent : Theme.primary
                            size: 24
                        }
                        AppText {
                            Layout.fillWidth: true
                            text: row.modelData.name
                            color: Theme.m3onSurface
                            font.pixelSize: Theme.font.larger
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                        Icon {
                            visible: row.modelData.active
                            name: "check"
                            size: 22
                            color: Theme.primary
                        }
                    }
                }
            }
            TextButton {
                kind: Store.sources.length > 0 ? "tonal" : "filled"
                icon: "add"
                text: qsTr("Add a source")
                onClicked: adder.open()
            }
            AddSourceDialog {
                id: adder
                onAdded: id => Store.selectSource(id)
            }
        }
    }

    Component {
        id: ready
        ColumnLayout {
            spacing: 24
            Heading {
                title: qsTr("You're all set")
                blurb: Store.sources.length > 0
                    ? qsTr("Your music is on its way in. Settings holds the rest: playback, sound, lyrics, integrations and plugins.")
                    : qsTr("Add a source from Settings, Sources whenever you're ready.")
            }
        }
    }

    component StyleCard: Rectangle {
        id: card
        property string title
        property string note
        property bool chosen: false
        property bool material: false
        signal picked

        Layout.fillWidth: true
        Layout.preferredWidth: 1
        implicitHeight: 300
        radius: Theme.rounding.extraLarge
        color: Theme.surfaceContainerLow
        border.width: chosen ? 2 : 1
        border.color: chosen ? Theme.primary : Theme.outlineVariant

        StateLayer {
            radius: card.radius
            label: card.title
            onActivated: card.picked()
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 16
            spacing: 12

            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: Theme.rounding.normal
                clip: true
                color: card.material ? "#211f26" : "#000000"

                Rectangle {
                    visible: !card.material
                    anchors.left: parent.left
                    anchors.right: parent.right
                    height: 18
                    color: "#000000"
                    Row {
                        anchors.verticalCenter: parent.verticalCenter
                        x: 10
                        spacing: 6
                        Repeater {
                            model: 4
                            Rectangle {
                                required property int index
                                width: 22
                                height: 6
                                radius: 2
                                color: index === 0 ? "#ffffff" : "#3a3a3a"
                            }
                        }
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        width: parent.width * 0.32
                        height: 9
                        radius: 3
                        color: "#171717"
                        border.width: 1
                        border.color: "#262626"
                    }
                    Rectangle {
                        anchors.bottom: parent.bottom
                        width: parent.width
                        height: 1
                        color: "#1f1f1f"
                    }
                }
                Column {
                    visible: card.material
                    x: 10
                    y: 14
                    spacing: 6
                    Repeater {
                        model: 5
                        Rectangle {
                            required property int index
                            width: 46
                            height: 12
                            radius: 6
                            color: index === 0 ? "#4a4458" : "#2b2930"
                        }
                    }
                }
                Rectangle {
                    id: pagePane
                    x: card.material ? 64 : 0
                    y: card.material ? 8 : 19
                    width: parent.width - x - (card.material ? 8 : 0)
                    height: parent.height - y - 34
                    radius: card.material ? 12 : 0
                    color: card.material ? "#141218" : "#000000"
                    Grid {
                        x: 12
                        y: 12
                        columns: 3
                        spacing: 8
                        Repeater {
                            model: 6
                            Rectangle {
                                required property int index
                                width: (pagePane.width - 40) / 3
                                height: 22
                                radius: card.material ? 10 : 4
                                color: card.material ? "#2b2930" : "#171717"
                                border.width: card.material ? 0 : 1
                                border.color: "#262626"
                            }
                        }
                    }
                }
                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width
                    height: 30
                    color: card.material ? "#211f26" : "#000000"
                    Rectangle {
                        visible: !card.material
                        width: parent.width
                        height: 1
                        color: "#1f1f1f"
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        width: card.material ? 26 : 18
                        height: 18
                        radius: card.material ? 6 : 9
                        color: card.material ? "#d0bcff" : "#ffffff"
                    }
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        x: 10
                        width: 18
                        height: 18
                        radius: card.material ? 5 : 3
                        color: card.material ? "#4f378b" : "#d9842f"
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Rectangle {
                    implicitWidth: 20
                    implicitHeight: 20
                    radius: 10
                    color: card.chosen ? Theme.primary : "transparent"
                    border.width: card.chosen ? 0 : 2
                    border.color: Theme.outline
                    Icon {
                        anchors.centerIn: parent
                        visible: card.chosen
                        name: "check"
                        size: 14
                        color: Theme.m3onPrimary
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    AppText {
                        Layout.fillWidth: true
                        text: card.title
                        color: Theme.m3onSurface
                        font.pixelSize: Theme.font.large
                        font.weight: Font.Bold
                    }
                    AppText {
                        Layout.fillWidth: true
                        text: card.note
                        color: Theme.m3onSurfaceVariant
                        font.pixelSize: Theme.font.normal
                        wrapMode: Text.Wrap
                    }
                }
            }
        }
    }

    component Swatch: Rectangle {
        id: swatch
        property string name
        readonly property var colors: Palettes.named[name]
        readonly property bool chosen: (Store.config.theme || "default") === name

        implicitWidth: label.implicitWidth + 44
        implicitHeight: 34
        radius: Theme.rounding.small
        color: colors.bg
        border.width: chosen ? 2 : 1
        border.color: chosen ? Theme.primary : Theme.outlineVariant

        StateLayer {
            radius: swatch.radius
            color: swatch.colors.text
            label: swatch.name
            onActivated: Store.setConfig("theme", swatch.name)
        }
        Row {
            anchors.centerIn: parent
            spacing: 8
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: 12
                height: 12
                radius: 6
                color: swatch.colors.accent
            }
            AppText {
                id: label
                text: swatch.name
                color: swatch.colors.text
                font.pixelSize: Theme.font.smaller
            }
        }
    }
}
