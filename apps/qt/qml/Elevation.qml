import QtQuick
import QtQuick.Effects

// Material's level 2 and 3 shadows. The software renderer has no effects, so it keeps the outline.
Rectangle {
    id: surface
    property int level: 2
    readonly property bool shaded: Theme.material && GraphicsInfo.api !== GraphicsInfo.Software
    border.width: shaded ? 0 : 1
    border.color: Theme.alpha(Theme.outlineVariant, 0.6)
    layer.enabled: shaded
    layer.effect: MultiEffect {
        shadowEnabled: true
        shadowColor: Theme.shadow
        shadowOpacity: 0.3
        blurMax: 16
        shadowBlur: surface.level > 2 ? 0.9 : 0.6
        shadowVerticalOffset: surface.level > 2 ? 4 : 2
    }
}
