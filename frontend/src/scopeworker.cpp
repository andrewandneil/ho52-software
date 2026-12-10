#include "scopeworker.h"

#include <QDateTime>
#include <QJsonDocument>
#include <QTimer>

#include "ho52.h"

namespace {
QString take(char *s) {
    QString r = s ? QString::fromUtf8(s) : QString();
    ho52_free_string(s);
    return r;
}
}  // namespace

ScopeWorker::ScopeWorker(QObject *parent) : QObject(parent) {}

ScopeWorker::~ScopeWorker() { ho52_close(m_scope); }

void ScopeWorker::fail(const QString &what, char *err) {
    QString msg = what + ": " + take(err);
    emit error(msg);
    // Lost the device: drop the handle so the next action reopens it.
    if (msg.contains("USB", Qt::CaseInsensitive) || msg.contains("timed out")) {
        disconnectScope();
    }
}

bool ScopeWorker::ensureOpen() {
    if (m_scope) return true;
    connectScope();
    return m_scope != nullptr;
}

void ScopeWorker::connectScope() {
    if (m_scope) return;
    char *err = nullptr;
    m_scope = ho52_open(nullptr, &err);
    if (!m_scope) {
        emit error("Connect: " + take(err));
        return;
    }
    char *idn = ho52_query(m_scope, "*IDN?", &err);
    emit connected(idn ? take(idn) : QStringLiteral("(no *IDN? reply: %1)").arg(take(err)));
}

void ScopeWorker::disconnectScope() {
    if (m_live) m_live->stop();
    if (!m_scope) return;
    ho52_close(m_scope);
    m_scope = nullptr;
    emit disconnected();
}

void ScopeWorker::capture() {
    if (m_busy || !ensureOpen()) return;
    m_busy = true;
    char *err = nullptr;
    char *json = ho52_capture_json(m_scope, &err);
    m_busy = false;
    if (!json) {
        if (m_live) m_live->stop();
        fail("Capture", err);
        return;
    }
    QJsonParseError pe;
    QJsonDocument doc = QJsonDocument::fromJson(take(json).toUtf8(), &pe);
    if (!doc.isObject()) {
        emit error("Capture: bad JSON from driver: " + pe.errorString());
        return;
    }
    emit captured(doc.object());
}

void ScopeWorker::setLive(bool on, int intervalMs) {
    if (!m_live) {
        m_live = new QTimer(this);
        connect(m_live, &QTimer::timeout, this, &ScopeWorker::capture);
    }
    if (on && ensureOpen()) {
        m_live->start(intervalMs);
    } else {
        m_live->stop();
    }
}

void ScopeWorker::send(const QString &cmd) {
    if (!ensureOpen()) return;
    char *err = nullptr;
    if (ho52_send(m_scope, cmd.toUtf8().constData(), &err) != 0) {
        fail(cmd, err);
        return;
    }
    emit reply(cmd, QString());
}

void ScopeWorker::query(const QString &cmd) {
    if (!ensureOpen()) return;
    char *err = nullptr;
    char *r = ho52_query(m_scope, cmd.toUtf8().constData(), &err);
    if (!r) {
        fail(cmd, err);
        return;
    }
    emit reply(cmd, take(r));
}

void ScopeWorker::screenshot() {
    // The scope never answers its own screenshot command, so take a fresh
    // capture and draw it with the driver's PNG renderer.
    if (m_busy || !ensureOpen()) return;
    m_busy = true;
    char *err = nullptr;
    char *json = ho52_capture_json(m_scope, &err);
    m_busy = false;
    if (!json) {
        fail("Screenshot", err);
        return;
    }
    const QByteArray captureJson(json);
    ho52_free_string(json);
    QJsonDocument doc = QJsonDocument::fromJson(captureJson);
    if (doc.isObject()) emit captured(doc.object());

    const QByteArray title = QDateTime::currentDateTime().toString("yyyy-MM-dd HH:mm:ss").toUtf8();
    size_t len = 0;
    uint8_t *p = ho52_render_png(captureJson.constData(), 1200, 720, title.constData(), &len, &err);
    if (!p) {
        emit error("Screenshot: " + take(err));
        return;
    }
    QByteArray png(reinterpret_cast<const char *>(p), static_cast<qsizetype>(len));
    ho52_free_bytes(p, len);
    emit screenshotReady(png);
}
