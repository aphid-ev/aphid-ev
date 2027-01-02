//! Sessions over the CAN/USB interface. [`Session::connect`] is the only code
//! of the manager that opens a real interface.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll};

use can_usb_host::{Error, TimedEvent, Transport, UsbCanDevice};
use can_usb_protocol::Frame;

use crate::session::{ConnectError, End, Interface, Session, Source};

impl Session {
    /// Opens the first CAN/USB interface found and starts its bus at
    /// 500 kbit/s in normal mode.
    pub async fn connect() -> Result<Self, ConnectError> {
        Self::open(async || {
            let device = UsbCanDevice::find().ok_or(Error::DeviceNotFound)?;
            let device = UsbCanDevice::open(device)?;
            let info = device.device_info().await?;

            Ok((device, Source::Interface(info)))
        })
        .await
    }

    /// Whether a CAN/USB interface is plugged in. This does not open it, so it
    /// may be in use by another program.
    pub fn is_interface_plugged_in() -> bool {
        UsbCanDevice::find().is_some()
    }
}

impl From<Error> for ConnectError {
    fn from(error: Error) -> Self {
        match error {
            Error::DeviceNotFound => Self::NotFound,
            Error::InUse => Self::InUse,
            error => Self::Interface(error),
        }
    }
}

impl From<Error> for End {
    fn from(error: Error) -> Self {
        match error {
            Error::Disconnected => Self::Unplugged,
            error => Self::Failed(error.to_string()),
        }
    }
}

/// Each call of the library is cancel-safe and keeps nothing in its future, so
/// a new future for every poll picks up where the last one stopped.
impl<T: Transport> Interface for UsbCanDevice<T> {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Result<TimedEvent, End>> {
        pin!(self.receive_timed()).poll(cx).map_err(End::from)
    }

    fn poll_send(&mut self, frame: &Frame, cx: &mut Context<'_>) -> Poll<Result<(), End>> {
        pin!(self.send(frame)).poll(cx).map_err(End::from)
    }

    fn poll_flush(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), End>> {
        pin!(self.flush()).poll(cx).map_err(End::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_interface_differs_from_one_in_use() {
        assert!(matches!(
            ConnectError::from(Error::DeviceNotFound),
            ConnectError::NotFound
        ));
        assert!(matches!(
            ConnectError::from(Error::InUse),
            ConnectError::InUse
        ));
    }
}
