import QtQuick
import QtQuick.Layouts

ScrollPage {
    id: page
    property var formats: []
    property string format: ""
    property var candidates: null
    property bool searching: false
    property var active: []
    property var byKey: ({})
    property var kept: []
    property var history: []
    property var optionFields: []
    property var optionAnswers: ({})
    gap: 6

    readonly property string stamp: Object.keys(Store.jobs).length + ":" + Store.generation("TABLE_TRACKS")
    onStampChanged: load()
    Component.onCompleted: {
        Api.call("GetDownloadFormats", {}, reply => {
            page.formats = reply.formats || []
            if (!page.formats.some(option => option.value === page.format))
                page.format = page.formats.length > 0 ? page.formats[0].value : ""
        }, () => {})
        load()
    }

    function load() {
        Api.call("GetDownloaderHistory", {}, reply => page.history = (reply.entries || []).slice().reverse(), () => {})
        Api.call("GetDownloadStatuses", {}, statuses => {
            Api.call("GetDownloads", {}, downloads => {
                const keys = downloads.keys || []
                const items = statuses.items || []
                const wanted = keys.concat(items.map(item => item.key))
                const finish = found => {
                    const map = {}
                    for (const track of found)
                        map[track.key] = track
                    page.byKey = map
                    page.active = items
                    page.kept = keys.map(key => map[key]).filter(track => !!track)
                }
                if (wanted.length === 0)
                    finish([])
                else
                    Api.call("GetTracksByKeys", { keys: wanted }, reply => finish(reply.items || []), () => finish([]))
            }, () => {})
        }, () => {})
    }

    function start(link, chosen) {
        const url = link.trim()
        if (!url)
            return
        Api.call("DownloadUrl", { url: url, format: chosen || format }, () => {
            if (url === linkField.text.trim())
                linkField.text = ""
            Store.raise(qsTr("Download started"))
        })
    }

    function search() {
        const query = searchField.text.trim()
        if (!query)
            return
        searching = true
        Api.call("SearchDownloads", { query: query }, reply => {
            page.searching = false
            page.candidates = reply.candidates || []
        }, failure => {
            page.searching = false
            Store.raise(failure.message, "NOTICE_LEVEL_ERROR")
        })
    }

    PageHeader {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        title: Api.t("downloads")
        IconButton {
            icon: "tune"
            kind: "tonal"
            tip: qsTr("Downloader options")
            onClicked: Api.call("GetDownloaderSettings", {}, reply => {
                page.optionFields = reply.fields || []
                page.optionAnswers = Api.formAnswers(page.optionFields)
                options.open()
            })
        }
    }

    AppText {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.bottomMargin: 18
        text: qsTr("Save music from a link or a search, and keep your source's songs on this computer.")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.larger
        wrapMode: Text.Wrap
    }

    Rectangle {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        implicitHeight: fetch.implicitHeight + 32
        radius: Theme.rounding.extraLarge
        color: Theme.surfaceContainerLow
        ColumnLayout {
            id: fetch
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.margins: 16
            spacing: 12
            RowLayout {
                spacing: 10
                TextInputField {
                    id: linkField
                    Layout.fillWidth: true
                    placeholder: qsTr("Paste a link to a song, video or playlist")
                    onCommitted: page.start(text)
                }
                Dropdown {
                    id: formatPicker
                    visible: page.formats.length > 0
                    text: {
                        const option = page.formats.find(item => item.value === page.format)
                        return option ? Api.text(option.label) : ""
                    }
                    onClicked: Nav.menu(page.formats.map(option => ({
                        label: Api.text(option.label),
                        checked: option.value === page.format,
                        action: () => page.format = option.value
                    })), formatPicker, 0, formatPicker.height + 4)
                }
                TextButton {
                    text: Api.t("downloader_download")
                    icon: "download"
                    disabled: linkField.text.trim().length === 0
                    onClicked: page.start(linkField.text)
                }
            }
            RowLayout {
                spacing: 10
                TextInputField {
                    id: searchField
                    Layout.fillWidth: true
                    placeholder: qsTr("Or search for something to download")
                    onCommitted: page.search()
                }
                Loading {
                    visible: page.searching
                    size: 32
                }
                TextButton {
                    text: Api.t("search")
                    icon: "search"
                    kind: "tonal"
                    disabled: searchField.text.trim().length === 0
                    onClicked: page.search()
                }
            }
        }
    }

    Section {
        visible: page.candidates !== null
        title: qsTr("Results")
        TextButton {
            kind: "text"
            text: Api.t("clear")
            onClicked: page.candidates = null
        }
    }
    AppText {
        Layout.leftMargin: Theme.spacing.extraLarge
        visible: page.candidates !== null && page.candidates.length === 0
        text: qsTr("Nothing found")
        color: Theme.m3onSurfaceVariant
        font.pixelSize: Theme.font.larger
    }
    Repeater {
        model: page.candidates || []
        delegate: Line {
            id: candidate
            required property var modelData
            title: modelData.title
            subtitle: [modelData.artist, modelData.album].filter(part => !!part).join("  ·  ")
            image: modelData.coverUrl || ""
            trailing: modelData.durationSecs > 0 ? Api.clock(modelData.durationSecs * 1000) : ""
            IconButton {
                icon: "download"
                tip: Api.t("downloader_download")
                onClicked: page.start(candidate.modelData.url)
            }
        }
    }

    Section {
        visible: page.active.length > 0
        title: qsTr("In progress")
    }
    Repeater {
        model: page.active
        delegate: Line {
            id: going
            required property var modelData
            readonly property var track: page.byKey[modelData.key] || null
            title: track ? track.title : modelData.key
            subtitle: track ? track.artist : ""
            artwork: track ? track.artwork || null : null
            glyph: modelData.state === "DOWNLOAD_ITEM_FAILED" ? "error" : modelData.state === "DOWNLOAD_ITEM_DOWNLOADING" ? "" : "timer"
            busy: modelData.state === "DOWNLOAD_ITEM_DOWNLOADING"
        }
    }

    Section {
        visible: page.kept.length > 0
        title: Api.t("onboarding_group_local")
        TextButton {
            text: Api.t("play")
            icon: "play"
            onClicked: Store.playTracks(page.kept, 0)
        }
    }
    TrackColumn {
        tracks: page.kept
        extraMenu: track => [{
            label: Api.t("remove_download"),
            icon: "delete",
            action: () => Api.call("RemoveDownload", { key: track.key }, () => page.load())
        }]
    }

    Section {
        visible: page.history.length > 0
        title: Api.t("queue_history")
        TextButton {
            kind: "text"
            text: qsTr("Clear History")
            onClicked: Api.call("ClearDownloaderHistory", {}, () => page.load())
        }
    }
    Repeater {
        model: page.history
        delegate: Line {
            id: past
            required property var modelData
            readonly property bool failed: modelData.state === "DOWNLOAD_STATE_FAILED"
            title: modelData.title || modelData.url
            subtitle: modelData.error || (modelData.format || "").toUpperCase()
            glyph: failed ? "error" : "check"
            glyphColor: failed ? Theme.error : Theme.primary
            TextButton {
                visible: past.failed
                kind: "text"
                text: Api.t("retry")
                onClicked: page.start(past.modelData.url, past.modelData.format)
            }
        }
    }

    Dialog {
        id: options
        icon: "tune"
        title: qsTr("Downloader options")
        SchemaForm {
            Layout.fillWidth: true
            fields: page.optionFields
            answers: page.optionAnswers
            onAnswer: (key, value) => {
                const next = Object.assign({}, page.optionAnswers)
                next[key] = value
                page.optionAnswers = next
            }
        }
        actions: [
            TextButton { kind: "text"; text: Api.t("cancel"); onClicked: options.close() },
            TextButton {
                text: Api.t("save")
                disabled: Api.sameAnswers(page.optionAnswers, Api.formAnswers(page.optionFields))
                onClicked: Api.call("SetDownloaderSettings", {
                    values: Api.formValues(page.optionFields, page.optionAnswers, false).concat(Api.formValues(page.optionFields, page.optionAnswers, true))
                }, () => options.close())
            }
        ]
    }

    component Section: RowLayout {
        property string title
        default property alias trailing: end.data
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.extraLarge
        Layout.rightMargin: Theme.spacing.extraLarge
        Layout.topMargin: 26
        Layout.bottomMargin: 4
        spacing: 8
        AppText {
            Layout.fillWidth: true
            text: parent.title
            color: Theme.m3onSurface
            font.pixelSize: Theme.font.title
            font.weight: Font.Bold
        }
        RowLayout {
            id: end
            spacing: 8
        }
    }

    component Line: Item {
        id: line
        property string title
        property string subtitle
        property string image
        property var artwork: null
        property string glyph
        property color glyphColor: Theme.m3onSurfaceVariant
        property bool busy: false
        property string trailing
        default property alias actions: end.data
        Layout.fillWidth: true
        Layout.leftMargin: Theme.spacing.large
        Layout.rightMargin: Theme.spacing.large
        implicitHeight: 60

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 14
            Item {
                Layout.preferredWidth: 44
                Layout.preferredHeight: 44
                Rectangle {
                    anchors.fill: parent
                    radius: Theme.rounding.small
                    color: Theme.surfaceContainerHigh
                    visible: !line.image && !line.artwork
                    Icon {
                        anchors.centerIn: parent
                        visible: !line.busy
                        name: line.glyph || "note"
                        size: 22
                        color: line.glyphColor
                    }
                    Loading {
                        anchors.centerIn: parent
                        visible: line.busy
                        size: 28
                    }
                }
                Cover {
                    anchors.fill: parent
                    visible: !!line.artwork || !!line.image
                    source: line.image || Api.art(line.artwork, false)
                    radius: Theme.rounding.small
                }
                Rectangle {
                    anchors.fill: parent
                    radius: Theme.rounding.small
                    color: Theme.alpha(Theme.scrim, 0.55)
                    visible: (!!line.artwork || !!line.image) && (line.busy || line.glyph === "error" || line.glyph === "timer")
                    Icon {
                        anchors.centerIn: parent
                        visible: !line.busy
                        name: line.glyph || "note"
                        size: 22
                        color: line.glyph === "error" ? Theme.error : "#ffffff"
                    }
                    Loading {
                        anchors.centerIn: parent
                        visible: line.busy
                        size: 28
                    }
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                AppText {
                    Layout.fillWidth: true
                    text: line.title
                    color: Theme.m3onSurface
                    font.pixelSize: Theme.font.larger
                    elide: Text.ElideRight
                }
                AppText {
                    Layout.fillWidth: true
                    visible: text.length > 0
                    text: line.subtitle
                    color: Theme.m3onSurfaceVariant
                    font.pixelSize: Theme.font.smaller
                    elide: Text.ElideRight
                    maximumLineCount: 2
                    wrapMode: Text.Wrap
                }
            }
            AppText {
                visible: text.length > 0
                text: line.trailing
                color: Theme.m3onSurfaceVariant
                font.pixelSize: Theme.font.normal
                font.features: { "tnum": 1 }
            }
            RowLayout {
                id: end
                spacing: 4
            }
        }
    }
}
