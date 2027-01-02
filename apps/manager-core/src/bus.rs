//! The CAN bus as the core sees it.

use std::future::Future;

pub use boot_protocol::Frame;
use tokio::time::{Instant, timeout_at};

/// A failure of the CAN interface itself, not of a node on the bus.
#[derive(Debug, thiserror::Error)]
#[error("CAN interface: {0}")]
pub struct BusError(pub Box<dyn std::error::Error + Send + Sync>);

/// A CAN interface that sends and receives classic frames with standard
/// identifiers. Implementations drop every other kind of frame on receive.
pub trait Bus {
    /// Sends `frames` in order, and returns once the interface has taken them
    /// all. This waits forever when no node acknowledges, so callers bound it
    /// with a timeout. The frames that the interface has not taken by then are
    /// not sent.
    fn send(&mut self, frames: &[Frame]) -> impl Future<Output = Result<(), BusError>>;

    /// Waits for the next frame. Callers bound the wait with a timeout, so
    /// this may wait forever on a quiet bus.
    fn receive(&mut self) -> impl Future<Output = Result<Frame, BusError>>;

    /// Sends `frames`, and gives up at `deadline`. When no node acknowledges, the
    /// interface soon takes no more frames, and a send would wait forever. The
    /// missing answer then tells what happened.
    fn send_until(
        &mut self,
        deadline: Instant,
        frames: &[Frame],
    ) -> impl Future<Output = Result<(), BusError>> {
        async move {
            timeout_at(deadline, self.send(frames))
                .await
                .unwrap_or(Ok(()))
        }
    }

    /// The next frame, or `None` once `deadline` passes.
    fn receive_until(
        &mut self,
        deadline: Instant,
    ) -> impl Future<Output = Result<Option<Frame>, BusError>> {
        async move {
            match timeout_at(deadline, self.receive()).await {
                Ok(frame) => frame.map(Some),
                Err(_) => Ok(None),
            }
        }
    }
}
