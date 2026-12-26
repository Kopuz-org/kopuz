import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Language"
    width: 900
    height: 560
    visible: true
    when: windowShown
    Component { id: general; SettingsGeneral { width: test.width; height: test.height } }
    Component { id: album; AlbumPage {} }
    Component { id: artist; ArtistPage {} }
    Component {
        id: catalog
        CatalogPage {
            kind: "CATALOG_ITEM_ALBUM"
            detail: ({ title: "Orchid", tracks: [{ key: "t", title: "Tulip" }] })
        }
    }
    Component { id: discover; DiscoverPage {} }
    Component { id: downloads; DownloadsPage {} }
    Component { id: genre; GenrePage {} }
    Component { id: home; HomePage {} }
    Component { id: library; LibraryPage {} }
    Component { id: folder; PlaylistFolderPage { folderId: "test" } }
    Component { id: playlist; PlaylistPage {} }
    Component { id: radio; RadioPage {} }
    Component { id: search; SearchPage {} }
    Component { id: settings; SettingsPage {} }
    Component { id: stats; StatsPage {} }

    function test_page_data() {
        return [
            { tag: "Album", page: album, key: "play", ja: "再生" },
            { tag: "Artist", page: artist, key: "play", ja: "再生" },
            { tag: "Catalog", page: catalog, key: "play", ja: "再生" },
            { tag: "Discover", page: discover, key: "discover", ja: "見つける" },
            { tag: "Downloads", page: downloads, key: "downloads", ja: "ダウンロード" },
            { tag: "Genre", page: genre, key: "genre", ja: "ジャンル" },
            { tag: "Home", page: home, key: "customize_home", ja: "ホームをカスタマイズ" },
            { tag: "Library", page: library, key: "title", ja: "タイトル" },
            { tag: "PlaylistFolder", page: folder, key: "playlists", ja: "プレイリスト" },
            { tag: "Playlist", page: playlist, key: "play", ja: "再生" },
            { tag: "Radio", page: radio, key: "radio", ja: "ラジオ" },
            { tag: "Search", page: search, key: "search", ja: "検索" },
            { tag: "Settings", page: settings, key: "settings", ja: "設定" },
            { tag: "Stats", page: stats, key: "listening_logs", ja: "再生ログ" }
        ]
    }

    function findLabel(item, label) {
        if (item.text === label) return item
        for (const child of item.children) {
            const found = findLabel(child, label)
            if (found) return found
        }
        return null
    }

    function findIcon(item, name) {
        if (item.icon === name) return item
        for (const child of item.children) {
            const found = findIcon(child, name)
            if (found) return found
        }
        return null
    }

    function test_page(data) {
        Store.configView = { config: { language: "en", reduceAnimations: true } }
        UiPrefs.load([])
        Daemon.translations = { ja: { [data.key]: data.ja } }
        const page = createTemporaryObject(data.page, test, { width: test.width, height: test.height })
        tryVerify(() => !!findLabel(page, data.key))
        const label = findLabel(page, data.key)
        Store.configView = { config: { language: "ja", reduceAnimations: true } }
        tryCompare(label, "text", data.ja)
        Store.configView = { config: { reduceAnimations: true } }
        tryCompare(label, "text", data.key)
        compare(Daemon.language, "auto")
    }

    Component { id: player; PlayerBar { width: 1280 } }
    Component {
        id: shelf
        Shelf {
            LayoutMirroring.enabled: Api.rtl
            LayoutMirroring.childrenInherit: true
            width: 800
            model: 20
            delegate: Tile { title: "Album" }
        }
    }

    Component {
        id: segments
        Segmented {
            LayoutMirroring.enabled: Api.rtl
            LayoutMirroring.childrenInherit: true
            options: [{value: 1, label: "One"}, {value: 2, label: "Two"}]
            value: 1
        }
    }

    function test_rtl_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_rtl(data) {
        Theme.forced = data.tag
        UiPrefs.load([])
        const bar = createTemporaryObject(player, test)
        const info = findChild(bar, "playerInfo")
        const utilities = findChild(bar, "playerUtilities")
        const center = findChild(bar, "playerCenter")
        const transport = center.children[0]
        const tabs = createTemporaryObject(segments, test)
        for (const language of ["en", "ar", "he", "en"]) {
            Store.configView = { config: { language, reduceAnimations: true } }
            const reverse = language !== "en"
            waitForPolish(tabs)
            const first = findChild(tabs, "segmentBackground.0")
            if (Theme.material) {
                const second = findChild(tabs, "segmentBackground.1")
                compare(first.topLeftRadius, first.radius)
                compare(first.topRightRadius, first.radius)
                verify(second.radius > second.inner && second.inner > 0)
                compare(second.topLeftRadius, reverse ? second.radius : second.inner)
                compare(second.topRightRadius, reverse ? second.inner : second.radius)
            } else {
                compare(first.topLeftRadius, reverse ? 0 : first.radius)
                compare(first.topRightRadius, reverse ? first.radius : 0)
            }
            for (const width of [720, 1280]) {
                bar.width = width
                waitForPolish(bar)
                verify(reverse ? utilities.x + utilities.width <= info.x : info.x + info.width <= utilities.x)
                compare(info.LayoutMirroring.enabled, reverse)
                verify(!transport.LayoutMirroring.enabled)
                const prev = findIcon(transport, "previous")
                const next = findIcon(transport, "next")
                verify(!!prev && !!next)
                verify(prev.mapToItem(transport, 0, 0).x < next.mapToItem(transport, 0, 0).x)
            }
            const row = createTemporaryObject(shelf, test)
            waitForRendering(row)
            const list = row.viewport
            compare(row.reversed, reverse)
            const start = list.contentX
            compare(row.currentPage, 0)
            const forward = findChild(row, "shelfForward")
            const back = findChild(row, "shelfBack")
            verify(!forward.disabled && back.disabled)
            forward.clicked()
            verify(reverse ? list.contentX < start : list.contentX > start)
            compare(row.currentPage, 1)
            back.clicked()
            compare(list.contentX, start)
            row.showPage(2)
            compare(row.currentPage, 2)
            row.showPage(0)
            compare(list.contentX, start)
        }
    }

    function test_liveBindings() {
        Daemon.translations = {
            en: { home: "Home", qt_theme_source: "Theme source", mac_new_playlist: "New Playlist" },
            de: { home: "Start", qt_theme_source: "Designquelle", mac_new_playlist: "Neue Playlist" },
            ar: { home: "الرئيسية", qt_theme_source: "مصدر السمة", mac_new_playlist: "قائمة تشغيل جديدة" }
        }
        UiPrefs.load([])
        const pane = createTemporaryObject(general, test)
        const theme = findChild(pane, "themeSource")
        for (const language of ["en", "de", "ar", "en"]) {
            Store.configView = { config: { language, reduceAnimations: true } }
            const labels = Daemon.translations[language]
            tryCompare(theme, "title", labels.qt_theme_source)
            verify(SettingsIndex.labels.general.includes(labels.qt_theme_source))
            compare(Nav.destinations.find(item => item.id === "home").label, labels.home)
            compare(Commands.get("playlist.new").label, labels.mac_new_playlist + "…")
            compare(Api.locale.textDirection === Qt.RightToLeft, language === "ar")
        }
    }

    function cleanup() {
        Theme.forced = ""
        Api.waiting = []
        Daemon.translations = ({})
        Store.configView = { config: {} }
    }
}
