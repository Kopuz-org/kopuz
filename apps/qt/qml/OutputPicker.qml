pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls

Controls.Popup {
    id: popup
    focus: true
    closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutsideParent
    margins: Theme.spacing.normal
    padding: Theme.spacing.normal
    scale: Desktop.uiScale
    transformOrigin: Controls.Popup.TopLeft
    width: Math.min(Theme.font.normal * 24, Controls.Overlay.overlay?.width > 0 ? Math.max(0, (Controls.Overlay.overlay.width - 2 * margins) / Desktop.uiScale) : Theme.font.normal * 24)
    height: Math.min(Controls.Overlay.overlay?.height > 0 ? Controls.Overlay.overlay.height / Desktop.uiScale * 0.6 : 480, list.bodyHeight + 2 * padding)
    x: parent ? (Api.rtl ? 0 : parent.width - width) : 0
    y: Store.config.playerBarPosition === "PLAYER_BAR_POSITION_TOP" ? (parent ? parent.height : 0) + margins : -height - margins

    enter: Transition {
        NumberAnimation {
            property: "scale"
            from: (Theme.material ? 0.94 : 0.97) * Desktop.uiScale
            to: Desktop.uiScale
            duration: Theme.anim.fastSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastSpatial
        }
        NumberAnimation {
            property: "opacity"
            from: 0
            to: 1
            duration: Theme.anim.fastEffects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
    }
    exit: Transition {
        NumberAnimation {
            property: "scale"
            to: 0.97 * Desktop.uiScale
            duration: Theme.anim.fastSpatial
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.standardAccel
        }
        NumberAnimation {
            property: "opacity"
            to: 0
            duration: Theme.anim.fastEffects
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.curve.fastEffects
        }
    }

    background: Rectangle {
        radius: Theme.material ? Theme.corner(24) : Theme.rounding.large
        color: Theme.surfaceContainerHigh
        border.width: 1
        border.color: Theme.alpha(Theme.outlineVariant, Theme.material ? 0.35 : 0.6)
    }

    property bool remote: false
    readonly property OutputDevices outputs: OutputDevices {}
    readonly property var route: Store.output
    readonly property bool wireless: ["OUTPUT_KIND_AIR_PLAY", "OUTPUT_KIND_NETWORK", "OUTPUT_KIND_BLUETOOTH", "OUTPUT_KIND_CAST"].includes(route?.kind)
    readonly property bool canPlayOn: Store.connected && (!!route || (!!Store.activeSource?.authenticated && !!Store.capabilities.externalDevices)
        || (Hub.signedIn && !!Store.config[Hub.remoteSetting]))
    readonly property string contextKey: JSON.stringify([Store.sourceId, Store.activeSource?.authenticated,
        Store.capabilities.externalDevices, Hub.status?.hubUrl, Hub.status?.user?.id, Hub.signedIn, Store.config[Hub.remoteSetting]])
    property var targets: []
    property bool reading: false
    property string failure
    property var selecting: null
    property int serial: 0
    readonly property string selected: selecting ?? targets.find(device => device.active)?.id ?? ""
    readonly property int deviceCount: popup.remote ? popup.targets.length : popup.outputs.devices.length

    property var pairing: null
    property bool pending: false
    property string pairError

    function pair(device, code) {
        if (!device || pending) return
        const mine = ++serial
        const context = contextKey
        pairing = device
        list.contentY = 0
        pending = true
        pairError = ""
        pin.text = ""
        outputs.pair(device.id, code, () => {
            if (!popup || serial !== mine || contextKey !== context) return
            pending = false
            if (code === undefined) {
                pin.focusInput()
            } else {
                pairing = null
                selectTarget(device.id)
            }
        }, error => {
            if (!popup || serial !== mine || contextKey !== context) return
            pending = false
            pairError = error.message || Api.t("settings_read_failed")
        })
    }
    function cancelPairing() {
        if (!pairing) return
        ++serial
        pairing = null
        pending = false
        pairError = ""
        pin.text = ""
    }

    function refresh() {
        const mine = ++serial
        reading = true
        failure = ""
        Api.call("GetExternalDevices", { sourceId: Store.sourceId }, reply => {
            if (!popup || serial !== mine) return
            targets = reply.devices || []
            reading = false
            selecting = null
        }, error => {
            if (!popup || serial !== mine) return
            targets = []
            selecting = null
            failure = error.message || Api.t("settings_read_failed")
            reading = false
        })
    }
    function selectTarget(id) {
        const mine = ++serial
        selecting = id
        reading = true
        const request = { sourceId: Store.sourceId }
        if (id) request.deviceId = id
        const finish = error => {
            if (!popup || serial !== mine) return
            if (error) Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            refresh()
        }
        Api.call("SelectExternalDevice", request, () => finish(null), finish)
    }
    function chooseOutput(id) {
        if (outputs.chosen !== id)
            Store.setConfig("outputDevice", id ? { value: id } : {})
        else if (Store.externalDevice || (route && !route.systemDefault && !outputs.devices.some(device => device.id === route.id)))
            selectTarget("")
        close()
    }
    function show(anchor, playOn) {
        cancelPairing()
        Nav.pane = ""
        parent = anchor
        remote = playOn
        list.contentY = 0
        if (remote) refresh()
        else outputs.refresh()
        open()
    }
    function invalidate() {
        cancelPairing()
        ++serial
        targets = []
        selecting = null
        if (!visible) return
        if (remote ? !canPlayOn : !route) close()
        else if (remote) refresh()
    }
    onContextKeyChanged: if (visible) Qt.callLater(invalidate)
    onCanPlayOnChanged: if (!canPlayOn && remote) close()
    onRouteChanged: if (!route && !remote) close()
    onAboutToHide: cancelPairing()
    readonly property PopupCount counter: PopupCount { shown: popup.visible }

    component Device: ListItem {
        id: row
        accessibleDescription: subtitle
        visible: !popup.pairing
        enabled: !popup.remote || !popup.reading
        segmented: true
        Layout.fillWidth: true
        trailing: Icon {
            name: "check"
            visible: row.highlighted
            color: Theme.m3onSecondaryContainer
            size: Theme.font.larger
        }
    }
    contentItem: ScrollPage {
        id: list
        LayoutMirroring.enabled: Api.rtl
        LayoutMirroring.childrenInherit: true
        gap: Theme.material ? 2 : Theme.unit
        topPadding: 0
        scrollEdges.surface: Theme.surfaceContainerHigh
        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: Theme.spacing.normal
            visible: !!popup.pairing
            spacing: Theme.spacing.normal
            AppText {
                id: prompt
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: Api.t("output_pair_prompt", { device: popup.pairing?.name || "" })
            }
            TextInputField {
                id: pin
                objectName: "pairCode"
                Layout.fillWidth: true
                visible: !popup.pending && !popup.pairError
                accessibleName: prompt.text
                validator: RegularExpressionValidator { regularExpression: /[0-9]+/ }
                inputMethodHints: Qt.ImhDigitsOnly
                onAccepted: if (!submit.disabled) submit.clicked()
            }
            Loading {
                Layout.alignment: Qt.AlignHCenter
                visible: popup.pending
            }
            AppText {
                Layout.fillWidth: true
                visible: !!text
                text: popup.pairError
                wrapMode: Text.Wrap
                color: Theme.error
            }
            GridLayout {
                Layout.fillWidth: true
                columns: cancel.implicitWidth + submit.implicitWidth + columnSpacing <= width ? 2 : 1
                TextButton {
                    id: cancel
                    objectName: "cancelPair"
                    kind: "text"
                    text: Api.t("cancel")
                    onClicked: popup.cancelPairing()
                }
                TextButton {
                    id: submit
                    objectName: "submitPair"
                    Layout.fillWidth: true
                    text: Api.t(popup.pairError ? "output_pair_new_code" : "output_pair")
                    disabled: popup.pending || (!popup.pairError && !/^[0-9]+$/.test(pin.text))
                    onClicked: if (!disabled) popup.pair(popup.pairing, popup.pairError ? undefined : pin.text)
                }
            }
        }
        AppText {
            visible: !popup.pairing
            Layout.fillWidth: true
            Layout.margins: Theme.spacing.normal
            text: Api.t(popup.remote ? "external_play_on" : "output_device")
            font.weight: Font.DemiBold
            color: Theme.primaryText
        }
        Device {
            objectName: "defaultRoute"
            first: true
            last: popup.deviceCount === 0
            title: Api.t(popup.remote ? "external_this_app" : "output_device_system_default")
            subtitle: !popup.remote && popup.route?.systemDefault ? popup.route.name : ""
            icon: popup.remote ? "note" : popup.outputs.icon(subtitle ? popup.route?.kind : "")
            highlighted: popup.remote ? !popup.selected : !popup.outputs.chosen
            onClicked: popup.remote ? popup.selectTarget("") : popup.chooseOutput("")
        }
        Repeater {
            model: popup.remote ? popup.targets : popup.outputs.devices
            delegate: Device {
                required property var modelData
                required property int index
                objectName: "route." + modelData.id
                first: false
                last: index === popup.deviceCount - 1
                title: modelData.name
                subtitle: !popup.remote ? "" : modelData.pairing ? Api.t("output_pair_required") : modelData.kind || ""
                icon: !popup.remote ? popup.outputs.icon(modelData.kind)
                    : modelData.output ? popup.outputs.icon(modelData.output) : Api.glyph(modelData.icon, "speaker")
                highlighted: modelData.id === (popup.remote ? popup.selected : popup.outputs.chosen)
                onClicked: {
                    if (!popup.remote) popup.chooseOutput(modelData.id)
                    else if (modelData.pairing) popup.pair(modelData)
                    else popup.selectTarget(modelData.id)
                }
            }
        }
        Loading {
            Layout.alignment: Qt.AlignHCenter
            visible: !popup.pairing && (popup.remote ? popup.reading : popup.outputs.loading)
        }
        AppText {
            Layout.fillWidth: true
            Layout.margins: Theme.spacing.normal
            text: popup.remote ? popup.failure : popup.outputs.failure
            visible: !!text
            wrapMode: Text.Wrap
            color: Theme.error
        }
        TextButton {
            objectName: "retryRoutes"
            visible: !!(popup.remote ? popup.failure : popup.outputs.failure)
            text: Api.t("retry")
            onClicked: popup.remote ? popup.refresh() : popup.outputs.refresh()
        }
        ListItem {
            Layout.fillWidth: true
            Layout.topMargin: Theme.material ? Theme.spacing.small : 0
            segmented: true
            first: true
            last: true
            visible: !popup.remote && Qt.platform.os === "osx"
            title: Api.t("mac_airplay_and_sound_settings")
            icon: "open_new"
            onClicked: {
                popup.close()
                Qt.openUrlExternally("x-apple.systempreferences:com.apple.Sound-Settings.extension")
            }
        }
    }
}
