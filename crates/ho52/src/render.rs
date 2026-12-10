//! Render a [`Capture`] to a PNG that looks like the scope's screen: graticule,
//! traces, ground markers, settings and basic measurements.
//!
//! The HO52 firmware does not answer the screenshot command, so this is the
//! way to get a picture of the signal without touching the scope.

use font8x8::{UnicodeFonts, BASIC_FONTS};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, StrokeDash,
    Transform,
};

use crate::error::{Error, Result};
use crate::waveform::{Capture, Channel, HORIZONTAL_DIVS, POINTS_PER_DIV};

const VERTICAL_DIVS: f32 = 8.0;
/// CH1 yellow, CH2 cyan, as on the scope; then spares.
const TRACE: [(u8, u8, u8); 4] = [(0xf5, 0xd0, 0x3b), (0x3b, 0xd6, 0xf5), (0xf5, 0x6b, 0xc8), (0x7b, 0xf5, 0x6b)];
const BG: (u8, u8, u8) = (0x10, 0x12, 0x16);
const GRID: (u8, u8, u8) = (0x44, 0x4a, 0x54);
const AXIS: (u8, u8, u8) = (0x66, 0x6e, 0x7a);
const TEXT: (u8, u8, u8) = (0xd8, 0xdd, 0xe4);
const DIM: (u8, u8, u8) = (0x8a, 0x92, 0x9e);

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub width: u32,
    pub height: u32,
    /// Optional caption drawn at the top right (e.g. a timestamp or note).
    pub title: Option<String>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions { width: 1200, height: 720, title: None }
    }
}

pub fn render_png(cap: &Capture, opt: &RenderOptions) -> Result<Vec<u8>> {
    let mut c = Canvas::new(opt.width.max(320), opt.height.max(240))?;
    let (w, h) = (c.w(), c.h());
    let text_scale = if w >= 900.0 { 2.0 } else { 1.0 };
    let line_h = 8.0 * text_scale + 8.0;

    c.pm.fill(rgb(BG, 255));

    // Top bar: run state, timebase, sample rate, trigger.
    let hdr = &cap.header;
    let mut top = vec![("HO52".to_string(), TEXT)];
    if let Some(r) = hdr.text(&["RUNSTATUS"]) {
        top.push((r.to_uppercase(), if r.eq_ignore_ascii_case("stop") { (0xf5, 0x5b, 0x5b) } else { (0x6b, 0xe0, 0x7b) }));
    }
    if let Some(t) = hdr.text(&["TIMEBASE", "SCALE"]) {
        top.push((format!("{t}/div"), TEXT));
    }
    if let Some(r) = hdr.text(&["SAMPLE", "SAMPLERATE"]) {
        top.push((r, DIM));
    }
    let trig = [
        hdr.text(&["Trig", "Items", "Channel"]),
        hdr.text(&["Trig", "Items", "Edge"]),
        hdr.text(&["Trig", "Items", "Level"]),
        hdr.text(&["Trig", "Items", "Sweep"]),
    ];
    if trig.iter().any(Option::is_some) {
        let t: Vec<String> = trig.into_iter().flatten().collect();
        top.push((format!("Trig {}", t.join(" ")), DIM));
    }
    let mut x = 10.0;
    for (s, col) in &top {
        x = c.text(x, 8.0, s, text_scale, *col) + 8.0 * text_scale * 2.0;
    }
    if let Some(t) = &opt.title {
        let tw = text_width(t, text_scale);
        c.text(w - tw - 10.0, 8.0, t, text_scale, DIM);
    }

    // Status lines (one or more per channel, wrapped to the image width) are
    // laid out first so the plot can take whatever height is left.
    let status: Vec<(usize, Vec<String>)> = cap
        .channels
        .iter()
        .enumerate()
        .map(|(k, ch)| {
            let indent = text_width(&ch.name, text_scale) + 8.0 * text_scale;
            (k, wrap(&channel_parts(ch), w - 20.0 - indent, text_scale))
        })
        .collect();
    let n_lines = status.iter().map(|(_, l)| l.len()).sum::<usize>().max(1) as f32;

    // Plot area keeps the 12:8 division aspect, centred in the space left
    // between the top bar and the status lines.
    let top_y = line_h + 8.0;
    let bottom_y = h - n_lines * line_h - 10.0;
    // Leave room on the left for the ground markers and up to two labels.
    let avail_w = w - 2.0 * (20.0 + 2.0 * 8.0 * text_scale);
    let avail_h = (bottom_y - top_y).max(80.0);
    let div = (avail_w / HORIZONTAL_DIVS as f32).min(avail_h / VERTICAL_DIVS);
    let pw = div * HORIZONTAL_DIVS as f32;
    let ph = div * VERTICAL_DIVS;
    let px = (w - pw) / 2.0;
    let py = top_y + (avail_h - ph) / 2.0;
    let cy = py + ph / 2.0;

    // Graticule.
    let dotted = Stroke { width: 1.0, dash: StrokeDash::new(vec![1.0, 3.0], 0.0), ..Default::default() };
    for i in 0..=HORIZONTAL_DIVS as i32 {
        let gx = px + i as f32 * div;
        c.line(gx, py, gx, py + ph, GRID, &dotted);
    }
    for j in 0..=VERTICAL_DIVS as i32 {
        let gy = py + j as f32 * div;
        c.line(px, gy, px + pw, gy, GRID, &dotted);
    }
    let solid = Stroke { width: 1.0, ..Default::default() };
    c.line(px + pw / 2.0, py, px + pw / 2.0, py + ph, AXIS, &solid);
    c.line(px, cy, px + pw, cy, AXIS, &solid);
    c.rect_outline(px, py, pw, ph, AXIS);

    if cap.channels.is_empty() {
        let msg = "No channels enabled";
        c.text(px + (pw - text_width(msg, text_scale)) / 2.0, cy - 4.0 * text_scale, msg, text_scale, DIM);
    }

    // Traces, clipped to the plot like the scope does.
    let clip = Rect::from_xywh(px, py, pw, ph).unwrap();
    let mut marker_ys: Vec<f32> = Vec::new();
    for (k, ch) in cap.channels.iter().enumerate() {
        let col = TRACE[k % TRACE.len()];
        let n = ch.raw.len();
        if n >= 2 {
            let mut pb = PathBuilder::new();
            for (i, &code) in ch.raw.iter().enumerate() {
                let x = px + pw * i as f32 / (n - 1) as f32;
                let y = (cy - code as f32 / POINTS_PER_DIV as f32 * div).clamp(py - 2.0, py + ph + 2.0);
                if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
            }
            if let Some(path) = pb.finish() {
                let s = Stroke { width: 1.8, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Default::default() };
                c.stroke_clipped(&path, col, &s, clip);
            }
        }
        // Ground marker on the left edge, channel number beside it.
        let gy = (cy - ch.offset_codes as f32 / POINTS_PER_DIV as f32 * div).clamp(py + 8.0, py + ph - 8.0);
        let mut pb = PathBuilder::new();
        pb.move_to(px - 12.0, gy - 8.0);
        pb.line_to(px - 1.0, gy);
        pb.line_to(px - 12.0, gy + 8.0);
        pb.close();
        if let Some(p) = pb.finish() {
            c.fill(&p, col);
        }
        // Markers at the same height: stagger the labels so both stay readable.
        let overlaps = marker_ys.iter().filter(|&&y| (y - gy).abs() < 8.0 * text_scale + 2.0).count();
        marker_ys.push(gy);
        let label = ch.name.trim_start_matches("CH");
        let lw = text_width(label, text_scale);
        let lx = px - 15.0 - lw - overlaps as f32 * (lw + 4.0);
        c.text(lx, gy - 4.0 * text_scale, label, text_scale, col);
    }

    // Channel status: scale, coupling, probe, measurements.
    let mut y = bottom_y + 6.0;
    for (k, lines) in &status {
        let ch = &cap.channels[*k];
        let x = c.text(10.0, y, &ch.name, text_scale, TRACE[k % TRACE.len()]) + 8.0 * text_scale;
        for line in lines {
            c.text(x, y, line, text_scale, TEXT);
            y += line_h;
        }
    }

    c.pm.encode_png().map_err(|e| Error::Protocol(format!("PNG encode: {e}")))
}

/// Greedy word wrap of `parts` (joined by two spaces) into lines of at most
/// `max_w` pixels.
fn wrap(parts: &[String], max_w: f32, scale: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for p in parts {
        let cur = lines.last_mut().unwrap();
        let candidate = if cur.is_empty() { p.clone() } else { format!("{cur}  {p}") };
        if cur.is_empty() || text_width(&candidate, scale) <= max_w {
            *cur = candidate;
        } else {
            lines.push(p.clone());
        }
    }
    lines
}

fn channel_parts(ch: &Channel) -> Vec<String> {
    let mut parts = Vec::new();
    match ch.volts_per_div {
        Some(v) => parts.push(format!("{}/div", si(v, "V"))),
        None => parts.push("?/div".into()),
    }
    if let Some(c) = &ch.coupling {
        parts.push(c.clone());
    }
    parts.push(format!("{}X", trim_num(ch.probe)));
    if let Some(v) = &ch.volts {
        let min = v.iter().cloned().fold(f64::INFINITY, f64::min);
        let max = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
        parts.push(format!("Vpp {}", si(max - min, "V")));
        parts.push(format!("Max {}", si(max, "V")));
        parts.push(format!("Min {}", si(min, "V")));
        parts.push(format!("Mean {}", si(mean, "V")));
    }
    if let Some(f) = ch.frequency_hz.filter(|f| *f > 0.0) {
        parts.push(format!("Freq {}", si(f, "Hz")));
    }
    if ch.raw.iter().any(|&x| x <= -127 || x >= 127) {
        parts.push("CLIPPED".into());
    }
    parts
}

/// Engineering notation with an SI prefix, ASCII only (`u` for micro).
pub fn si(v: f64, unit: &str) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("0{unit}");
    }
    const P: [(f64, &str); 8] = [(1e9, "G"), (1e6, "M"), (1e3, "k"), (1.0, ""), (1e-3, "m"), (1e-6, "u"), (1e-9, "n"), (1e-12, "p")];
    let a = v.abs();
    let (s, p) = P.iter().copied().find(|(s, _)| a >= s * 0.9995).unwrap_or(P[7]);
    format!("{}{p}{unit}", sig3(v / s))
}

/// Three significant figures for a value in [1, 1000), trailing zeros dropped.
fn sig3(v: f64) -> String {
    let d = match v.abs() {
        a if a >= 100.0 => 0,
        a if a >= 10.0 => 1,
        _ => 2,
    };
    let s = format!("{v:.d$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// Up to three decimals, trailing zeros dropped.
fn trim_num(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

fn text_width(s: &str, scale: f32) -> f32 {
    s.chars().count() as f32 * 8.0 * scale
}

fn rgb((r, g, b): (u8, u8, u8), a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn paint(col: (u8, u8, u8)) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(rgb(col, 255));
    p.anti_alias = true;
    p
}

struct Canvas {
    pm: Pixmap,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Result<Self> {
        Pixmap::new(w, h)
            .map(|pm| Canvas { pm })
            .ok_or_else(|| Error::Protocol(format!("bad image size {w}x{h}")))
    }

    fn w(&self) -> f32 {
        self.pm.width() as f32
    }

    fn h(&self) -> f32 {
        self.pm.height() as f32
    }

    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, col: (u8, u8, u8), s: &Stroke) {
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        if let Some(p) = pb.finish() {
            let mut pt = paint(col);
            pt.anti_alias = false;
            self.pm.stroke_path(&p, &pt, s, Transform::identity(), None);
        }
    }

    fn rect_outline(&mut self, x: f32, y: f32, w: f32, h: f32, col: (u8, u8, u8)) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            let p = PathBuilder::from_rect(r);
            self.pm.stroke_path(&p, &paint(col), &Stroke::default(), Transform::identity(), None);
        }
    }

    fn fill(&mut self, p: &tiny_skia::Path, col: (u8, u8, u8)) {
        self.pm.fill_path(p, &paint(col), FillRule::Winding, Transform::identity(), None);
    }

    fn stroke_clipped(&mut self, p: &tiny_skia::Path, col: (u8, u8, u8), s: &Stroke, clip: Rect) {
        let mut mask = tiny_skia::Mask::new(self.pm.width(), self.pm.height()).unwrap();
        mask.fill_path(&PathBuilder::from_rect(clip), FillRule::Winding, false, Transform::identity());
        self.pm.stroke_path(p, &paint(col), s, Transform::identity(), Some(&mask));
    }

    /// Draw `s` with the 8x8 bitmap font; returns the x after the last glyph.
    fn text(&mut self, x: f32, y: f32, s: &str, scale: f32, col: (u8, u8, u8)) -> f32 {
        let mut pt = paint(col);
        pt.anti_alias = false;
        let mut cx = x;
        for ch in s.chars() {
            let glyph = BASIC_FONTS.get(ch).or_else(|| BASIC_FONTS.get('?')).unwrap_or([0; 8]);
            for (row, bits) in glyph.iter().enumerate() {
                for col_i in 0..8 {
                    if bits & (1 << col_i) != 0 {
                        if let Some(r) = Rect::from_xywh(
                            cx + col_i as f32 * scale,
                            y + row as f32 * scale,
                            scale,
                            scale,
                        ) {
                            self.pm.fill_rect(r, &pt, Transform::identity(), None);
                        }
                    }
                }
            }
            cx += 8.0 * scale;
        }
        cx
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waveform::{Capture, Header};

    #[test]
    fn si_format() {
        assert_eq!(si(2.0, "V"), "2V");
        assert_eq!(si(0.2, "V"), "200mV");
        assert_eq!(si(1.5e-6, "s"), "1.5us");
        assert_eq!(si(1000.0, "Hz"), "1kHz");
        assert_eq!(si(0.0, "V"), "0V");
        assert_eq!(si(0.275467, "V"), "275mV");
        assert_eq!(si(1.2345, "V"), "1.23V");
    }

    #[test]
    fn renders_valid_png() {
        let h = Header(serde_json::json!({
            "RUNSTATUS": "RUN",
            "TIMEBASE": {"SCALE": "500us", "HOFFSET": 0},
            "SAMPLE": {"SAMPLERATE": "1MSa/s"},
            "Trig": {"Items": {"Channel": "CH1", "Edge": "RISE", "Level": "1V", "Sweep": "AUTO"}},
            "CHANNEL": [
                {"NAME": "CH1", "DISPLAY": "ON", "SCALE": "100mV", "PROBE": "10X", "OFFSET": 25, "COUPLING": "DC"},
                {"NAME": "CH2", "DISPLAY": "ON", "SCALE": "1V", "PROBE": "1X", "OFFSET": -50, "COUPLING": "AC"}
            ]
        }));
        let sine: Vec<i16> = (0..300).map(|i| (60.0 * (i as f64 / 20.0).sin()) as i16 + 25).collect();
        let square: Vec<i16> = (0..300).map(|i| if (i / 25) % 2 == 0 { 0 } else { -100 }).collect();
        let cap = Capture::build(h, vec![("CH1".into(), sine), ("CH2".into(), square)]);
        let png = render_png(&cap, &RenderOptions { title: Some("test".into()), ..Default::default() }).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        if let Ok(dir) = std::env::var("HO52_RENDER_TEST_OUT") {
            std::fs::write(format!("{dir}/render-test.png"), &png).unwrap();
        }
    }
}
