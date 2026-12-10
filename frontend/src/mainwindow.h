#pragma once

#include <QJsonObject>
#include <QMainWindow>
#include <QThread>

class QAction;
class QLabel;
class QLineEdit;
class QPlainTextEdit;
class QSpinBox;
class ScopeWorker;
class WaveformView;

class MainWindow : public QMainWindow {
    Q_OBJECT
public:
    explicit MainWindow(QWidget *parent = nullptr);
    ~MainWindow() override;

signals:
    // Queued to the worker thread.
    void requestConnect();
    void requestDisconnect();
    void requestCapture();
    void requestLive(bool on, int intervalMs);
    void requestSend(const QString &cmd);
    void requestQuery(const QString &cmd);
    void requestScreenshot();

private:
    void onCaptured(const QJsonObject &cap);
    void onScreenshot(const QByteArray &png);
    void submitConsole();
    void saveCsv();
    void log(const QString &line);
    void setConnectedUi(bool on);

    QThread m_thread;
    ScopeWorker *m_worker;
    WaveformView *m_view;
    QLabel *m_measure;
    QPlainTextEdit *m_log;
    QLineEdit *m_console;
    QSpinBox *m_interval;
    QAction *m_connect, *m_live;
    QList<QAction *> m_needsScope;
    QJsonObject m_last;
};
