//! SCPI-over-USB-bulk command layer.
//!
//! Commands are ASCII lines terminated with `\n`. Two kinds of reply exist:
//!
//! * text replies (`*IDN?`, `:model?`, settings queries), sent as plain ASCII
//!   in one or more bulk packets;
//! * data replies (`:DATA:WAVE:...`), prefixed by a 4-byte little-endian
//!   payload length, then the payload in 4 KiB bulk transfers.

use std::time::Duration;

use crate::error::{Error, Result};
use crate::transport::{Transport, CHUNK};
use crate::waveform::{self, Capture, Header};

/// Largest data reply we accept (a full deep-memory dump is well below this).
const MAX_PAYLOAD: usize = 64 << 20;

pub struct Scope {
    t: Transport,
}

impl Scope {
    pub fn open(serial: Option<&str>) -> Result<Self> {
        Ok(Scope { t: Transport::open(serial)? })
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.t.timeout = timeout;
    }

    /// Send a command that produces no reply.
    pub fn send(&mut self, cmd: &str) -> Result<()> {
        let mut line = cmd.trim_end().as_bytes().to_vec();
        line.push(b'\n');
        self.t.write(&line)
    }

    /// Send a query and return its text reply, trimmed.
    pub fn query(&mut self, cmd: &str) -> Result<String> {
        let raw = self.query_raw(cmd)?;
        let body = strip_length_prefix(&raw).unwrap_or(&raw);
        Ok(String::from_utf8_lossy(body).trim().to_owned())
    }

    /// Send a query and return its bytes as received, ending at the first
    /// short packet (or after a quiet gap once data has started).
    pub fn query_raw(&mut self, cmd: &str) -> Result<Vec<u8>> {
        self.send(cmd)?;
        let mut out = self.t.read_chunk(self.t.timeout)?;
        let mut last = out.len();
        while last == CHUNK {
            match self.t.read_chunk(Duration::from_millis(200)) {
                Ok(c) => {
                    last = c.len();
                    out.extend_from_slice(&c);
                }
                Err(Error::Timeout) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    /// Send a query whose reply is length-prefixed, and return the payload.
    pub fn query_data(&mut self, cmd: &str) -> Result<Vec<u8>> {
        self.send(cmd)?;
        let first = self.t.read_chunk(self.t.timeout)?;
        if first.len() < 4 {
            return Err(Error::Protocol(format!(
                "{cmd}: reply too short for a length prefix ({} bytes)",
                first.len()
            )));
        }
        let len = u32::from_le_bytes(first[..4].try_into().unwrap()) as usize;
        if len > MAX_PAYLOAD {
            return Err(Error::Protocol(format!("{cmd}: implausible length {len}")));
        }
        let mut out = Vec::with_capacity(len);
        out.extend_from_slice(&first[4..]);
        while out.len() < len {
            let c = self.t.read_chunk(self.t.timeout)?;
            if c.is_empty() {
                return Err(Error::Protocol(format!("{cmd}: empty packet mid-transfer")));
            }
            out.extend_from_slice(&c);
        }
        out.truncate(len);
        Ok(out)
    }

    pub fn idn(&mut self) -> Result<String> {
        self.query("*IDN?")
    }

    pub fn model(&mut self) -> Result<String> {
        self.query(":MODEL?")
    }

    /// The JSON header describing the current screen (timebase, channels...).
    pub fn screen_header(&mut self) -> Result<Header> {
        let raw = self.query_data(":DATA:WAVE:SCREEN:HEAD?")?;
        Header::parse(&raw)
    }

    /// Raw samples for one channel ("CH1"/"CH2") as displayed on screen.
    pub fn screen_samples(&mut self, channel: &str) -> Result<Vec<i16>> {
        let raw = self.query_data(&format!(":DATA:WAVE:SCREEN:{channel}?"))?;
        Ok(waveform::decode_samples(&raw))
    }

    /// Header plus samples for every channel that is switched on.
    pub fn capture(&mut self) -> Result<Capture> {
        let header = self.screen_header()?;
        let mut raw = Vec::new();
        for name in header.enabled_channels() {
            let s = self.screen_samples(&name)?;
            raw.push((name, s));
        }
        Ok(Capture::build(header, raw))
    }

    /// The scope's screen as a BMP image.
    pub fn screenshot(&mut self) -> Result<Vec<u8>> {
        let old = self.t.timeout;
        self.t.timeout = old.max(Duration::from_secs(10));
        let r = self.query_data(":DATA:WAVE:SCREEN:BMP?");
        self.t.timeout = old;
        r
    }

    pub fn run(&mut self) -> Result<()> {
        self.send(":RUNning RUN")
    }

    pub fn stop(&mut self) -> Result<()> {
        self.send(":RUNning STOP")
    }

    pub fn autoset(&mut self) -> Result<()> {
        self.send(":AUTO")
    }
}

/// If `raw` is a 4-byte little-endian length followed by exactly that many
/// bytes, return the payload.
fn strip_length_prefix(raw: &[u8]) -> Option<&[u8]> {
    let n = u32::from_le_bytes(raw.get(..4)?.try_into().ok()?) as usize;
    (n == raw.len() - 4).then(|| &raw[4..])
}

#[cfg(test)]
mod tests {
    use super::strip_length_prefix;

    #[test]
    fn prefix_detected_only_when_exact() {
        assert_eq!(strip_length_prefix(b"\x02\0\0\0hi"), Some(&b"hi"[..]));
        assert_eq!(strip_length_prefix(b"OWON,HDS242"), None);
    }
}
