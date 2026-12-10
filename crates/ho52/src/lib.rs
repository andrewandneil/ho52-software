//! Driver for the Hanmatek HO52 (a rebadged Owon HDS200-series handheld
//! oscilloscope) over USB. See `docs/PROTOCOL.md` in the repository for the
//! wire protocol.

pub mod error;
pub mod render;
pub mod scope;
pub mod transport;
pub mod waveform;

pub use error::{Error, Result};
pub use scope::Scope;
pub use transport::{list, DeviceSummary};
pub use render::{render_png, RenderOptions};
pub use waveform::{Capture, Channel};
