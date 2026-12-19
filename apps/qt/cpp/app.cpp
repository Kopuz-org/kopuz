#include <QtCore/QTranslator>
#include <QtGui/QIcon>
#include <QtQml/QQmlApplicationEngine>
#include <QtWidgets/QApplication>

extern "C" {
char *kopuz_translate_text(const char *source);
void kopuz_free_string(char *ptr);
}

namespace {

QQmlApplicationEngine *g_engine = nullptr;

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

extern "C" void kopuz_retranslate()
{
    if (g_engine) {
        g_engine->retranslate();
    }
}

extern "C" int kopuz_exec(const char *url)
{
    static int argc = 1;
    static char name[] = "kopuz-qt";
    static char *argv[] = { name, nullptr };
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("Kopuz"));
    QApplication::setOrganizationName(QStringLiteral("Kopuz"));
    QApplication::setDesktopFileName(QStringLiteral("moe.kopuz.kopuz.qt"));
    QApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/Kopuz/assets/logo.png")));
    KopuzTranslator translator;
    app.installTranslator(&translator);
    QQmlApplicationEngine engine;
    g_engine = &engine;
    engine.load(QUrl(QString::fromUtf8(url)));
    if (engine.rootObjects().isEmpty()) {
        g_engine = nullptr;
        return 1;
    }
    int code = app.exec();
    g_engine = nullptr;
    return code;
}
