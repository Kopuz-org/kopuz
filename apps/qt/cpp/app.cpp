#include "open_requests.h"

#include <QtCore/QEvent>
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
            {"session", qEnvironmentVariable("XDG_CURRENT_DESKTOP",
                                             qEnvironmentVariable("XDG_SESSION_DESKTOP"))}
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
        QApplication::clipboard()->setImage(image);
        return true;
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
    engine.setInitialProperties({{"desktopHints", hints.values()}});
    engine.load(QUrl(QString::fromUtf8(url)));
    if (engine.rootObjects().isEmpty()) {
        g_engine = nullptr;
        return 1;
    }
    engine.rootObjects().first()->installEventFilter(&hints);
    requests.attach(engine.rootObjects().first());
    int code = app.exec();
    g_engine = nullptr;
    return code;
}
