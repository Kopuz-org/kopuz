import QtQuick

QtObject {
    id: outputs
    property int serial: 0
    property var devices: []
    property string failure
    property bool loading: false
    readonly property string chosen: Store.config.outputDevice || ""
    readonly property var selected: devices.find(device => device.id === chosen) || null
    readonly property bool exclusive: !!Store.config.exclusiveOutput || !!selected?.exclusive
    readonly property var options: {
        const rows = [{ value: "", label: Api.t("output_device_system_default") }]
        for (const device of devices)
            rows.push({ value: device.id, label: device.name })
        if (chosen && !selected)
            rows.push({ value: chosen, label: Api.t("output_device_missing", { device: chosen }), disabled: true })
        return rows
    }

    function refresh() {
        const mine = ++serial
        loading = true
        failure = ""
        Api.call("GetOutputDevices", {}, reply => {
            if (!outputs || serial !== mine) return
            devices = reply.devices || []
            loading = false
        }, error => {
            if (!outputs || serial !== mine) return
            devices = []
            failure = error.message || Api.t("settings_read_failed")
            loading = false
        })
    }

    function pair(id, code, done, fail) {
        const request = { deviceId: id }
        if (code !== undefined) request.code = code
        Api.call("PairExternalDevice", request, done, fail)
    }

    function icon(kind) {
        switch (kind) {
        case "OUTPUT_KIND_BLUETOOTH": return "bluetooth"
        case "OUTPUT_KIND_AIR_PLAY": return "airplay"
        case "OUTPUT_KIND_CAST": return "cast"
        case "OUTPUT_KIND_DISPLAY": return "tv"
        case "OUTPUT_KIND_WIRED": return "headphones"
        case "OUTPUT_KIND_NETWORK": return "station"
        case "OUTPUT_KIND_VIRTUAL":
        case "OUTPUT_KIND_AGGREGATE": return "graphic_eq"
        default: return "speaker"
        }
    }
}
