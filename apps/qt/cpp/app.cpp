#include "open_requests.h"

#include <QtCore/QEvent>
#ifdef Q_OS_LINUX
#include <QtCore/QFileSystemWatcher>
#include <QtCore/QSettings>
#include <QtCore/QStandardPaths>
#include <QtCore/QTimer>
#include <QtGui/QImageReader>
#include <QtGui/QScreen>
#include <QtGui/QWindow>
#include <QtQml/QQmlProperty>
#include <QtQuick/QQuickWindow>
#endif
#include <QtCore/QBuffer>
#include <QtCore/QMimeData>
#include <QtCore/QSaveFile>
#include <QtCore/QTranslator>
#include <QtGui/QClipboard>
#include <QtGui/QImage>
#include <QtGui/QFontInfo>
#include <QtGui/QIcon>
#include <QtQml/QQmlApplicationEngine>
#include <QtWidgets/QApplication>
#include <QtWidgets/QStyle>
#include <QtWidgets/QSizePolicy>

extern "C" {
char *kopuz_translate_text(const char *source);
void kopuz_free_string(char *ptr);
}

namespace {

QQmlApplicationEngine *g_engine = nullptr;

class DesktopHints final : public QObject {
public:
    void attach(QObject *root)
    {
        root->installEventFilter(this);
#ifdef Q_OS_LINUX
        if (session.split(':').contains("GNOME", Qt::CaseInsensitive)) {
            auto *window = qobject_cast<QWindow *>(root);
            if (!window)
                return;
            // On Wayland a window mask sets the input region independently of painted pixels.
            auto *update = new QTimer(window);
            update->setSingleShot(true);
            auto resize = [window] {
                const int inset = window->property("inputInset").toInt();
                const QRect area(QPoint(), window->size());
                window->setMask(inset ? QRegion(area.adjusted(inset, inset, -inset, -inset)) : QRegion());
            };
            connect(update, &QTimer::timeout, window, resize);
            QQmlProperty(window, "inputInset").connectNotifySignal(update, SLOT(start()));
            connect(window, &QWindow::widthChanged, window, resize);
            connect(window, &QWindow::heightChanged, window, resize);
            resize();
        }
        if (!session.split(':').contains("KDE", Qt::CaseInsensitive))
            return;
        const QString dir = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
        const QString file = dir + "/kdeglobals";
        auto *watcher = new QFileSystemWatcher(this);
        auto *debounce = new QTimer(this);
        debounce->setSingleShot(true);
        debounce->setInterval(100);
        auto refresh = [this, root, watcher, file] {
            if (!watcher->files().contains(file))
                watcher->addPath(file);
            QSettings settings(file, QSettings::IniFormat);
            // Plasma can tint the selection background. DecorationFocus holds the original RGB.
            const auto rgb = settings.value("Colors:Window/DecorationFocus").toStringList();
            QString accent;
            if (rgb.size() == 3) {
                bool r, g, b;
                const QColor color(rgb[0].toInt(&r), rgb[1].toInt(&g), rgb[2].toInt(&b));
                if (r && g && b && color.isValid())
                    accent = color.name();
            }
            if (accent != kdeAccent) {
                kdeAccent = accent;
                root->setProperty("desktopHints", values());
            }
        };
        connect(debounce, &QTimer::timeout, root, refresh);
        connect(watcher, &QFileSystemWatcher::fileChanged, debounce, [debounce] { debounce->start(); });
        connect(watcher, &QFileSystemWatcher::directoryChanged, debounce, [debounce, watcher] {
            if (watcher->files().isEmpty())
                debounce->start();
        });
        watcher->addPath(dir);
        refresh();
#endif
    }

    void prepareWindow() const
    {
#ifdef Q_OS_LINUX
        if (session.split(':').contains("GNOME", Qt::CaseInsensitive)
            && QApplication::platformName().startsWith("wayland"))
            QQuickWindow::setDefaultAlphaBuffer(true);
#endif
    }

    QVariantMap values() const
    {
        const QFont font = QApplication::font();
        auto *style = QApplication::style();
        int spacing = style->pixelMetric(QStyle::PM_LayoutVerticalSpacing);
        if (spacing <= 0)
            spacing = style->layoutSpacing(QSizePolicy::DefaultType, QSizePolicy::DefaultType, Qt::Vertical);
        return {
            {"family", font.family()},
            {"pixels", QFontInfo(font).pixelSize()},
            {"spacing", spacing},
            // Fusion is the generic fallback and carries no desktop scrollbar preference.
            {"alwaysShowScrollbars", style->name().compare(QStringLiteral("fusion"), Qt::CaseInsensitive) != 0
                                         && !style->styleHint(QStyle::SH_ScrollBar_Transient)},
            {"animations", style->styleHint(QStyle::SH_Widget_Animation_Duration) != 0},
#ifdef Q_OS_LINUX
            {"kdeAccent", kdeAccent},
            {"svgIcons", svgIcons},
            {"dpi", QApplication::primaryScreen()->logicalDotsPerInch()},
#endif
            {"session", session}
        };
    }

    bool eventFilter(QObject *window, QEvent *event) override
    {
        switch (event->type()) {
        case QEvent::ApplicationFontChange:
        case QEvent::ApplicationPaletteChange:
        case QEvent::ThemeChange:
        case QEvent::StyleChange:
            window->setProperty("desktopHints", values());
            break;
        default:
            break;
        }
        return false;
    }

private:
    const QString session = qEnvironmentVariable("XDG_CURRENT_DESKTOP", qEnvironmentVariable("XDG_SESSION_DESKTOP"));
#ifdef Q_OS_LINUX
    const bool svgIcons = session.split(':').contains("GNOME", Qt::CaseInsensitive)
        && QImageReader::supportedImageFormats().contains("svg");
    QString kdeAccent;
#endif
};

class KopuzTranslator final : public QTranslator {
public:
    using QTranslator::QTranslator;

    QString translate(const char *context, const char *sourceText,
                      const char *disambiguation, int n) const override
    {
        Q_UNUSED(context);
        Q_UNUSED(disambiguation);
        Q_UNUSED(n);
        if (!sourceText || !*sourceText) {
            return {};
        }
        char *translated = kopuz_translate_text(sourceText);
        if (!translated) {
            return {};
        }
        QString out = QString::fromUtf8(translated);
        kopuz_free_string(translated);
        return out;
    }
};

} // namespace

extern "C" bool kopuz_export_image(const unsigned char *data, size_t size,
                                   const char *path, size_t len)
{
    const auto image = QImage::fromData(QByteArrayView(reinterpret_cast<const char *>(data), size));
    if (image.isNull())
        return false;
    if (!len) {
        QBuffer png;
        if (!png.open(QIODevice::WriteOnly) || !image.save(&png, "PNG"))
            return false;
        auto *mime = new QMimeData;
        mime->setImageData(image);
        mime->setData(QStringLiteral("image/png"), png.data());
        auto *clipboard = QApplication::clipboard();
        clipboard->setMimeData(mime);
        const auto copied = clipboard->image();
        return !copied.isNull() && copied.size() == image.size()
            && copied.convertToFormat(QImage::Format_ARGB32_Premultiplied)
                == image.convertToFormat(QImage::Format_ARGB32_Premultiplied);
    }
    QSaveFile file(QString::fromUtf8(path, len));
    return file.open(QIODevice::WriteOnly) && image.save(&file, "PNG") && file.commit();
}

extern "C" void kopuz_retranslate()
{
    if (g_engine) {
        g_engine->retranslate();
    }
}

extern "C" int kopuz_exec(const char *url, const char *open)
{
    static int argc = 1;
    static char name[] = "kopuz-qt";
    static char *argv[] = { name, nullptr };
    QApplication app(argc, argv);
    const auto message = QJsonDocument::fromJson(open).object();
    const auto nameShown = message["name"].toString();
    QApplication::setApplicationName(nameShown);
    QApplication::setApplicationDisplayName(nameShown);
    QApplication::setOrganizationName(QStringLiteral("Kopuz"));
    QApplication::setDesktopFileName(message["desktop"].toString());
    QApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Kopuz/assets/logo.png")));
    OpenRequests requests(message["address"].toString(), message["tcp"].toBool());
    app.installEventFilter(&requests);
    if (requests.handedOff(message["launch"].toObject()))
        return 0;
    KopuzTranslator translator;
    app.installTranslator(&translator);
    QQmlApplicationEngine engine;
    g_engine = &engine;
    DesktopHints hints;
    hints.prepareWindow();
    engine.setInitialProperties({{"desktopHints", hints.values()}});
    engine.load(QUrl(QString::fromUtf8(url)));
    if (engine.rootObjects().isEmpty()) {
        g_engine = nullptr;
        return 1;
    }
    hints.attach(engine.rootObjects().first());
    requests.attach(engine.rootObjects().first());
    int code = app.exec();
    g_engine = nullptr;
    return code;
}
