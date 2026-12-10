#include "waveformview.h"

#include <QJsonArray>
#include <QMouseEvent>
#include <QPainter>
#include <QPainterPath>

#include <cmath>

namespace {
constexpr int kHDivs = 12;
constexpr int kVDivs = 8;
constexpr double kCodesPerDiv = 25.0;

const QColor kTraceColors[] = {QColor(0xf5, 0xd0, 0x3b), QColor(0x3b, 0xd6, 0xf5),
                               QColor(0xf5, 0x6b, 0xc8), QColor(0x7b, 0xf5, 0x6b)};

QString si(double v, const QString &unit) {
    const double a = std::fabs(v);
    struct P { double s; const char *p; };
    static const P ps[] = {{1e9, "G"}, {1e6, "M"}, {1e3, "k"}, {1, ""},
                           {1e-3, "m"}, {1e-6, "µ"}, {1e-9, "n"}, {1e-12, "p"}};
    for (const P &p : ps) {
        if (a >= p.s * 0.9995 || p.s == 1e-12) {
            return QString::number(v / p.s, 'g', 4) + " " + p.p + unit;
        }
    }
    return QString::number(v) + " " + unit;
}
}  // namespace

WaveformView::WaveformView(QWidget *parent) : QWidget(parent) {
    setMinimumSize(480, 320);
    setMouseTracking(true);
    setAttribute(Qt::WA_OpaquePaintEvent);
}

void WaveformView::setCapture(const QJsonObject &cap) {
    m_traces.clear();
    m_dt = cap.value("dt").toDouble(0);
    m_t0 = cap.value("t0").toDouble(0);
    for (const QJsonValue &cv : cap.value("channels").toArray()) {
        const QJsonObject c = cv.toObject();
        Trace t;
        t.name = c.value("name").toString();
        t.voltsPerDiv = c.value("volts_per_div").toDouble(0);
        t.offsetCodes = c.value("offset_codes").toDouble(0);
        for (const QJsonValue &v : c.value("raw").toArray()) {
            t.codes.append(v.toDouble());
        }
        m_traces.append(t);
    }
    update();
}

void WaveformView::paintEvent(QPaintEvent *) {
    QPainter p(this);
    p.fillRect(rect(), QColor(0x10, 0x12, 0x16));
    p.setRenderHint(QPainter::Antialiasing, true);

    const QRectF plot = QRectF(rect()).adjusted(8, 8, -8, -28);
    const double dx = plot.width() / kHDivs, dy = plot.height() / kVDivs;

    // Graticule: dotted divisions, solid centre axes.
    QPen grid(QColor(0x40, 0x46, 0x50), 1, Qt::DotLine);
    p.setPen(grid);
    for (int i = 0; i <= kHDivs; ++i) p.drawLine(QPointF(plot.left() + i * dx, plot.top()), QPointF(plot.left() + i * dx, plot.bottom()));
    for (int j = 0; j <= kVDivs; ++j) p.drawLine(QPointF(plot.left(), plot.top() + j * dy), QPointF(plot.right(), plot.top() + j * dy));
    p.setPen(QPen(QColor(0x60, 0x68, 0x74), 1));
    p.drawLine(QPointF(plot.center().x(), plot.top()), QPointF(plot.center().x(), plot.bottom()));
    p.drawLine(QPointF(plot.left(), plot.center().y()), QPointF(plot.right(), plot.center().y()));

    if (m_traces.isEmpty()) {
        p.setPen(QColor(0x90, 0x98, 0xa4));
        p.drawText(plot, Qt::AlignCenter, tr("No capture yet. Connect, then Single or Live."));
        return;
    }

    p.save();
    p.setClipRect(plot);
    for (int k = 0; k < m_traces.size(); ++k) {
        const Trace &t = m_traces[k];
        const int n = t.codes.size();
        if (n < 2) continue;
        QPainterPath path;
        for (int i = 0; i < n; ++i) {
            const double x = plot.left() + plot.width() * i / (n - 1);
            const double y = plot.center().y() - t.codes[i] / kCodesPerDiv * dy;
            if (i == 0) path.moveTo(x, y); else path.lineTo(x, y);
        }
        p.setPen(QPen(kTraceColors[k % 4], 1.5));
        p.drawPath(path);
        // Ground marker at the channel's offset.
        const double gy = plot.center().y() - t.offsetCodes / kCodesPerDiv * dy;
        p.setBrush(kTraceColors[k % 4]);
        p.setPen(Qt::NoPen);
        p.drawPolygon(QPolygonF({QPointF(plot.left(), gy - 5), QPointF(plot.left() + 8, gy), QPointF(plot.left(), gy + 5)}));
    }
    p.restore();

    // Status line: scales per channel, timebase, cursor readout.
    QString status;
    for (int k = 0; k < m_traces.size(); ++k) {
        const Trace &t = m_traces[k];
        status += QString("%1 %2/div   ").arg(t.name, t.voltsPerDiv > 0 ? si(t.voltsPerDiv, "V") : "?");
    }
    if (m_dt > 0 && !m_traces.isEmpty()) {
        const int n = m_traces.first().codes.size();
        status += QString("%1/div   ").arg(si(m_dt * n / kHDivs, "s"));
        if (m_cursorX >= plot.left() && m_cursorX <= plot.right() && n > 1) {
            const double frac = (m_cursorX - plot.left()) / plot.width();
            const int i = std::clamp(static_cast<int>(std::lround(frac * (n - 1))), 0, n - 1);
            status += QString("t=%1").arg(si(m_t0 + m_dt * i, "s"));
            for (const Trace &t : m_traces) {
                if (t.voltsPerDiv > 0 && i < t.codes.size()) {
                    status += QString("  %1=%2").arg(t.name, si((t.codes[i] - t.offsetCodes) * t.voltsPerDiv / kCodesPerDiv, "V"));
                }
            }
            p.setPen(QPen(QColor(0xc0, 0xc8, 0xd0), 1, Qt::DashLine));
            p.drawLine(QPointF(m_cursorX, plot.top()), QPointF(m_cursorX, plot.bottom()));
        }
    }
    p.setPen(QColor(0xd0, 0xd6, 0xde));
    p.drawText(QRectF(plot.left(), plot.bottom() + 4, plot.width(), 20), Qt::AlignLeft | Qt::AlignVCenter, status);
}

void WaveformView::mouseMoveEvent(QMouseEvent *e) {
    m_cursorX = static_cast<int>(e->position().x());
    update();
}

void WaveformView::leaveEvent(QEvent *) {
    m_cursorX = -1;
    update();
}
