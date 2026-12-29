pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

Item {
    id: card
    required property var station
    required property string section
    required property bool pinned
    required property bool ring
    property bool first: true
    property bool last: true
    signal pin()
    signal play(var stream)
    property bool expanded: false
    readonly property var streams: station.streams || []
    readonly property bool narrow: width < Theme.minimumPageWidth || streamRow.implicitWidth > width / 2
    readonly property bool current: Store.queueContext.radio?.stationId === station.id
    readonly property bool connecting: current && Store.opening
    readonly property bool live: current && Store.playing && !Store.opening
    readonly property bool selected: section === "selected"
    readonly property color ink: Theme.material && live ? Theme.m3onSecondaryContainer : Theme.m3onSurface
    readonly property color detail: Theme.material && live ? ink : Theme.m3onSurfaceVariant

    implicitHeight: body.implicitHeight + Theme.spacing.larger * 2 + (Theme.material ? 2 : 0)

    Rectangle {
        id: surface
        anchors.fill: parent
        anchors.bottomMargin: Theme.material ? 2 : 0
        readonly property real outer: Theme.corner(16)
        readonly property real inner: Theme.corner(4)
        readonly property real activeRadius: Theme.corner(16)
        readonly property real pressedRadius: Theme.corner(16)
        radius: !Theme.material ? Theme.rounding.large : card.live ? activeRadius : inner
        topLeftRadius: !Theme.material ? radius : area.pressed ? pressedRadius : card.live ? activeRadius : card.first ? outer : inner
        topRightRadius: topLeftRadius
        bottomLeftRadius: !Theme.material ? radius : area.pressed ? pressedRadius : card.live ? activeRadius : card.last ? outer : inner
        bottomRightRadius: bottomLeftRadius
        color: Theme.material
            ? (card.live ? Theme.secondaryContainer : Theme.surfaceContainer)
            : (card.live ? Theme.surfaceContainerHigh : Theme.surfaceContainerLow)
        border.width: Desktop.keyboardNavigation && card.ring ? Theme.unit / 2 : 0
        border.color: Theme.primaryText
        Behavior on color {
            ColorAnimation {
                duration: Theme.anim.effects
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.effects
            }
        }
        Behavior on radius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on topLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        Behavior on bottomLeftRadius {
            NumberAnimation {
                duration: Theme.anim.fastSpatial
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.curve.fastSpatial
            }
        }
        StateLayer {
            id: area
            label: title.text
            radius: surface.radius
            color: card.ink
            disabled: !card.streams.length
            focusable: false
            Accessible.selected: card.live
            onActivated: card.play(card.streams[0])
        }
    }
    component Caption: AppText {
        id: caption
        Layout.fillWidth: true
        elide: Text.ElideRight
        color: card.detail
        HoverHandler { id: hover }
        Tooltip { text: caption.text; shown: hover.hovered && caption.truncated }
    }
    component Stream: Chip {
        id: stream
        required property var modelData
        text: Api.label(modelData.name) || Api.t("play")
        onClicked: card.play(modelData)
        HoverHandler { id: hover }
        Tooltip { shown: hover.hovered; text: stream.text }
    }
    ColumnLayout {
        id: body
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: Theme.material ? -1 : 0
        anchors.margins: Theme.spacing.larger
        spacing: Theme.spacing.normal
        RowLayout {
            Layout.fillWidth: true
            spacing: Theme.spacing.larger
            Cover {
                Layout.preferredHeight: Theme.toolbarButton + Theme.spacing.larger
                Layout.preferredWidth: Layout.preferredHeight
                artwork: card.station.artwork || null
                radius: Theme.material ? Theme.corner(8) : Theme.rounding.normal
                icon: "radio"
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: Theme.unit
                RowLayout {
                    Layout.fillWidth: true
                    Caption {
                        id: title
                        text: Api.label(card.station.name)
                        color: card.live && !Theme.material ? Theme.primaryText : card.ink
                        font.weight: Theme.weighted(card.live && Theme.material ? Font.Bold : Font.DemiBold, Theme.font.larger)
                        font.pixelSize: Theme.font.larger
                    }
                    Rectangle {
                        visible: card.live
                        color: Theme.material ? Theme.primary : "transparent"
                        radius: Theme.material ? Theme.corner(height / 2) : 0
                        implicitWidth: liveLabel.implicitWidth + (Theme.material ? 14 : 0)
                        implicitHeight: liveLabel.implicitHeight + (Theme.material ? 4 : 0)
                        AppText {
                            id: liveLabel
                            anchors.centerIn: parent
                            text: Api.t("radio_live")
                            color: Theme.material ? Theme.m3onPrimary : Theme.primaryText
                            font.pixelSize: Theme.material ? Theme.font.smaller : Theme.font.normal
                            font.weight: Theme.weighted(Font.Bold, Theme.material ? Theme.font.smaller : Theme.font.normal)
                        }
                    }
                    Loading {
                        visible: card.connecting
                        size: Theme.navIcon
                        HoverHandler { id: connectingHover }
                        Tooltip { text: Api.t("radio_connecting"); shown: connectingHover.hovered }
                    }
                }
                Caption {
                    visible: !!text
                    font.pixelSize: Theme.font.smaller
                    text: Api.label(card.station.description)
                }
                Caption {
                    visible: !!text
                    text: (card.station.tags || []).slice(0,2).join(" · ")
                    font.pixelSize: Theme.font.small
                }
            }
            LayoutItemProxy { visible: !card.narrow; target: streamRow }
            IconButton {
                objectName: "stationPin"
                visible: card.section !== "server"
                icon: card.selected ? "delete" : card.pinned ? "check" : "add"
                kind: Theme.material ? (card.pinned && !card.selected ? "filled" : "tonal") : (card.selected ? "standard" : "outlined")
                iconColor: Theme.material && card.pinned && !card.selected ? Theme.m3onPrimary : card.pinned && !card.selected ? Theme.success : card.detail
                size: Theme.toolbarButton
                tip: Api.t(card.pinned ? "radio_unpin" : "radio_pin")
                onClicked: card.pin()
            }
        }
        LayoutItemProxy { visible: card.narrow; target: streamRow }
        Flow {
            id: streamGrid
            visible: card.expanded
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            spacing: Theme.spacing.small
            Repeater {
                model: card.expanded ? card.streams : []
                delegate: Stream { width: Math.min(implicitWidth,streamGrid.width) }
            }
        }
    }
    RowLayout {
        id: streamRow
        spacing: Theme.spacing.small
        IconButton {
            visible: card.streams.length <= 1
            icon: "play"
            kind: Theme.material && card.live ? "filled" : "tonal"
            size: Theme.toolbarButton
            disabled: !card.streams.length
            tip: Api.t(disabled ? "radio_no_streams" : "play")
            onClicked: card.play(card.streams[0])
            HoverHandler { id: noStreams; enabled: !card.streams.length }
            Tooltip { text: Api.t("radio_no_streams"); shown: noStreams.hovered }
        }
        Repeater {
            model: card.expanded || card.streams.length < 2 ? [] : card.streams.length === 2 ? card.streams : card.streams.slice(0,1)
            delegate: Stream {
                Layout.maximumWidth: Math.max(Theme.toolbarButton, (card.width - Theme.spacing.extraLarge * 2) / 2)
            }
        }
        Chip {
            objectName: "moreStreams"
            visible: card.streams.length > 2
            text: card.expanded ? "" : "+" + (card.streams.length - 1)
            icon: card.expanded ? "expand_more" : ""
            rotation: card.expanded ? 180 : 0
            Accessible.name: moreTip.text
            onClicked: card.expanded = !card.expanded
            HoverHandler { id: moreHover }
            Tooltip {
                id: moreTip
                text: card.expanded ? Api.t("radio_fewer_streams") : Api.t("radio_more_streams", {count:card.streams.length})
                shown: moreHover.hovered
            }
        }
    }
}
