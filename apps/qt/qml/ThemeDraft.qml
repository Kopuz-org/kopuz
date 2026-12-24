pragma ComponentBehavior: Bound
import QtQuick
import Kopuz

QtObject {
    id: draft
    readonly property var keys: Object.keys(Palettes.named.default)
    property string selected: ""
    property string name: ""
    property var vars: Palettes.named.default
    property string baselineName: ""
    property var baseline: Palettes.named.default
    property string seed: vars.accent
    property bool dark: true
    property bool preview: false
    property bool missingName: false
    property int revision: 0
    // Toasts open behind the editor, so it repeats its own.
    property string status: ""
    property bool failed: false
    function report(text, error = false) {
        status = text
        failed = error
        Store.raise(text, error ? "NOTICE_LEVEL_ERROR" : "NOTICE_LEVEL_INFO")
    }
    onRevisionChanged: status = ""
    property var cover: null
    property bool opened: false
    readonly property var artwork: opened ? Store.track?.artwork : null
    readonly property bool dirty: name.trim() !== baselineName || keys.some(key => baseline[key] !== vars[key])
    readonly property real ratio: Math.min(Theme.contrast(vars.text,vars.bg), Theme.contrast(vars.text,vars.raised),
                                          Theme.contrast(vars["text-muted"],vars.bg))
    readonly property var saved: Object.keys(ThemeLibrary.saved).sort((a,b) =>
        (ThemeLibrary.saved[a].name || a).localeCompare(ThemeLibrary.saved[b].name || b))
    readonly property string fileName: (name.trim() || "theme").replace(/[\\/<>:"|?*]/g,"_") + ".kopuz-theme.json"
    onNameChanged: if (name.trim()) missingName = false
    onArtworkChanged: {
        cover = null
        const current = artwork
        if (current) Api.palette(current, result => {
            if (draft && current === draft.artwork) draft.cover = result
        })
    }

    function hex(text) {
        const raw = text.trim().replace(/^#/,"").toLowerCase()
        if (!/^(?:[0-9a-f]{3}|[0-9a-f]{6})$/.test(raw)) return ""
        return "#" + (raw.length === 3 ? raw.replace(/./g, c => c + c) : raw)
    }
    function change(key, value) {
        const color = hex(value)
        if (!color) return
        ++revision
        if (key === "seed") seed = color
        else vars = Object.assign({}, vars, {[key]:color})
    }
    function colors(values) {
        ++revision
        const next = {}
        for (const key of keys) next[key] = hex(values[key])
        vars = next
        dark = Qt.color(vars.bg).hslLightness < 0.5
        seed = vars.accent
    }
    function load(id) {
        const stored = ThemeLibrary.saved[id]
        selected = stored ? id : ""
        baselineName = stored?.name || ""
        baseline = Palettes.merge(stored?.vars || Palettes.get(Theme.themeName))
        reset()
    }
    function reset() {
        name = baselineName
        missingName = false
        colors(baseline)
        baseline = vars
    }
    function discardThen(done) {
        if (!dirty) { done(); return }
        Nav.prompt({title:Api.t("theme_unsaved_title"),text:Api.t("theme_unsaved_body"),
                    confirm:Api.t("discard_changes"),destructive:true,done})
    }
    function duplicate() {
        const copy = name.trim() ? Api.t("theme_copy_of",{name:name.trim()}) : Api.t("my_custom_theme")
        startNew(copy,vars)
    }
    function startNew(title, values) {
        load("")
        name = title
        colors(values)
    }
    function newId() {
        const slug = name.trim().toLowerCase().replace(/[^a-z0-9]+/g,"-").replace(/^-|-$/g,"")
        const base = "custom-" + (slug || "theme")
        let id = base
        for (let i=2; ThemeLibrary.saved[id]; ++i) id = base + "-" + i
        return id
    }
    function save() {
        if (!name.trim()) { missingName = true; return }
        const id = selected || newId()
        const version = revision
        const title = name.trim()
        const values = vars
        ThemeLibrary.save(id,title,values,() => {
            if (!draft || version !== draft.revision && draft.selected !== id) return
            draft.selected = id
            draft.baselineName = title
            draft.baseline = values
            draft.report(Api.t("setting_saved"))
        }, refused)
    }
    function refused(reason) {
        if (!draft) return
        draft.status = reason
        draft.failed = true
    }
    function remove() {
        const id = selected
        if (!id) return
        const title = ThemeLibrary.saved[id]?.name || id
        Nav.prompt({title:Api.t("delete"),icon:"delete",destructive:true,confirm:Api.t("delete"),
                    text:Api.t(Store.config.theme === id ? "theme_delete_in_use_body" : "theme_delete_body",{name:title}),
                    done:() => ThemeLibrary.remove(id,() => { if (draft && draft.selected === id) draft.load("") }, refused)})
    }

    function generate(value, fromArtwork) {
        const result = value && Daemon.themePalette(value,dark,fromArtwork)
        if (!result) { report(Api.t("theme_image_failed"), true); return }
        const original = seed
        colors(JSON.parse(result))
        if (!fromArtwork) seed = original
    }
    function image(path) { Daemon.imageSeed(path, ++revision) }
    property Connections imageResult: Connections {
        target: Daemon
        function onImageSeedRead(request,value) {
            if (draft.opened && request === draft.revision) draft.generate(value,true)
        }
    }

    function exportTo(path) {
        const error = Daemon.writeText(path,JSON.stringify({name:name.trim(),vars},null,2))
        report(error || Api.t("theme_exported"), !!error)
    }
    function importFrom(path) {
        try {
            const item = JSON.parse(Daemon.readText(path))
            if (typeof item?.name !== "string" || !keys.every(key =>
                typeof item.vars?.[key] === "string" && !!hex(item.vars[key]))) throw new Error(Api.t("color_invalid"))
            discardThen(() => draft.startNew(item.name,item.vars))
        } catch (error) {
            report(Api.t("theme_import_failed",{error:error.message}), true)
        }
    }
}
