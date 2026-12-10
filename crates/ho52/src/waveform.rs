//! Waveform header and sample decoding.
//!
//! `:DATA:WAVE:SCREEN:HEAD?` returns a JSON object. Owon's software only
//! relies on `CHANNEL[].NAME` and `CHANNEL[].DISPLAY` from it; the other
//! fields are read here with case-insensitive lookups so that firmware
//! differences in key spelling do not break parsing.
//!
//! Each `:DATA:WAVE:SCREEN:CHn?` payload is one signed byte per sample
//! (`SAMPLE.DATALEN` of them): an 8-bit ADC code, 0 at screen centre, with
//! one vertical division spanning [`POINTS_PER_DIV`] codes.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;

/// ADC codes per vertical division (8 divisions span 200 codes).
pub const POINTS_PER_DIV: f64 = 25.0;
/// Horizontal divisions on screen.
pub const HORIZONTAL_DIVS: f64 = 12.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Header(pub Value);

impl Header {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let text = String::from_utf8_lossy(raw);
        let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        Ok(Header(serde_json::from_str(text)?))
    }

    pub fn channels(&self) -> Vec<&Value> {
        get(&self.0, "CHANNEL")
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default()
    }

    pub fn enabled_channels(&self) -> Vec<String> {
        self.channels()
            .into_iter()
            .filter(|c| str_of(c, "DISPLAY").is_some_and(|d| d.eq_ignore_ascii_case("on")))
            .filter_map(|c| str_of(c, "NAME"))
            .collect()
    }

    fn channel(&self, name: &str) -> Option<&Value> {
        self.channels()
            .into_iter()
            .find(|c| str_of(c, "NAME").is_some_and(|n| n.eq_ignore_ascii_case(name)))
    }

    /// A string field by case-insensitive key path, e.g.
    /// `["Trig", "Items", "Level"]`.
    pub fn text(&self, path: &[&str]) -> Option<String> {
        let (last, parents) = path.split_last()?;
        let mut v = &self.0;
        for k in parents {
            v = get(v, k)?;
        }
        str_of(v, last)
    }

    /// Seconds per horizontal division, from `TIMEBASE.SCALE`.
    pub fn time_per_div(&self) -> Option<f64> {
        get(&self.0, "TIMEBASE").and_then(|t| str_of(t, "SCALE")).and_then(|s| parse_si(&s))
    }

    /// Horizontal trigger offset in divisions, from `TIMEBASE.HOFFSET`.
    pub fn horizontal_offset_divs(&self) -> f64 {
        get(&self.0, "TIMEBASE").and_then(|t| num_of(t, "HOFFSET")).unwrap_or(0.0)
    }
}

/// Case-insensitive object lookup.
fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    match get(v, key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn num_of(v: &Value, key: &str) -> Option<f64> {
    match get(v, key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => parse_si(s),
        _ => None,
    }
}

/// Parse an Owon quantity such as `500mV`, `2.00V`, `1mS`, `500uS`, `10nS`,
/// `1X` or `(250MS/s)` into a plain number (SI prefixes applied, unit
/// dropped). Owon writes the seconds unit as an upper-case `S`, so a lone `M`
/// before `S`/`V` is milli unless the string is a sample rate (`MS/s`).
pub fn parse_si(s: &str) -> Option<f64> {
    let s = s.trim().trim_matches(|c| c == '(' || c == ')');
    let rate = s.ends_with("/s");
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(s.len());
    // An 'e'/'E' with no digits after it is part of the unit, not an exponent.
    let (mut num, mut rest) = s.split_at(end);
    while num.ends_with(['e', 'E']) {
        rest = &s[num.len() - 1..];
        num = &num[..num.len() - 1];
    }
    let v: f64 = num.parse().ok()?;
    let mult = match rest.chars().next() {
        Some('p') => 1e-12,
        Some('n') => 1e-9,
        Some('u') | Some('µ') => 1e-6,
        Some('m') => 1e-3,
        Some('M') if rate => 1e6,
        Some('M') => 1e-3,
        Some('k') | Some('K') => 1e3,
        Some('G') => 1e9,
        _ => 1.0,
    };
    Some(v * mult)
}

pub fn decode_samples(raw: &[u8]) -> Vec<i16> {
    raw.iter().map(|&b| b as i8 as i16).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub name: String,
    /// Volts per division, after the probe factor.
    pub volts_per_div: Option<f64>,
    pub probe: f64,
    /// Vertical offset in ADC codes (screen centre = 0).
    pub offset_codes: f64,
    pub coupling: Option<String>,
    /// Frequency and period the scope measured, when it reports them.
    pub frequency_hz: Option<f64>,
    pub period_s: Option<f64>,
    /// Signed 8-bit ADC codes, 0 at screen centre.
    pub raw: Vec<i16>,
    /// Voltages, when the header gives a usable scale.
    pub volts: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capture {
    pub header: Header,
    /// Seconds between samples, when the header gives a usable timebase.
    pub dt: Option<f64>,
    /// Time of the first sample relative to the trigger, in seconds.
    pub t0: Option<f64>,
    pub channels: Vec<Channel>,
}

impl Capture {
    pub fn build(header: Header, raw: Vec<(String, Vec<i16>)>) -> Self {
        let n = raw.iter().map(|(_, s)| s.len()).max().unwrap_or(0);
        let tdiv = header.time_per_div();
        let dt = tdiv.filter(|_| n > 0).map(|t| t * HORIZONTAL_DIVS / n as f64);
        let t0 = tdiv.map(|t| -(HORIZONTAL_DIVS / 2.0 + header.horizontal_offset_divs()) * t);
        let channels = raw
            .into_iter()
            .map(|(name, samples)| {
                let c = header.channel(&name);
                let probe = c
                    .and_then(|c| str_of(c, "PROBE"))
                    .and_then(|p| parse_si(&p))
                    .unwrap_or(1.0);
                // SCALE is volts/div at the BNC; the scope's own display (and
                // `:CHn:SCALe?`) multiplies it by the probe factor.
                let vdiv = c
                    .and_then(|c| str_of(c, "SCALE"))
                    .and_then(|s| parse_si(&s))
                    .map(|v| v * probe);
                let offset = c.and_then(|c| num_of(c, "OFFSET")).unwrap_or(0.0);
                let volts = vdiv.map(|v| {
                    samples
                        .iter()
                        .map(|&s| (s as f64 - offset) * v / POINTS_PER_DIV)
                        .collect()
                });
                Channel {
                    coupling: c.and_then(|c| str_of(c, "COUPLING")),
                    frequency_hz: c.and_then(|c| num_of(c, "FREQUENCE").or_else(|| num_of(c, "FREQ"))),
                    period_s: c.and_then(|c| num_of(c, "PERIOD").or_else(|| num_of(c, "CYC"))),
                    name,
                    volts_per_div: vdiv,
                    probe,
                    offset_codes: offset,
                    raw: samples,
                    volts,
                }
            })
            .collect();
        Capture { header, dt, t0, channels }
    }

    /// CSV with a time column (or sample index) and one column per channel.
    pub fn to_csv(&self) -> String {
        let mut out = String::new();
        out.push_str(if self.dt.is_some() { "time_s" } else { "index" });
        for c in &self.channels {
            out.push(',');
            out.push_str(&c.name);
            out.push_str(if c.volts.is_some() { "_V" } else { "_raw" });
        }
        out.push('\n');
        let n = self.channels.iter().map(|c| c.raw.len()).max().unwrap_or(0);
        for i in 0..n {
            match (self.dt, self.t0) {
                (Some(dt), Some(t0)) => out.push_str(&format!("{:e}", t0 + dt * i as f64)),
                _ => out.push_str(&i.to_string()),
            }
            for c in &self.channels {
                out.push(',');
                match &c.volts {
                    Some(v) => {
                        if let Some(x) = v.get(i) {
                            out.push_str(&format!("{x:.6}"));
                        }
                    }
                    None => {
                        if let Some(x) = c.raw.get(i) {
                            out.push_str(&x.to_string());
                        }
                    }
                }
            }
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn si_parsing() {
        let close = |a: Option<f64>, b: f64| (a.unwrap() - b).abs() < b.abs() * 1e-9 + 1e-15;
        assert!(close(parse_si("500mV"), 0.5));
        assert!(close(parse_si("2.00V"), 2.0));
        assert!(close(parse_si("500uS"), 500e-6));
        assert!(close(parse_si("1mS"), 1e-3));
        assert!(close(parse_si("1MS"), 1e-3));
        assert!(close(parse_si("10nS"), 10e-9));
        assert!(close(parse_si("10X"), 10.0));
        assert!(close(parse_si("(250MS/s)"), 250e6));
        assert!(close(parse_si("1.5e-3"), 1.5e-3));
        assert_eq!(parse_si("abc"), None);
    }

    #[test]
    fn capture_scales_volts() {
        let h = Header(serde_json::json!({
            "TIMEBASE": {"SCALE": "1mS", "HOFFSET": 0},
            "CHANNEL": [{"NAME": "CH1", "DISPLAY": "ON", "SCALE": "100mV", "PROBE": "10X", "OFFSET": 0}]
        }));
        assert_eq!(h.enabled_channels(), vec!["CH1"]);
        let c = Capture::build(h, vec![("CH1".into(), decode_samples(&[25, 0xce, 25]))]);
        let v = c.channels[0].volts.as_ref().unwrap();
        assert_eq!(v, &vec![1.0, -2.0, 1.0]);
        assert!((c.dt.unwrap() - 4e-3).abs() < 1e-12);
    }
}
