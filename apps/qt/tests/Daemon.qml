pragma Singleton
import QtQuick

// With no endpoint, Api.waiting captures the requests without touching a running daemon.
QtObject {
    function copperPalette() { return '{"light":{"surface":"#fff7f2"},"dark":{"surface":"#1c1510"}}' }
    property int watching: 0
    property bool watchingDark: false
    property string themeFile: ""
    function readText(path) { return themeFile }
    function writeText(path, text) { themeFile = text; return "" }
    function themePalette(seed, dark, artwork) {
        return JSON.stringify(Object.assign({},Palettes.named[dark ? "default" : "default-light"],{accent:seed}))
    }
    function imageSeed(path, request) { imageSeedRead(request,path === "art" ? "#123456" : "") }
    signal imageSeedRead(int request, string seed)
    signal paletteRead(int request, string path, string colors, string error)
    signal spectrumFrame(var bands, var waveform, real level, real bass, bool active)
    property bool watchingSpectrum: false
    function watchSpectrum(active, bands, fps) { watchingSpectrum = active }
    function watchPalette(path, dark, request) {
        watching = request
        watchingDark = dark
        if (request)
            paletteRead(request, path || "/test/matugen.json", "", "")
    }
    property string portal: ""
    property string customization: ""
    function interfaceToml(values, defaults) { return values }
    property string page: ""
    property string status: ""
    property string phase: ""
    property int attempt: 0
    property int retries: 0
    function isPublicHub(url) { return !url || url === "https://public-sync.kopuz.moe" }
    function buildInfo() { return "Kopuz 1.2.1\nGit · abcdef" }
    function pid() { return 4123 }
    property string failedRequest
    function reportFailure(operation, code) { failedRequest = operation + ":" + code }
    function retry() { ++retries }
    property string base: ""
    property bool connected: false
    signal received(string json)
    signal trayAction(string action)
    property var desktopNotice: null
    function notifyTrack(title, artist) { desktopNotice = { title, artist } }
    property string trayMenu: ""
    function updateTray(json) { trayMenu = json; return !!json }
    property string language: "en"
    property var translations: ({})
    function t(key, args) {
        const label = translations[language]?.[key] || key
        const values = args ? JSON.parse(args) : {}
        const detail = values.path || values.hosts
        return detail ? label + ": " + detail : label
    }
    function readBase64(path) { return path === "/missing.png" ? "" : "aQ==" }
    function exportImage(bytes, path) { return true }
    function setLanguage(value) { language = value }
    function languages() { return '[["en","English"]]' }
}
