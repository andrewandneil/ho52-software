#include "mainwindow.h"

#include <QDateTime>
#include <QDockWidget>
#include <QFile>
#include <QFileDialog>
#include <QJsonArray>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QSpinBox>
#include <QStatusBar>
#include <QTextStream>
#include <QToolBar>
#include <QVBoxLayout>

#include <algorithm>
#include <cmath>

#include "scopeworker.h"
#include "waveformview.h"

MainWindow::MainWindow(QWidget *parent) : QMainWindow(parent), m_worker(new ScopeWorker) {
    setWindowTitle(tr("HO52 Oscilloscope"));
    resize(1100, 680);

    m_view = new WaveformView;
    setCentralWidget(m_view);

    // Toolbar.
    QToolBar *tb = addToolBar(tr("Scope"));
    tb->setMovable(false);
    m_connect = tb->addAction(tr("Connect"));
    m_connect->setCheckable(true);
    tb->addSeparator();
    QAction *single = tb->addAction(tr("Single"));
    m_live = tb->addAction(tr("Live"));
    m_live->setCheckable(true);
    m_interval = new QSpinBox;
    m_interval->setRange(100, 10000);
    m_interval->setSingleStep(100);
    m_interval->setValue(300);
    m_interval->setSuffix(tr(" ms"));
    m_interval->setToolTip(tr("Live refresh interval"));
    tb->addWidget(m_interval);
    tb->addSeparator();
    QAction *run = tb->addAction(tr("Run"));
    QAction *stop = tb->addAction(tr("Stop"));
    QAction *autoset = tb->addAction(tr("Auto"));
    tb->addSeparator();
    QAction *shot = tb->addAction(tr("Screenshot…"));
    shot->setToolTip(tr("Capture now and save it as a PNG"));
    QAction *csv = tb->addAction(tr("Save CSV…"));
    m_needsScope = {single, m_live, run, stop, autoset, shot};

    // Measurement panel.
    auto *measDock = new QDockWidget(tr("Measurements"), this);
    measDock->setFeatures(QDockWidget::DockWidgetMovable | QDockWidget::DockWidgetFloatable);
    m_measure = new QLabel(tr("—"));
    m_measure->setAlignment(Qt::AlignTop | Qt::AlignLeft);
    m_measure->setTextInteractionFlags(Qt::TextSelectableByMouse);
    m_measure->setMargin(8);
    m_measure->setMinimumWidth(220);
    measDock->setWidget(m_measure);
    addDockWidget(Qt::RightDockWidgetArea, measDock);

    // SCPI console.
    auto *conDock = new QDockWidget(tr("SCPI console"), this);
    conDock->setFeatures(QDockWidget::DockWidgetMovable | QDockWidget::DockWidgetFloatable);
    auto *conWidget = new QWidget;
    auto *conLayout = new QVBoxLayout(conWidget);
    conLayout->setContentsMargins(4, 4, 4, 4);
    m_log = new QPlainTextEdit;
    m_log->setReadOnly(true);
    m_log->setMaximumBlockCount(2000);
    m_log->setFont(QFont("monospace"));
    m_console = new QLineEdit;
    m_console->setPlaceholderText(tr("SCPI command, e.g. *IDN?  (a '?' sends it as a query)"));
    conLayout->addWidget(m_log);
    conLayout->addWidget(m_console);
    conDock->setWidget(conWidget);
    addDockWidget(Qt::BottomDockWidgetArea, conDock);

    // Worker thread wiring: every scope call runs off the UI thread.
    m_worker->moveToThread(&m_thread);
    connect(&m_thread, &QThread::finished, m_worker, &QObject::deleteLater);
    connect(this, &MainWindow::requestConnect, m_worker, &ScopeWorker::connectScope);
    connect(this, &MainWindow::requestDisconnect, m_worker, &ScopeWorker::disconnectScope);
    connect(this, &MainWindow::requestCapture, m_worker, &ScopeWorker::capture);
    connect(this, &MainWindow::requestLive, m_worker, &ScopeWorker::setLive);
    connect(this, &MainWindow::requestSend, m_worker, &ScopeWorker::send);
    connect(this, &MainWindow::requestQuery, m_worker, &ScopeWorker::query);
    connect(this, &MainWindow::requestScreenshot, m_worker, &ScopeWorker::screenshot);
    connect(m_worker, &ScopeWorker::connected, this, [this](const QString &idn) {
        setConnectedUi(true);
        log("Connected: " + idn);
        statusBar()->showMessage(idn);
    });
    connect(m_worker, &ScopeWorker::disconnected, this, [this] {
        setConnectedUi(false);
        log("Disconnected");
        statusBar()->showMessage(tr("Disconnected"));
    });
    connect(m_worker, &ScopeWorker::captured, this, &MainWindow::onCaptured);
    connect(m_worker, &ScopeWorker::screenshotReady, this, &MainWindow::onScreenshot);
    connect(m_worker, &ScopeWorker::reply, this, [this](const QString &cmd, const QString &text) {
        log("> " + cmd + (text.isEmpty() ? QString() : "\n" + text));
    });
    connect(m_worker, &ScopeWorker::error, this, [this](const QString &msg) {
        log("! " + msg);
        statusBar()->showMessage(msg, 8000);
        if (msg.startsWith("Connect")) setConnectedUi(false);
    });
    m_thread.start();

    // UI actions.
    connect(m_connect, &QAction::triggered, this, [this](bool on) {
        if (on) emit requestConnect(); else emit requestDisconnect();
    });
    connect(single, &QAction::triggered, this, &MainWindow::requestCapture);
    connect(m_live, &QAction::toggled, this, [this](bool on) { emit requestLive(on, m_interval->value()); });
    connect(m_interval, &QSpinBox::valueChanged, this, [this](int ms) {
        if (m_live->isChecked()) emit requestLive(true, ms);
    });
    connect(run, &QAction::triggered, this, [this] { emit requestSend(":RUNning RUN"); });
    connect(stop, &QAction::triggered, this, [this] { emit requestSend(":RUNning STOP"); });
    connect(autoset, &QAction::triggered, this, [this] { emit requestSend(":AUTO"); });
    connect(shot, &QAction::triggered, this, &MainWindow::requestScreenshot);
    connect(csv, &QAction::triggered, this, &MainWindow::saveCsv);
    connect(m_console, &QLineEdit::returnPressed, this, &MainWindow::submitConsole);

    setConnectedUi(false);
    statusBar()->showMessage(tr("Not connected"));
    emit requestConnect();
}

MainWindow::~MainWindow() {
    emit requestDisconnect();
    m_thread.quit();
    m_thread.wait();
}

void MainWindow::setConnectedUi(bool on) {
    m_connect->setChecked(on);
    m_connect->setText(on ? tr("Disconnect") : tr("Connect"));
    for (QAction *a : m_needsScope) a->setEnabled(on);
    if (!on) m_live->setChecked(false);
}

void MainWindow::log(const QString &line) {
    m_log->appendPlainText(QTime::currentTime().toString("HH:mm:ss ") + line);
}

void MainWindow::submitConsole() {
    const QString cmd = m_console->text().trimmed();
    if (cmd.isEmpty()) return;
    m_console->clear();
    if (cmd.contains('?')) emit requestQuery(cmd); else emit requestSend(cmd);
}

static QString fmt(double v, const char *unit) {
    const double a = std::fabs(v);
    if (a >= 1e6) return QString::number(v / 1e6, 'g', 4) + " M" + unit;
    if (a >= 1e3) return QString::number(v / 1e3, 'g', 4) + " k" + unit;
    if (a >= 1 || a == 0) return QString::number(v, 'g', 4) + " " + unit;
    if (a >= 1e-3) return QString::number(v * 1e3, 'g', 4) + " m" + unit;
    if (a >= 1e-6) return QString::number(v * 1e6, 'g', 4) + " µ" + unit;
    return QString::number(v * 1e9, 'g', 4) + " n" + unit;
}

void MainWindow::onCaptured(const QJsonObject &cap) {
    m_last = cap;
    m_view->setCapture(cap);

    QString html;
    for (const QJsonValue &cv : cap.value("channels").toArray()) {
        const QJsonObject c = cv.toObject();
        html += "<b>" + c.value("name").toString() + "</b>";
        if (c.contains("coupling") && !c.value("coupling").isNull()) html += "  " + c.value("coupling").toString();
        html += "<br>";
        const QJsonArray volts = c.value("volts").toArray();
        if (!volts.isEmpty()) {
            double mn = INFINITY, mx = -INFINITY, sum = 0, sq = 0;
            for (const QJsonValue &v : volts) {
                const double x = v.toDouble();
                mn = std::min(mn, x); mx = std::max(mx, x); sum += x; sq += x * x;
            }
            const double n = volts.size();
            html += QString("Vpp %1<br>Max %2<br>Min %3<br>Mean %4<br>RMS %5<br>")
                        .arg(fmt(mx - mn, "V"), fmt(mx, "V"), fmt(mn, "V"), fmt(sum / n, "V"), fmt(std::sqrt(sq / n), "V"));
        } else {
            html += tr("(no voltage scale in header)<br>");
        }
        const double f = c.value("frequency_hz").toDouble(0);
        if (f > 0) html += "Freq " + fmt(f, "Hz") + "<br>";
        html += "<br>";
    }
    m_measure->setText(html.isEmpty() ? tr("No enabled channels") : html);
}

void MainWindow::onScreenshot(const QByteArray &png) {
    const QString def = QDateTime::currentDateTime().toString("'ho52-'yyyyMMdd-HHmmss'.png'");
    QString path = QFileDialog::getSaveFileName(this, tr("Save screenshot"), def, tr("PNG image (*.png)"));
    if (path.isEmpty()) return;
    if (!path.endsWith(".png", Qt::CaseInsensitive)) path += ".png";
    QFile f(path);
    if (!f.open(QIODevice::WriteOnly) || f.write(png) != png.size()) {
        QMessageBox::warning(this, tr("Screenshot"), tr("Could not write %1").arg(path));
        return;
    }
    log("Saved screenshot " + path);
}

void MainWindow::saveCsv() {
    const QJsonArray chans = m_last.value("channels").toArray();
    if (chans.isEmpty()) {
        QMessageBox::information(this, tr("Save CSV"), tr("Capture a waveform first."));
        return;
    }
    const QString def = QDateTime::currentDateTime().toString("'ho52-'yyyyMMdd-HHmmss'.csv'");
    const QString path = QFileDialog::getSaveFileName(this, tr("Save CSV"), def, tr("CSV (*.csv)"));
    if (path.isEmpty()) return;
    QFile f(path);
    if (!f.open(QIODevice::WriteOnly | QIODevice::Text)) {
        QMessageBox::warning(this, tr("Save CSV"), tr("Could not write %1").arg(path));
        return;
    }
    QTextStream out(&f);
    const double dt = m_last.value("dt").toDouble(0), t0 = m_last.value("t0").toDouble(0);
    out << (dt > 0 ? "time_s" : "index");
    int n = 0;
    for (const QJsonValue &cv : chans) {
        const QJsonObject c = cv.toObject();
        const bool v = !c.value("volts").toArray().isEmpty();
        out << "," << c.value("name").toString() << (v ? "_V" : "_raw");
        n = std::max<int>(n, c.value("raw").toArray().size());
    }
    out << "\n";
    for (int i = 0; i < n; ++i) {
        if (dt > 0) out << QString::number(t0 + dt * i, 'e', 6); else out << i;
        for (const QJsonValue &cv : chans) {
            const QJsonObject c = cv.toObject();
            const QJsonArray v = c.value("volts").toArray();
            const QJsonArray r = c.value("raw").toArray();
            out << ",";
            if (!v.isEmpty()) { if (i < v.size()) out << QString::number(v[i].toDouble(), 'f', 6); }
            else if (i < r.size()) out << r[i].toInt();
        }
        out << "\n";
    }
    log("Saved CSV " + path);
}
