use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("no HO52/Owon scope (USB 5345:1234) found")]
    NotFound,
    #[error(
        "permission denied opening the scope; install udev/70-ho52.rules \
         (sudo cp udev/70-ho52.rules /etc/udev/rules.d/ && sudo udevadm control --reload \
         && sudo udevadm trigger) and replug it"
    )]
    Permission,
    #[error("USB error: {0}")]
    Usb(#[from] nusb::Error),
    #[error("USB transfer error: {0}")]
    Transfer(#[from] nusb::transfer::TransferError),
    #[error("timed out waiting for the scope")]
    Timeout,
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("bad waveform header: {0}")]
    Header(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
