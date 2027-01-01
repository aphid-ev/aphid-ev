use core::num::{NonZeroU8, NonZeroU16};

use embassy_stm32::can::config::{GlobalFilter, NominalBitTiming, NonMatchingFilter, TxBufferMode};
use embassy_stm32::can::{Can, CanConfigurator, OperatingMode};

/// 500 kbit/s from the 48 MHz of [`Clock::config`](crate::Clock::config): 16
/// time quanta per bit, sampled after 14 of them, at 87.5 %. The bootloader
/// has the same.
const BIT_TIMING: NominalBitTiming = NominalBitTiming {
    prescaler: NonZeroU16::new(6).unwrap(),
    seg1: NonZeroU8::new(13).unwrap(),
    seg2: NonZeroU8::new(2).unwrap(),
    sync_jump_width: NonZeroU8::new(1).unwrap(),
};

/// How an ECU takes part in a CAN bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum BusMode {
    /// Sends, receives and acknowledges.
    Normal,
    /// Restricted operation: receives and acknowledges. The controller cannot
    /// send a data frame or an error frame.
    Restricted,
}

impl BusMode {
    /// Starts the controller at 500 kbit/s.
    ///
    /// - It receives every standard data frame, in FIFO 0. No message in the
    ///   car has an extended identifier, so extended and remote frames are
    ///   rejected.
    /// - It sends frames in the order they were written, so the alive
    ///   counters stay in order.
    /// - It recovers from bus-off by itself.
    pub fn start<'d>(self, mut can: CanConfigurator<'d>) -> Can<'d> {
        let filter = GlobalFilter::default()
            .set_handle_standard_frames(NonMatchingFilter::IntoRxFifo0)
            .set_handle_extended_frames(NonMatchingFilter::Reject)
            .set_reject_remote_standard_frames(true)
            .set_reject_remote_extended_frames(true);
        let config = can
            .config()
            .set_nominal_bit_timing(BIT_TIMING)
            .set_global_filter(filter)
            .set_tx_buffer_mode(TxBufferMode::Fifo)
            .set_automatic_bus_off_recovery(true);
        can.set_config(config);
        can.start(self.into())
    }
}

impl From<BusMode> for OperatingMode {
    fn from(mode: BusMode) -> Self {
        match mode {
            BusMode::Normal => Self::NormalOperationMode,
            BusMode::Restricted => Self::RestrictedOperationMode,
        }
    }
}
