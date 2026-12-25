pragma Singleton
import QtQuick
import Kopuz

QtObject {
    readonly property var order: ["default", "amoled", "gruvbox", "gruvbox-classic", "gruvbox-dark-soft", "dracula", "nord", "catppuccin", "ef-night", "ayu-dark", "ayu-mirage", "vague", "onedarkpro", "osmium", "kanagawa-dragon", "everforest", "rosepine", "kettek16", "flexoki", "default-light", "catppuccin-latte", "rosepine-dawn", "everforest-light", "ayu-light", "one-light", "gruvbox-light", "flexoki-light"]
    readonly property var named: ({
        "default": { "bg": "#000000", "raised": "#171717", "surface": "#64748b", "text": "#ffffff", "text-muted": "#94a3b8", "accent": "#d9842f", "accent-soft": "#e8a866", "accent-alt": "#b86a22", "accent-deep": "#3a2410", "highlight": "#cf7a3a", "highlight-dark": "#a85f28", "progress": "#22c55e", "danger": "#f87171" },
        "amoled": { "bg": "#000000", "raised": "#000000", "surface": "#6b6b6b", "text": "#ffffff", "text-muted": "#a3a3a3", "accent": "#d9842f", "accent-soft": "#e8a866", "accent-alt": "#b86a22", "accent-deep": "#1c1206", "highlight": "#cf7a3a", "highlight-dark": "#a85f28", "progress": "#22c55e", "danger": "#f87171" },
        "gruvbox": { "bg": "#1d2021", "raised": "#282828", "surface": "#7c6f64", "text": "#d4be98", "text-muted": "#a89984", "accent": "#7daea3", "accent-soft": "#89b482", "accent-alt": "#d3869b", "accent-deep": "#1b1b1b", "highlight": "#d3869b", "highlight-dark": "#b16286", "progress": "#a9b665", "danger": "#ea6962" },
        "gruvbox-classic": { "bg": "#282828", "raised": "#3c3836", "surface": "#665c54", "text": "#ebdbb2", "text-muted": "#aea08d", "accent": "#458588", "accent-soft": "#83a598", "accent-alt": "#fabd2f", "accent-deep": "#1d2021", "highlight": "#d3869b", "highlight-dark": "#b16286", "progress": "#b8bb26", "danger": "#fb4934" },
        "gruvbox-dark-soft": { "bg": "#32302f", "raised": "#3c3836", "surface": "#7c6f64", "text": "#fbf1c7", "text-muted": "#aea08d", "accent": "#83a598", "accent-soft": "#8ec07c", "accent-alt": "#458588", "accent-deep": "#3c3836", "highlight": "#d3869b", "highlight-dark": "#b16286", "progress": "#b8bb26", "danger": "#fb4934" },
        "dracula": { "bg": "#282a36", "raised": "#21222c", "surface": "#44475a", "text": "#f8f8f2", "text-muted": "#8390b7", "accent": "#bd93f9", "accent-soft": "#caa7fc", "accent-alt": "#bd93f9", "accent-deep": "#191a21", "highlight": "#ff79c6", "highlight-dark": "#ff79c6", "progress": "#50fa7b", "danger": "#ff5555" },
        "nord": { "bg": "#2e3440", "raised": "#3b4252", "surface": "#4c566a", "text": "#d8dee9", "text-muted": "#97b1cb", "accent": "#88c0d0", "accent-soft": "#8fbcbb", "accent-alt": "#5e81ac", "accent-deep": "#242933", "highlight": "#b48ead", "highlight-dark": "#a3799d", "progress": "#a3be8c", "danger": "#bf616a" },
        "catppuccin": { "bg": "#1e1e2e", "raised": "#181825", "surface": "#585b70", "text": "#cdd6f4", "text-muted": "#bac2de", "accent": "#89b4fa", "accent-soft": "#89dceb", "accent-alt": "#7287fd", "accent-deep": "#11111b", "highlight": "#cba6f7", "highlight-dark": "#b4befe", "progress": "#a6e3a1", "danger": "#f38ba8" },
        "ef-night": { "bg": "#000e17", "raised": "#1a202b", "surface": "#3a4a66", "text": "#afbcbf", "text-muted": "#7787a4", "accent": "#379cf6", "accent-soft": "#6fafff", "accent-alt": "#6a88ff", "accent-deep": "#000810", "highlight": "#af8aff", "highlight-dark": "#d570af", "progress": "#1fa526", "danger": "#ef656a" },
        "ayu-dark": { "bg": "#0a0e14", "raised": "#0d1017", "surface": "#3d424d", "text": "#b3b1ad", "text-muted": "#747d88", "accent": "#39bae6", "accent-soft": "#59c2ff", "accent-alt": "#59c2ff", "accent-deep": "#050810", "highlight": "#d2a6ff", "highlight-dark": "#c7a1eb", "progress": "#c2d94c", "danger": "#f07178" },
        "ayu-mirage": { "bg": "#1f2430", "raised": "#242936", "surface": "#3e4b59", "text": "#cbccc6", "text-muted": "#87909f", "accent": "#5ccfe6", "accent-soft": "#73d0ff", "accent-alt": "#73d0ff", "accent-deep": "#171b24", "highlight": "#d4bfff", "highlight-dark": "#c7a1eb", "progress": "#bae67e", "danger": "#f28779" },
        "vague": { "bg": "#141415", "raised": "#1c1c24", "surface": "#333738", "text": "#cdcdcd", "text-muted": "#82829b", "accent": "#6e94b2", "accent-soft": "#7e98e8", "accent-alt": "#90a0b5", "accent-deep": "#0e0e0f", "highlight": "#bb9dbd", "highlight-dark": "#aeaed1", "progress": "#7fa563", "danger": "#d8647e" },
        "onedarkpro": { "bg": "#282c34", "raised": "#21252b", "surface": "#3e4452", "text": "#abb2bf", "text-muted": "#8f939b", "accent": "#61afef", "accent-soft": "#61afef", "accent-alt": "#528bcc", "accent-deep": "#1e2127", "highlight": "#c678dd", "highlight-dark": "#b15fcf", "progress": "#98c379", "danger": "#e06c75" },
        "osmium": { "bg": "#14131e", "raised": "#1f1d2d", "surface": "#353553", "text": "#c8d5f1", "text-muted": "#949bb9", "accent": "#b0a8eb", "accent-soft": "#9abfe8", "accent-alt": "#9abfe8", "accent-deep": "#0e0d16", "highlight": "#d9a1e8", "highlight-dark": "#b0a8eb", "progress": "#c9de96", "danger": "#e55376" },
        "kanagawa-dragon": { "bg": "#181616", "raised": "#1d1c19", "surface": "#393836", "text": "#c5c9c5", "text-muted": "#a6a69c", "accent": "#949fb5", "accent-soft": "#8ba4b0", "accent-alt": "#8992a7", "accent-deep": "#0d0c0c", "highlight": "#a292a3", "highlight-dark": "#8992a7", "progress": "#87a987", "danger": "#c4746e" },
        "everforest": { "bg": "#272e33", "raised": "#2d353b", "surface": "#414b50", "text": "#d3c6aa", "text-muted": "#949f97", "accent": "#7fbbb3", "accent-soft": "#7fbbb3", "accent-alt": "#83c092", "accent-deep": "#1e2326", "highlight": "#d699b6", "highlight-dark": "#c48da6", "progress": "#a7c080", "danger": "#e67e80" },
        "rosepine": { "bg": "#191724", "raised": "#1f1d2e", "surface": "#403d52", "text": "#e0def4", "text-muted": "#908caa", "accent": "#31748f", "accent-soft": "#c4a7e7", "accent-alt": "#c4a7e7", "accent-deep": "#110f1c", "highlight": "#c4a7e7", "highlight-dark": "#31748f", "progress": "#9ccfd8", "danger": "#eb6f92" },
        "kettek16": { "bg": "#090909", "raised": "#1d1f21", "surface": "#bbbbbb", "text": "#fef638", "text-muted": "#dddddd", "accent": "#33bbee", "accent-soft": "#66ccee", "accent-alt": "#0077bb", "accent-deep": "#1d1f21", "highlight": "#ee3377", "highlight-dark": "#aa3377", "progress": "#009988", "danger": "#ee6677" },
        "flexoki": { "bg": "#100f0f", "raised": "#1c1b1a", "surface": "#575653", "text": "#cecdc3", "text-muted": "#878580", "accent": "#3aa99f", "accent-soft": "#5abdac", "accent-alt": "#4385be", "accent-deep": "#100f0f", "highlight": "#8b7ec8", "highlight-dark": "#5e409d", "progress": "#879a39", "danger": "#d14d41" },
        "default-light": { "bg": "#f8fafc", "raised": "#f1f5f9", "surface": "#cbd5e1", "text": "#1e293b", "text-muted": "#475569", "accent": "#4f46e5", "accent-soft": "#6366f1", "accent-alt": "#4338ca", "accent-deep": "#e8eaf0", "highlight": "#7c3aed", "highlight-dark": "#6d28d9", "progress": "#16a34a", "danger": "#ef4444" },
        "catppuccin-latte": { "bg": "#eff1f5", "raised": "#e6e9ef", "surface": "#bcc0cc", "text": "#4c4f69", "text-muted": "#65687d", "accent": "#1e66f5", "accent-soft": "#209fb5", "accent-alt": "#1e66f5", "accent-deep": "#dce0e8", "highlight": "#8839ef", "highlight-dark": "#7c2ee0", "progress": "#40a02b", "danger": "#d20f39" },
        "rosepine-dawn": { "bg": "#faf4ed", "raised": "#fffaf3", "surface": "#cecacd", "text": "#575279", "text-muted": "#6e6a86", "accent": "#286983", "accent-soft": "#286983", "accent-alt": "#9076c4", "accent-deep": "#f2e9e1", "highlight": "#9076c4", "highlight-dark": "#7c5ead", "progress": "#569486", "danger": "#b4637a" },
        "everforest-light": { "bg": "#fdf6e3", "raised": "#f8f0dc", "surface": "#d4cfc4", "text": "#5c6a72", "text-muted": "#637162", "accent": "#3a94c5", "accent-soft": "#35a77c", "accent-alt": "#3a94c5", "accent-deep": "#f4f0d9", "highlight": "#df69ba", "highlight-dark": "#c55ba4", "progress": "#8da101", "danger": "#f85552" },
        "ayu-light": { "bg": "#fafafa", "raised": "#f3f3f3", "surface": "#d8d8d8", "text": "#5c6166", "text-muted": "#697079", "accent": "#399ee6", "accent-soft": "#55b4d4", "accent-alt": "#399ee6", "accent-deep": "#f0f0f0", "highlight": "#a37acc", "highlight-dark": "#9063b8", "progress": "#86b300", "danger": "#f07171" },
        "one-light": { "bg": "#fafafa", "raised": "#f0f0f0", "surface": "#d3d5db", "text": "#383a42", "text-muted": "#696c77", "accent": "#4078f2", "accent-soft": "#0184bc", "accent-alt": "#4078f2", "accent-deep": "#ecedf0", "highlight": "#a626a4", "highlight-dark": "#9118a1", "progress": "#50a14f", "danger": "#e45649" },
        "gruvbox-light": { "bg": "#f2e5bc", "raised": "#f9f5d7", "surface": "#d5c4a1", "text": "#3c3836", "text-muted": "#665c54", "accent": "#458588", "accent-soft": "#076678", "accent-alt": "#458588", "accent-deep": "#ebdbb2", "highlight": "#8f3f71", "highlight-dark": "#b16286", "progress": "#79740e", "danger": "#cc241d" },
        "flexoki-light": { "bg": "#fffcf0", "raised": "#f2f0e5", "surface": "#cecdc3", "text": "#100f0f", "text-muted": "#575653", "accent": "#24837b", "accent-soft": "#3aa99f", "accent-alt": "#205ea6", "accent-deep": "#e6e4d9", "highlight": "#5e409d", "highlight-dark": "#4f3685", "progress": "#66800b", "danger": "#af3029" }
    })

    readonly property var materialLight: ({
        primary: "#6750a4", onPrimary: "#ffffff", primaryContainer: "#eaddff", onPrimaryContainer: "#4f378b",
        secondary: "#625b71", onSecondary: "#ffffff", secondaryContainer: "#e8def8", onSecondaryContainer: "#4a4458",
        tertiary: "#7d5260", onTertiary: "#ffffff", tertiaryContainer: "#ffd8e4", onTertiaryContainer: "#633b48",
        error: "#b3261e", onError: "#ffffff", errorContainer: "#f9dedc", onErrorContainer: "#8c1d18",
        surface: "#fef7ff", surfaceDim: "#ded8e1", surfaceBright: "#fef7ff", onSurface: "#1d1b20",
        onSurfaceVariant: "#49454f", surfaceContainerLowest: "#ffffff", surfaceContainerLow: "#f7f2fa",
        surfaceContainer: "#f3edf7", surfaceContainerHigh: "#ece6f0", surfaceContainerHighest: "#e6e0e9",
        outline: "#79747e", outlineVariant: "#cac4d0", inverseSurface: "#322f35", inverseOnSurface: "#f5eff7",
        inversePrimary: "#d0bcff"
    })

    readonly property var labels: ({
        "default": "default_theme", "amoled": "amoled_black", "gruvbox": "gruvbox_material",
        "catppuccin": "catppuccin_mocha", "onedarkpro": "one_dark_pro", "gruvbox-light": "gruvbox_light_soft"
    })

    function label(name) {
        const saved = (Store.config.customThemes || {})[name]
        if (saved)
            return saved.name || name
        return name === "kettek16" ? name : Api.t(labels[name] || name.replace(/-/g, "_"))
    }
    function merge(vars) {
        const valid = value => /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(value || "")
        const light = vars && valid(vars.bg) && Qt.color(vars.bg).hslLightness >= 0.5
        const colors = Object.assign({}, named[light ? "default-light" : "default"])
        if (vars) {
            for (const key of Object.keys(colors)) {
                if (valid(vars[key]))
                    colors[key] = vars[key]
            }
        }
        return colors
    }

    function get(name) {
        const custom = (Store.config.customThemes || {})[name]
        return custom && custom.vars ? merge(custom.vars) : named[name] || named["default"]
    }
}
