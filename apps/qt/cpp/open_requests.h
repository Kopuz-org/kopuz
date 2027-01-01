#pragma once

#include <memory>
#include <utility>

#include <QtCore/QCoreApplication>
#include <QtCore/QCryptographicHash>
#include <QtCore/QDir>
#include <QtCore/QFileInfo>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QLockFile>
#include <QtCore/QPointer>
#include <QtCore/QStandardPaths>
#include <QtCore/QThread>
#include <QtCore/QTimer>
#include <QtGui/QFileOpenEvent>
#include <QtNetwork/QLocalServer>
#include <QtNetwork/QLocalSocket>

class OpenRequests final : public QObject {
    QLockFile lock;
    QLocalServer server;
    QPointer<QObject> window;
    QList<QVariantMap> waiting;
    QStringList files;
    QStringList links;

    static QString lockPath(const QString &address, bool tcp)
    {
        if (!tcp && !address.isEmpty()) {
            const QFileInfo socket(address);
            QDir().mkpath(socket.absolutePath());
            return socket.absoluteFilePath() + QStringLiteral(".qt.lock");
        }
        const QString dir = QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
        QDir().mkpath(dir);
        const auto key = QCryptographicHash::hash(address.toUtf8(), QCryptographicHash::Sha256).toHex();
        return dir + QStringLiteral("/qt-") + QString::fromLatin1(key) + QStringLiteral(".lock");
    }

    static QString endpoint(qint64 pid)
    {
        return QStringLiteral("kopuz-qt-%1").arg(pid);
    }

    void deliver(const QVariantMap &request)
    {
        if (!window) {
            waiting.append(request);
            return;
        }
        QMetaObject::invokeMethod(window, "acceptOpen", Q_ARG(QVariant, QVariant(request)));
    }

    void receive(QLocalSocket *client)
    {
        client->setParent(this);
        connect(client, &QLocalSocket::disconnected, client, &QObject::deleteLater);
        auto *deadline = new QTimer(client);
        deadline->setSingleShot(true);
        deadline->setInterval(5000);
        connect(deadline, &QTimer::timeout, client, &QLocalSocket::abort);
        deadline->start();
        auto handled = std::make_shared<bool>(false);
        const auto read = [this, guard = QPointer<QLocalSocket>(client), timer = QPointer<QTimer>(deadline), handled] {
            if (!guard || *handled)
                return;
            if (guard->bytesAvailable() > 1024 * 1024) {
                guard->abort();
                return;
            }
            if (!guard->canReadLine())
                return;
            *handled = true;
            if (timer)
                timer->stop();
            const auto body = QJsonDocument::fromJson(guard->readLine()).object();
            if (!body.isEmpty()) {
                deliver(body.toVariantMap());
                if (!guard)
                    return;
                guard->write("ok\n");
                guard->flush();
            }
            if (guard)
                guard->disconnectFromServer();
        };
        connect(client, &QLocalSocket::readyRead, this, read);
        read();
    }

public:
    OpenRequests(const QString &address, bool tcp) : lock(lockPath(address, tcp)) {}

    bool handedOff(const QJsonObject &request)
    {
        lock.setStaleLockTime(0);
        if (lock.tryLock()) {
            server.setSocketOptions(QLocalServer::UserAccessOption);
            connect(&server, &QLocalServer::newConnection, this, [this] {
                while (auto *client = server.nextPendingConnection())
                    receive(client);
            });
            const QString name = endpoint(QCoreApplication::applicationPid());
            QLocalServer::removeServer(name);
            if (!server.listen(name))
                qWarning("Could not listen for files and links");
        } else if (!request["links"].toArray().isEmpty() || !request["files"].toArray().isEmpty()) {
            qint64 pid = 0;
            if (lock.getLockInfo(&pid, nullptr, nullptr)) {
                for (int attempt = 0; attempt < 20; ++attempt) {
                    QLocalSocket client;
                    client.connectToServer(endpoint(pid));
                    if (client.waitForConnected(100)) {
                        client.write(QJsonDocument(request).toJson(QJsonDocument::Compact) + '\n');
                        client.flush();
                        if (client.waitForBytesWritten(5000) && client.waitForReadyRead(5000)
                            && client.readLine() == "ok\n")
                            return true;
                        break;
                    }
                    QThread::msleep(25);
                }
            }
        }
        if (!request.isEmpty())
            deliver(request.toVariantMap());
        return false;
    }

    void attach(QObject *root)
    {
        window = root;
        for (const auto &item : std::as_const(waiting))
            deliver(item);
        waiting.clear();
    }

    bool eventFilter(QObject *, QEvent *event) override
    {
        if (event->type() != QEvent::FileOpen)
            return false;
        const auto url = static_cast<QFileOpenEvent *>(event)->url();
        if (url.isLocalFile())
            files.append(url.toLocalFile());
        else
            links.append(url.toString(QUrl::FullyEncoded));
        QTimer::singleShot(0, this, [this] {
            if (!files.isEmpty() || !links.isEmpty()) {
                deliver({{"links", links}, {"files", files}});
                files.clear();
                links.clear();
            }
        });
        return true;
    }
};
