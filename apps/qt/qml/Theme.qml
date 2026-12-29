pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick
import Kopuz

Item {
    id: theme
    visible: false

    readonly property string activeBase: {
        if (forced)
            return UiPrefs.customStyles[forced]?.base || forced
        if (UiPrefs.activeStyle)
            return UiPrefs.activeStyle.base || "kopuz"
        return UiPrefs.builtinStyleKey
    }
    readonly property bool material: activeBase === "material"
    readonly property bool sectioned: activeBase === "vaxry"
    readonly property bool kopuz: !material && !sectioned
    readonly property real trackHeight: sectioned || UiPrefs.compact ? 44 : 56
    readonly property real trackImage: sectioned ? 32 : UiPrefs.compact ? 34 : 40
    readonly property real heroSize: sectioned ? 176 : 232
    readonly property real playerHeight: sectioned ? 64 : 84
    readonly property string styleValue: UiPrefs.activeStyle ? "custom:" + UiPrefs.activeStyle.id : (Store.config.uiStyle || "UI_STYLE_NORMAL")
    readonly property var styles: [
        { value: "UI_STYLE_NORMAL", label: Api.t("ui_style_kopuz") },
        { value: "UI_STYLE_VAXRY", label: Api.t("ui_vaxry") },
        { value: "UI_STYLE_MATERIAL3", label: Api.t("qt_material") }
    ].concat(UiPrefs.customStyleList.map(style => ({
        value: "custom:" + style.id,
        label: style.name || style.id
    })))
    function selectStyle(value) {
        if (Store.lockFor("uiStyle") || UiPrefs.locked("customStyle"))
            return
        if (String(value).startsWith("custom:")) {
            UiPrefs.set("customStyle", String(value).slice(7))
            return
        }
        if (UiPrefs.configuredStyle)
            UiPrefs.set("customStyle", "")
        if (Store.config.uiStyle !== value)
            Store.setConfig("uiStyle", value)
    }
    property string forced: ""
    readonly property string themeName: Store.config.theme || "default"
    readonly property string source: {
        if (!Store.lockFor("theme") && UiPrefs.values.themeSource !== "style")
            return UiPrefs.values.themeSource
        if (themeName === "live")
            return "live"
        if (themeName === "album-art")
            return "gradient"
        if (themeName === "system")
            return "cover"
        return material && !Store.lockFor("theme") ? "cover" : "palette"
    }
    readonly property bool system: source === "desktop"
    readonly property bool supportsBackdrop: source !== "live" && source !== "desktop"
    readonly property bool backdrop: supportsBackdrop && (!!Store.config.coverArtBackground || !!Store.config.customBackgroundPath)
    readonly property var families: Qt.fontFamilies()
    readonly property string materialFont: (Desktop.mac ? ["Roboto Flex", "Roboto"] : ["Roboto Flex", "Roboto", "Noto Sans", "Segoe UI", "Helvetica Neue", "DejaVu Sans"])
        .find(name => families.includes(name)) || Desktop.family
    readonly property string preferredFamily: UiPrefs.values.font.toLowerCase()
    readonly property string namedFont: preferredFamily ? families.find(name => name.toLowerCase() === preferredFamily) || "" : ""
    readonly property string interfaceFont: namedFont || loadedFont.name || (material && !system ? materialFont : Desktop.family)

    FontLoader {
        id: loadedFont
        source: Api.fileUrl(Store.config.customFontPath)
        onStatusChanged: if (status === FontLoader.Error) Store.raise(Api.t("interface_font_load_failed"), "NOTICE_LEVEL_ERROR")
    }

    readonly property string accentMode: UiPrefs.values.accent === "auto" ? (source === "cover" ? "on" : "off") : UiPrefs.values.accent
    readonly property bool followsCover: accentMode === "on" || (accentMode === "sheet" && Nav.nowPlaying)
    readonly property string livePath: Store.config.liveThemePath || ""
    property var liveColors: null
    property int paletteRequest: 0
    property string paletteFile: ""
    property string paletteError: ""
    readonly property string paletteStatus: {
        if (paletteError === "unrecognized")
            return Api.t("qt_no_colors", { path: paletteFile })
        if (paletteError === "malformed")
            return Api.t("qt_json", { path: paletteFile })
        if (paletteError)
            return Api.t("qt_read", { path: paletteFile })
        return paletteFile || livePath
    }

    readonly property bool live: source === "live"
    onLivePathChanged: {
        liveColors = null
        paletteFile = ""
        paletteError = ""
        if (live)
            schedulePalette()
    }
    onLiveChanged: schedulePalette()
    onDarkChanged: if (live) schedulePalette()
    function schedulePalette() {
        ++paletteRequest
        Qt.callLater(watchPalette)
    }
    function watchPalette() {
        Daemon.watchPalette(livePath, dark, live ? paletteRequest : 0)
    }
    Connections {
        target: Daemon
        function onPaletteRead(request, path, colors, error) {
            // A result from a previous file may already be queued on the GUI thread.
            if (!theme.live || request !== theme.paletteRequest)
                return
            theme.paletteFile = path
            theme.paletteError = error
            if (colors)
                theme.liveColors = JSON.parse(colors)
        }
    }

    property bool easing: false
    readonly property bool still: !!Store.config.reduceAnimations || UiPrefs.values.motion === "off"
    readonly property bool reduced: Desktop.reducedMotion || UiPrefs.values.motion === "reduced"
    readonly property bool spatial: !still && !reduced
    Component.onCompleted: {
        washTo = washTarget
        settle.start()
        if (live) schedulePalette()
    }
    Timer {
        id: settle
        interval: 1500
        onTriggered: theme.easing = true
    }

    readonly property bool gradient: source === "gradient"
    readonly property string ambient: gradient ? "full" : accentMode === "on" ? UiPrefs.values.ambient : "off"
    readonly property color washTarget: ambient !== "off" && coverPalette ? coverPalette.source : "transparent"
    property color washFrom: "transparent"
    property color washTo: "transparent"
    property real washProgress: 1
    readonly property color wash: {
        if (!washFade.running)
            return washTo
        const t = washProgress
        return Qt.rgba(
            washFrom.r + (washTo.r - washFrom.r) * t,
            washFrom.g + (washTo.g - washFrom.g) * t,
            washFrom.b + (washTo.b - washFrom.b) * t,
            washFrom.a + (washTo.a - washFrom.a) * t)
    }
    onSpatialChanged: if (!spatial) washFade.stop()
    onWashTargetChanged: {
        const previous = wash
        washFade.stop()
        washTo = washTarget
        if (easing && spatial && !Qt.colorEqual(previous, washTo)) {
            washFrom = previous
            washProgress = 0
            washFade.start()
        }
    }
    NumberAnimation {
        id: washFade
        target: theme
        property: "washProgress"
        from: 0
        to: 1
        duration: theme.anim.slowEffects
        easing.type: Easing.BezierSpline
        easing.bezierCurve: theme.curve.effects
    }
    readonly property var artwork: (gradient || followsCover) && Store.track ? Store.track.artwork || null : null
    property var coverPalette: null
    readonly property string appearance: Store.lockFor("theme") ? "style" : UiPrefs.values.appearance
    readonly property bool dark: appearance === "dark" || (appearance !== "light" && Desktop.dark)
    readonly property var coverScheme: {
        const modes = material && coverPalette?.tonal || coverPalette
        return modes ? (dark ? modes.dark : modes.light) : null
    }
    readonly property bool animateCover: easing && spatial && followsCover && source === "cover"
    property var coverFrom: null
    property var coverTo: null
    property real coverProgress: 1
    readonly property var displayedCover: {
        if (!coverFade.running)
            return coverTo
        const t = coverProgress
        const colors = {}
        for (const role in coverTo) {
            const from = coverFrom[role]
            const to = coverTo[role]
            colors[role] = from && from !== to ? mix(from, to, t) : to
        }
        return colors
    }
    onAnimateCoverChanged: if (!animateCover) coverFade.stop()
    onCoverSchemeChanged: {
        const previous = displayedCover
        coverFade.stop()
        coverTo = legible(coverScheme) ? coverScheme : null
        if (animateCover && previous && coverTo
            && (Qt.color(previous.surface).hslLightness < 0.5) === (Qt.color(coverTo.surface).hslLightness < 0.5)
            && Object.keys(coverTo).some(role => previous[role] !== coverTo[role])) {
            coverFrom = previous
            coverProgress = 0
            coverFade.start()
        }
    }
    NumberAnimation {
        id: coverFade
        target: theme
        property: "coverProgress"
        from: 0
        to: 1
        duration: theme.anim.slowEffects
        easing.type: Easing.BezierSpline
        easing.bezierCurve: theme.curve.effects
    }

    readonly property var copper: JSON.parse(Daemon.copperPalette())
    property var preview: null
    function resolveScheme(cover, tintWash) {
        if (preview) return kopuzScheme(preview)
        if (source === "cover") {
            if (cover)
                return cover
            if (themeName === "system" || UiPrefs.values.themeSource === "cover")
                return dark ? copper.dark : copper.light
            return dark ? ({}) : Palettes.materialLight
        }
        if (gradient) {
            const base = Palettes.named[appearance === "style" || dark ? "default" : "default-light"]
            return kopuzScheme(tintWash.a ? Object.assign({}, base, {
                bg: tint(base.bg, tintWash, 0.06), raised: tint(base.raised, tintWash, 0.1)
            }) : base)
        }
        if (system)
            return desktopScheme(Desktop.colors, dark)
        const palette = live ? Palettes.merge(liveColors?.vars) : Palettes.get(themeName)
        if (appearance === "style" || (Qt.color(palette.bg).hslLightness < 0.5) === dark) {
            const colors = kopuzScheme(palette)
            return live && material && liveColors ? Object.assign(colors, liveColors.roles) : colors
        }
        const base = Palettes.named[dark ? "default" : "default-light"]
        return kopuzScheme(Object.assign({}, base, { accent: palette.accent, highlight: palette.highlight }))
    }
    readonly property var scheme: resolveScheme(displayedCover, wash)
    readonly property var settledScheme: resolveScheme(coverTo, washTo)
    onArtworkChanged: {
        if (artwork)
            paletteDelay.restart()
        else {
            paletteDelay.stop()
            coverPalette = null
        }
    }
    Timer {
        id: paletteDelay
        interval: 150
        onTriggered: {
            const ref = theme.artwork
            if (ref)
                Api.palette(ref, palette => {
                    if (theme.artwork === ref)
                        theme.coverPalette = palette
                })
        }
    }

    function desktopScheme(palette, dark) {
        // A portal may supply the preference without a matching platform palette.
        const matched = (palette.window.hslLightness < 0.5) === dark
        const base = Desktop.gnome ? (dark
            ? { bg: "#222226", raised: "#2e2e32", text: "#ffffff", danger: "#c01c28" }
            : { bg: "#fafafb", raised: "#ffffff", text: "#2e2e32", danger: "#c01c28" })
            : Desktop.plasma ? (dark
                ? { bg: "#31363b", raised: "#1b1e20", text: "#eff0f1", danger: "#da4453" }
                : { bg: "#eff0f1", raised: "#ffffff", text: "#232629", danger: "#da4453" })
            : Palettes.named[dark ? "default" : "default-light"]
        const bg = matched ? palette.window : base.bg
        const ink = matched ? palette.windowText : base.text
        const raised = matched && (palette.base.hslLightness < 0.5) === dark ? palette.base : base.raised
        const accent = Desktop.accent(palette)
        const selection = mix(bg, accent, dark ? 0.30 : 0.16)
        const result = kopuzScheme({
            bg, raised, text: ink, accent, "accent-alt": accent,
            "text-muted": mix(bg, ink, 0.72), "accent-deep": selection, "accent-soft": ink,
            surface: mix(bg, ink, 0.55), highlight: accent, "highlight-dark": selection, danger: base.danger
        })
        result.secondaryContainer = selection
        result.onPrimary = Desktop.gnome ? "white" : palette.highlightedText
        // GNOME's light view and window colors match, which leaves M3's tonal containers flat.
        // Light M3 containers step toward on-surface instead.
        if (material && !dark && contrast(result.surface, result.surfaceContainer) < 1.05)
            Object.assign(result, {
                surfaceContainerLow: mix(bg, ink, 0.03), surfaceContainer: mix(bg, ink, 0.05),
                surfaceContainerHigh: mix(bg, ink, 0.08), surfaceContainerHighest: mix(bg, ink, 0.11)
            })
        return result
    }

    function contrast(a, b) {
        const linear = x => x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4)
        const light = c => 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
        const x = light(Qt.color(a))
        const y = light(Qt.color(b))
        return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
    }

    function legible(colors) {
        if (!colors)
            return false
        const pairs = [
            ["onSurface", "surface"], ["onSurface", "surfaceContainer"],
            ["onSurfaceVariant", "surfaceContainerLow"], ["onSurfaceVariant", "surfaceContainer"],
            ["onPrimary", "primary"], ["onPrimaryContainer", "primaryContainer"],
            ["onSecondaryContainer", "secondaryContainer"], ["primary", "surface"]
        ]
        return pairs.every(([ink, fill]) => colors[ink] && colors[fill]
            && contrast(colors[ink], colors[fill]) >= 4.5)
    }

    function mix(from, to, amount) {
        const a = Qt.color(from)
        const b = Qt.color(to)
        return Qt.rgba(a.r + (b.r - a.r) * amount, a.g + (b.g - a.g) * amount, a.b + (b.b - a.b) * amount, 1)
    }

    function readable(ink, fill, minimum = 4.5) {
        if (contrast(ink, fill) >= minimum)
            return ink
        const end = contrast("white", fill) > contrast("black", fill) ? "white" : "black"
        let lo = 0, hi = 1
        for (let i = 0; i < 10; ++i) {
            const mid = (lo + hi) / 2
            if (contrast(mix(ink, end, mid), fill) < minimum + 0.05)
                lo = mid
            else
                hi = mid
        }
        return mix(ink, end, hi)
    }

    function inkOn(fill, colors) {
        return contrast(colors.bg, fill) >= 4.5 ? colors.bg : contrast("black", fill) > contrast("white", fill) ? "black" : "white"
    }

    function kopuzScheme(c) {
        const bg = c.bg
        const raised = (Qt.color(bg).hslLightness < 0.5) === (Qt.color(c.raised).hslLightness < 0.5) ? c.raised : bg
        const text = c.text
        return {
            primary: c.accent, onPrimary: inkOn(c.accent, c),
            primaryContainer: c["accent-deep"], onPrimaryContainer: c["accent-soft"],
            secondary: c["text-muted"], onSecondary: bg,
            secondaryContainer: material ? mix(raised, c.accent, Qt.color(bg).hslLightness < 0.5 ? 0.24 : 0.16) : mix(raised, text, 0.1), onSecondaryContainer: text,
            tertiary: c.highlight, onTertiary: inkOn(c.highlight, c),
            tertiaryContainer: c["highlight-dark"], onTertiaryContainer: text,
            error: c.danger, onError: inkOn(c.danger, c),
            errorContainer: mix(bg, c.danger, 0.3), onErrorContainer: text,
            surface: bg, surfaceDim: bg, surfaceBright: mix(raised, text, 0.14),
            onSurface: text, onSurfaceVariant: c["text-muted"],
            surfaceContainerLowest: bg, surfaceContainerLow: raised,
            surfaceContainer: Qt.colorEqual(bg, raised) ? raised : mix(raised, text, material ? 0.04 : 0.03),
            surfaceContainerHigh: mix(raised, text, material ? 0.08 : 0.06),
            surfaceContainerHighest: mix(raised, text, material ? 0.12 : 0.1),
            outline: c.surface, outlineVariant: mix(bg, text, 0.12),
            inverseSurface: text, inverseOnSurface: bg, inversePrimary: c["accent-alt"]
        }
    }

    // Hyprland only: its active border color stands in for the accent when asked to.
    readonly property string hyprAccent: Hyprland.available && UiPrefs.values.hyprAccent ? Hyprland.accent : ""
    readonly property color textGround: contrast(surface, scheme.onSurface || "#e6e0e9") < contrast(surfaceContainerHighest, scheme.onSurface || "#e6e0e9")
        ? surface : surfaceContainerHighest
    readonly property color artworkAccent: coverPalette && coverPalette.chroma >= 15
        ? (surface.hslLightness < 0.5 ? coverPalette.dark.primary : coverPalette.light.primary) : "transparent"
    readonly property bool useArtworkAccent: !preview && followsCover && source !== "cover" && artworkAccent.a
        && contrast(artworkAccent, surface) >= 3
    readonly property color accent: preview ? scheme.primary : UiPrefs.values.accentColor || hyprAccent || (useArtworkAccent ? artworkAccent : scheme.primary || "#d0bcff")
    property color animatedAccent: accent
    property color primary: !preview && spatial && followsCover && source !== "cover" ? animatedAccent : accent
    readonly property color primaryText: readable(primary, textGround)
    readonly property color primaryIndicator: readable(primary, textGround, 3)
    property color m3onPrimary: contrast(scheme.onPrimary || "#381e72", primary) >= 4.5
        ? scheme.onPrimary || "#381e72" : inkOn(primary, { bg: "black" })
    property color primaryContainer: useArtworkAccent || (!preview && (UiPrefs.values.accentColor || hyprAccent))
        ? mix(surface, primary, surface.hslLightness < 0.5 ? 0.30 : 0.22) : scheme.primaryContainer || "#4f378b"
    property color m3onPrimaryContainer: readable(scheme.onPrimaryContainer || "#eaddff", primaryContainer)
    property color secondary: scheme.secondary || "#ccc2dc"
    property color m3onSecondary: readable(scheme.onSecondary || "#332d41", secondary)
    property color secondaryContainer: scheme.secondaryContainer || "#4a4458"
    property color m3onSecondaryContainer: readable(scheme.onSecondaryContainer || "#e8def8", secondaryContainer)
    property color tertiary: scheme.tertiary || "#efb8c8"
    property color m3onTertiary: readable(scheme.onTertiary || "#492532", tertiary)
    property color tertiaryContainer: scheme.tertiaryContainer || "#633b48"
    property color m3onTertiaryContainer: readable(scheme.onTertiaryContainer || "#ffd8e4", tertiaryContainer)
    readonly property color warning: readable("#efad42", textGround, 3)
    readonly property color success: readable(surface.hslLightness > 0.5 ? "#2e7d32" : "#7fd37f", textGround)
    readonly property color errorFill: scheme.error || "#f2b8b5"
    property color error: readable(errorFill, textGround)
    property color m3onError: readable(scheme.onError || "#601410", errorFill)
    property color errorContainer: scheme.errorContainer || "#8c1d18"
    property color m3onErrorContainer: readable(scheme.onErrorContainer || "#f9dedc", errorContainer)
    readonly property color chrome: material ? surfaceContainer : surface
    // The tint is part of the surface, so whatever paints over a page matches it.
    // Glow and a backdrop picture vary across the page and are drawn on top of it.
    readonly property bool flat: !backdrop && ambient !== "glow"
    property color surface: washed(scheme.surface || "#141218")
    property color surfaceDim: scheme.surfaceDim || "#141218"
    property color surfaceBright: scheme.surfaceBright || "#3b383e"
    property color m3onSurface: readable(scheme.onSurface || "#e6e0e9", textGround)
    property color m3onSurfaceVariant: readable(scheme.onSurfaceVariant || "#cac4d0", textGround)
    property color surfaceContainerLowest: scheme.surfaceContainerLowest || "#0f0d13"
    property color surfaceContainerLow: scheme.surfaceContainerLow || "#1d1b20"
    property color surfaceContainer: scheme.surfaceContainer || "#211f26"
    property color surfaceContainerHigh: scheme.surfaceContainerHigh || "#2b2930"
    property color surfaceContainerHighest: scheme.surfaceContainerHighest || "#36343b"
    property color outline: readable(scheme.outline || "#938f99", textGround, 3)
    property color outlineVariant: scheme.outlineVariant || "#49454f"
    property color inverseSurface: scheme.inverseSurface || "#e6e0e9"
    property color inverseOnSurface: readable(scheme.inverseOnSurface || "#322f35", inverseSurface)
    property color inversePrimary: readable(scheme.inversePrimary || "#6750a4", inverseSurface)
    property color scrim: scheme.scrim || "#000000"
    property color shadow: scheme.shadow || "#000000"

    function alpha(color, opacity) {
        return Qt.rgba(color.r, color.g, color.b, opacity)
    }

    function washed(base) {
        return flat && wash.a > 0 ? tint(Qt.color(base), wash, 0.12 * wash.a) : base
    }

    function tint(base, over, opacity) {
        return Qt.tint(base, alpha(over, opacity))
    }

    Behavior on animatedAccent {
        enabled: theme.easing && theme.spatial && theme.followsCover && theme.source !== "cover"
        ColorAnimation { duration: 600; easing.type: Easing.BezierSpline; easing.bezierCurve: theme.curve.standard }
    }

    readonly property real desktopRadius: {
        if (UiPrefs.values.cornerRadius >= 0)
            return UiPrefs.values.cornerRadius
        if (material)
            return -1
        if (Hyprland.available && (UiPrefs.values.hyprRounding || system) && Hyprland.rounding >= 0)
            return Hyprland.rounding
        return system ? Desktop.radius : -1
    }
    function corner(fallback) {
        return fallback > 0 && desktopRadius >= 0 ? desktopRadius : fallback
    }
    readonly property Rounding rounding: Rounding {}
    component Rounding: QtObject {
        readonly property real small: theme.desktopRadius >= 0 ? Math.round(theme.desktopRadius * 0.6) : theme.material ? 12 : 6
        readonly property real normal: theme.desktopRadius >= 0 ? theme.desktopRadius : theme.material ? 16 : 8
        readonly property real large: theme.desktopRadius >= 0 ? Math.round(theme.desktopRadius * 1.5) : theme.material ? 28 : 12
        readonly property real extraLarge: theme.desktopRadius >= 0 ? theme.desktopRadius * 2 : theme.material ? 32 : 16
        readonly property real full: 1000
    }

    readonly property real unit: UiPrefs.values.spacingUnit || (system ? Desktop.spacing : 6)
    // Leave room for the cover, title and actions in a detail header.
    readonly property real minimumPageWidth: 560
    readonly property real catalogCoverSize: 300
    readonly property real wideContent: 840
    readonly property real albumSplitWidth: wideContent
    readonly property real listeningRoom: 820
    readonly property real albumSplitHeight: 760
    readonly property real paneRadius: corner(material ? 28 : 0)
    readonly property real paneGap: material ? spacing.smaller : unit
    readonly property real toolbarButton: material ? 40 : 32
    readonly property real navRowHeight: material ? 56 : 34
    readonly property real navIcon: material ? 24 : 16
    readonly property real navInset: material ? 16 : 10
    readonly property Spacing spacing: Spacing {}
    component Spacing: QtObject {
        readonly property real small: theme.unit + 2
        readonly property real smaller: theme.unit + 4
        readonly property real normal: theme.unit + 6
        readonly property real larger: theme.unit + 10
        readonly property real large: theme.unit + 14
        readonly property real extraLarge: theme.unit + 22
    }

    readonly property FontScale font: FontScale {}
    component FontScale: QtObject {
        readonly property real normal: Math.max(theme.system ? 12 : 14, Desktop.pixels)
        readonly property real small: Math.max(11, Math.round(normal * 0.85))
        // Material sizes keep the type scale's ratios when the desktop font is larger than 14.
        function role(size) { return Math.round(size * normal / 14) }
        readonly property real smaller: theme.material ? role(12) : Math.max(12, Math.round(normal * 0.93))
        readonly property real larger: theme.material ? role(16) : normal + 1
        readonly property real large: theme.material ? role(16) : normal + 4
        readonly property real title: theme.material ? role(22) : normal + 8
        readonly property real dialog: theme.material ? role(24) : title
        readonly property real headline: theme.material ? role(28) : normal + 16
        readonly property real display: theme.material ? role(36) : normal + 24
    }

    // Emphasized Material text is medium from title large up and bold below it.
    function weighted(weight, size) {
        if (!material || weight < Font.DemiBold)
            return weight
        return weight === Font.DemiBold || size >= font.role(22) ? Font.Medium : Font.Bold
    }
    function tracking(size, weight) {
        if (!material || size >= font.role(22))
            return 0
        if (size >= font.role(16))
            return weight >= Font.Medium ? 0.15 : 0.5
        if (size >= font.role(14))
            return weight >= Font.Medium ? 0.1 : 0.25
        return weight >= Font.Medium ? 0.5 : 0.4
    }

    readonly property real scrimOpacity: material ? 0.32 : 0.45
    function pressedCorner(height) {
        return corner(height >= 96 ? 16 : height >= 56 ? 12 : 8)
    }
    function selectedCorner(height) {
        return corner(height >= 96 ? 28 : height >= 56 ? 16 : 12)
    }

    readonly property Durations anim: Durations {}
    component Durations: QtObject {
        readonly property int small: theme.still ? 0 : theme.reduced ? 100 : theme.material ? 150 : 120
        readonly property int normal: theme.still ? 0 : theme.reduced ? 100 : theme.material ? 250 : 180
        readonly property int large: theme.still ? 0 : theme.reduced ? 100 : theme.material ? 300 : 240
        readonly property int extraLarge: theme.still ? 0 : theme.reduced ? 100 : 300
        readonly property int fastSpatial: theme.still ? 0 : theme.reduced ? 0 : theme.material ? 350 : 140
        readonly property int defaultSpatial: theme.still ? 0 : theme.reduced ? 0 : theme.material ? 500 : 200
        readonly property int slowSpatial: theme.still ? 0 : theme.reduced ? 0 : theme.material ? 650 : 280
        readonly property int fastEffects: theme.still ? 0 : theme.reduced ? 80 : 150
        readonly property int effects: theme.still ? 0 : theme.reduced ? 100 : 200
        readonly property int slowEffects: theme.still ? 0 : theme.reduced ? 120 : 300
    }

    readonly property Curves curve: Curves {}
    component Curves: QtObject {
        readonly property var emphasized: [0.05, 0, 2 / 15, 0.06, 1 / 6, 0.4, 5 / 24, 0.82, 0.25, 1, 1, 1]
        readonly property var emphasizedDecel: [0.05, 0.7, 0.1, 1, 1, 1]
        readonly property var standard: [0.2, 0, 0, 1, 1, 1]
        readonly property var standardAccel: [0.3, 0, 1, 1, 1, 1]
        readonly property var standardDecel: [0, 0, 0, 1, 1, 1]
        readonly property var fastSpatial: theme.material ? [0.42, 1.67, 0.21, 0.9, 1, 1] : [0.2, 0, 0, 1, 1, 1]
        readonly property var defaultSpatial: theme.material ? [0.38, 1.21, 0.22, 1, 1, 1] : [0.2, 0, 0, 1, 1, 1]
        readonly property var slowSpatial: theme.material ? [0.39, 1.29, 0.35, 0.98, 1, 1] : [0.2, 0, 0, 1, 1, 1]
        readonly property var fastEffects: [0.31, 0.94, 0.34, 1, 1, 1]
        readonly property var effects: [0.34, 0.8, 0.34, 1, 1, 1]
        readonly property var slowEffects: [0.34, 0.88, 0.34, 1, 1, 1]
    }
}
