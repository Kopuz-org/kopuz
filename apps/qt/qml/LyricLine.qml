pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Effects

Item {
    id: row
    required property var line
    required property real size
    required property real now
    required property int distance
    required property color accent
    required property bool paired
    signal selected()
    readonly property bool lit: now >= line.startMs && now < line.until
    readonly property bool wipe: lit && line.chunks.length > 1
    readonly property bool backing: !!line.background
    readonly property bool opposite: !!line.oppositeTurn
    readonly property int alignment: opposite ? Text.AlignRight : paired ? Text.AlignLeft : Text.AlignHCenter
    readonly property real depth: !Store.config.lyricsDepthBlur || lit || hover.hovered || press.activeFocus
        ? 0 : (Store.config.lyricsDepthBlurStrength ?? 100) / 100
    readonly property real inset: Theme.spacing.large + (paired && backing ? Theme.spacing.large : 0)
    implicitHeight: body.implicitHeight + (backing ? Theme.unit : Theme.spacing.normal)

    Column {
        id: body
        width: Math.max(0, row.width - 2 * row.inset)
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.verticalCenter: parent.verticalCenter
        spacing: Theme.unit
        opacity: (row.backing ? 0.8 : 1) * (1 - Math.min(0.35, row.distance * 0.06) * Math.min(1, row.depth))
        layer.enabled: GraphicsInfo.api !== GraphicsInfo.Software && row.depth > 0 && row.distance > 0
        layer.effect: MultiEffect {
            blurEnabled: true
            blurMax: 16
            blur: Math.min(1, row.depth * row.distance / 8)
        }
        Item {
            visible: !row.line.interlude
            width: body.width
            height: words.contentHeight
            Words {
                id: words
                objectName: "lyricText"
                color: row.lit && !row.wipe ? row.accent : hover.hovered ? Theme.m3onSurface : Theme.m3onSurfaceVariant
            }
            Loader {
                active: row.wipe
                anchors.fill: parent
                sourceComponent: Item {
                    id: fill
                    readonly property real cursor: LyricTimeline.cursor(row.line, row.now)
                    // Use the laid-out glyph positions so wrapped and RTL text keep their shaping.
                    readonly property rect edge: { width; height; return words.positionToRectangle(Math.min(words.length, Math.floor(cursor))) }
                    readonly property rect next: words.positionToRectangle(Math.min(words.length, Math.ceil(cursor)))
                    readonly property bool rtl: { words.text; return words.isRightToLeft(0, words.length) }
                    readonly property real stop: edge.x + (cursor % 1) * ((edge.y === next.y ? next.x : rtl ? 0 : width) - edge.x)
                    Item {
                        width: parent.width
                        height: fill.edge.y
                        clip: true
                        Words {}
                    }
                    Item {
                        x: fill.rtl ? fill.stop : 0
                        y: fill.edge.y
                        width: fill.rtl ? parent.width - x : fill.stop
                        height: fill.edge.height
                        clip: true
                        Words { x: -parent.x; y: -parent.y }
                    }
                }
            }
        }
        AppText {
            visible: !!row.line.romanized
            width: body.width
            horizontalAlignment: row.alignment
            text: row.line.romanized || ""
            wrapMode: Text.Wrap
            color: Theme.m3onSurfaceVariant
            font.pixelSize: row.size * (row.backing ? 0.56 : 0.72)
        }
        Row {
            visible: !!row.line.interlude
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: Theme.spacing.small
            Icon { name: "note"; size: row.size; color: row.lit ? row.accent : Theme.m3onSurfaceVariant }
            LinearProgress {
                anchors.verticalCenter: parent.verticalCenter
                width: Math.min(body.width / 2, row.size * 5)
                value: row.line.interlude ? Math.max(0, Math.min(1, (row.now - row.line.startMs) / (row.line.endMs - row.line.startMs))) : 0
            }
        }
    }

    component Words: TextEdit {
        width: body.width
        text: row.line.text
        font.family: Theme.interfaceFont
        font.pixelSize: row.size * (row.backing ? 0.72 : 1)
        font.weight: Theme.weighted(row.backing ? Font.Medium : Font.DemiBold, row.size * (row.backing ? 0.72 : 1))
        font.italic: row.opposite && !row.backing
        color: row.accent
        horizontalAlignment: row.alignment
        wrapMode: TextEdit.Wrap
        textFormat: TextEdit.PlainText
        readOnly: true
        activeFocusOnPress: false
        activeFocusOnTab: false
        selectByMouse: false
        Accessible.ignored: true
    }
    HoverHandler { id: hover }
    StateLayer {
        id: press
        label: row.line.text || Api.clock(row.line.startMs)
        disabled: !Store.canSeek
        radius: Theme.rounding.small
        onActivated: row.selected()
    }
}
