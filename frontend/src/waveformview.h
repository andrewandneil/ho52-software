// Draws a scope-style graticule and the captured traces.
#pragma once

#include <QJsonObject>
#include <QVector>
#include <QWidget>

class WaveformView : public QWidget {
    Q_OBJECT
public:
    explicit WaveformView(QWidget *parent = nullptr);
    void setCapture(const QJsonObject &capture);

protected:
    void paintEvent(QPaintEvent *) override;
    void mouseMoveEvent(QMouseEvent *) override;
    void leaveEvent(QEvent *) override;

private:
    struct Trace {
        QString name;
        QVector<double> codes;  // signed ADC codes, 25 per division
        double voltsPerDiv = 0; // 0 = unknown
        double offsetCodes = 0;
    };
    QVector<Trace> m_traces;
    double m_dt = 0;
    double m_t0 = 0;
    int m_cursorX = -1;
};
