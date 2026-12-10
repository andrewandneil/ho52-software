//! Raw USB bulk transport.
//!
//! The scope exposes one vendor interface (class 5) with a bulk OUT endpoint
//! (0x01) for commands and a bulk IN endpoint (0x81) for responses. Owon's
//! Windows software drives it through libusb-win32, so no kernel driver is
//! bound to it on Linux and nothing has to be detached.

use std::time::Duration;

use nusb::transfer::{Bulk, In, Out};
use nusb::MaybeFuture;

use crate::error::{Error, Result};

pub const VENDOR_ID: u16 = 0x5345;
pub const PRODUCT_ID: u16 = 0x1234;
pub const EP_OUT: u8 = 0x01;
pub const EP_IN: u8 = 0x81;
/// Owon's software reads in 4 KiB chunks.
pub const CHUNK: usize = 4096;

/// A scope found on the bus, not yet opened.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DeviceSummary {
    pub bus: String,
    pub address: u8,
    pub serial: Option<String>,
    pub product: Option<String>,
    pub manufacturer: Option<String>,
}

pub fn list() -> Result<Vec<DeviceSummary>> {
    Ok(matching()?
        .map(|d| DeviceSummary {
            bus: d.bus_id().to_string(),
            address: d.device_address(),
            serial: d.serial_number().map(str::to_owned),
            product: d.product_string().map(str::to_owned),
            manufacturer: d.manufacturer_string().map(str::to_owned),
        })
        .collect())
}

fn matching() -> Result<impl Iterator<Item = nusb::DeviceInfo>> {
    Ok(nusb::list_devices()
        .wait()
        .map_err(Error::Usb)?
        .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID))
}

pub struct Transport {
    _iface: nusb::Interface,
    ep_out: nusb::Endpoint<Bulk, Out>,
    ep_in: nusb::Endpoint<Bulk, In>,
    pub timeout: Duration,
}

impl Transport {
    /// Open the first matching scope, or the one with this serial number.
    pub fn open(serial: Option<&str>) -> Result<Self> {
        let info = matching()?
            .find(|d| serial.is_none_or(|s| d.serial_number() == Some(s)))
            .ok_or(Error::NotFound)?;
        let device = info.open().wait().map_err(permission_hint)?;
        let iface = device.detach_and_claim_interface(0).wait().map_err(permission_hint)?;
        let ep_out = iface.endpoint::<Bulk, Out>(EP_OUT).map_err(Error::Usb)?;
        let ep_in = iface.endpoint::<Bulk, In>(EP_IN).map_err(Error::Usb)?;
        let mut t = Transport { _iface: iface, ep_out, ep_in, timeout: Duration::from_secs(3) };
        t.drain();
        Ok(t)
    }

    pub fn write(&mut self, data: &[u8]) -> Result<()> {
        self.ep_out.submit(data.to_vec().into());
        let c = self
            .ep_out
            .wait_next_complete(self.timeout)
            .ok_or_else(|| self.cancel_out())?;
        c.status.map_err(Error::Transfer)
    }

    /// One bulk IN transfer of up to `CHUNK` bytes.
    pub fn read_chunk(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        if self.ep_in.pending() == 0 {
            let buf = self.ep_in.allocate(CHUNK);
            self.ep_in.submit(buf);
        }
        let Some(c) = self.ep_in.wait_next_complete(timeout) else {
            return Err(Error::Timeout);
        };
        c.status.map_err(Error::Transfer)?;
        let mut v = c.buffer.into_vec();
        v.truncate(c.actual_len);
        Ok(v)
    }

    /// Throw away anything left over from an earlier, interrupted exchange.
    pub fn drain(&mut self) {
        while self.read_chunk(Duration::from_millis(50)).is_ok() {}
        self.ep_in.cancel_all();
        while self.ep_in.pending() > 0 {
            if self.ep_in.wait_next_complete(Duration::from_millis(200)).is_none() {
                break;
            }
        }
    }

    fn cancel_out(&mut self) -> Error {
        self.ep_out.cancel_all();
        if self.ep_out.pending() > 0 {
            let _ = self.ep_out.wait_next_complete(Duration::from_millis(200));
        }
        Error::Timeout
    }
}

fn permission_hint(e: nusb::Error) -> Error {
    if e.kind() == nusb::ErrorKind::PermissionDenied {
        Error::Permission
    } else {
        Error::Usb(e)
    }
}
