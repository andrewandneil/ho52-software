// Owns the Rust scope handle and runs every call on its own thread, so the
// UI never blocks on USB.
#pragma once

#include <QByteArray>
#include <QJsonObject>
#include <QObject>
#include <QString>

struct Ho52Scope;
class QTimer;

class ScopeWorker : public QObject {
    Q_OBJECT
public:
    explicit ScopeWorker(QObject *parent = nullptr);
    ~ScopeWorker() override;

public slots:
    void connectScope();
    void disconnectScope();
    void capture();
    void setLive(bool on, int intervalMs);
    void send(const QString &cmd);
    void query(const QString &cmd);
    void screenshot();

signals:
    void connected(const QString &idn);
    void disconnected();
    void captured(const QJsonObject &capture);
    void screenshotReady(const QByteArray &bmp);
    void reply(const QString &cmd, const QString &text);
    void error(const QString &message);

private:
    bool ensureOpen();
    void fail(const QString &what, char *err);

    Ho52Scope *m_scope = nullptr;
    QTimer *m_live = nullptr;
    bool m_busy = false;
};
