//! The board this firmware runs on: revision A of the VCM, the KiCad project
//! in `ecus/vcm/hardware`. No other revision is supported.
//!
//! This is the only module that names pins. Everything else gets its
//! peripherals from [`Board`]. The names are those of the nets in
//! `supervisor.kicad_sch`.
//!
//! | Signal | Pin | Notes |
//! | --- | --- | --- |
//! | `HS2_ISENSE` | PA0, ADC1 | sense pin of high-side chip 2 |
//! | `SAFE_PWR_SPV_AIN` | PA1 | SAFE PWR through a divider, not read yet |
//! | `LINK_SPV_TO_MAIN` | PA2, USART2 TX | |
//! | `LINK_MAIN_TO_SPV` | PA3, USART2 RX | |
//! | `SAFE_PWR_CMD` | PA4 | high = on, pulled down on the board |
//! | `HS2_SENSE_EN` | PA5 | high = the sense pin is on |
//! | `HS2_SEL0` / `HS2_SEL1` | PA6 / PA7 | output on the sense pin |
//! | `HS2_FAULT_NRST` | PB0 | high = an overloaded output stays off |
//! | `BRAKE1_SPV_DIN` / `BRAKE2_SPV_DIN` | PA8 / PA9 | high = closed |
//! | `INTLK_SPV_DIN` | PA10 | high = closed |
//! | `ACCEL_HOME_SPV_DIN` | PA12 | low = closed, pulled up on the board |
//! | `ACCEL_5V_SPV_AIN` | PB11, ADC1 | |
//! | `ACCEL1_SPV_AIN` | PB12, ADC1 | |
//! | `ACCEL2_SPV_AIN` | PB15, ADC2 | |
//! | `SPV_LED` | PA15 | off, it has no use yet |
//! | `MAIN_NRST_CMD` | PB5 | open drain, low = main MCU in reset |
//! | `EV_CAN_STB` | PB7 | high = main MCU off EV-CAN, pulled up on the board |
//! | `EV_CAN_SPV_RX` / `EV_CAN_SPV_TX` | PB8 / PB9, FDCAN1 | PB8 is also BOOT0, see the option bytes on the wiki |
//! | HSE | PF0 / PF1 | 16 MHz crystal |

use ecu_common::BusMode;
use ecu_core::{AdcReference, Millivolts};
use embassy_stm32::adc::{Adc, AdcConfig, SampleTime, VrefInt};
use embassy_stm32::can::{self, CanConfigurator, CanRx};
use embassy_stm32::gpio::{Input, Level, Output, OutputOpenDrain, Pull, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::peripherals::{
    ADC1, ADC2, DMA1_CH1, DMA1_CH2, FDCAN1, IWDG, PA0, PB11, PB12, PB15, USART2,
};
use embassy_stm32::usart::{self, RingBufferedUartRx, Uart, UartTx};
use embassy_stm32::{Peri, Peripherals, bind_interrupts, dma};
use static_cell::ConstStaticCell;
use vcm_common::high_side::Channel;
use vcm_common::link::{Accelerator, BAUD_RATE};
use vcm_supervision::Outputs;

bind_interrupts!(struct Irqs {
    FDCAN1_IT0 => can::IT0InterruptHandler<FDCAN1>;
    FDCAN1_IT1 => can::IT1InterruptHandler<FDCAN1>;
    USART2 => usart::InterruptHandler<USART2>;
    DMA1_CHANNEL1 => dma::InterruptHandler<DMA1_CH1>;
    DMA1_CHANNEL2 => dma::InterruptHandler<DMA1_CH2>;
});

/// How long each ADC input is sampled: 18 µs at the 36 MHz of the ADC. The
/// datasheet asks for at least 4 µs for VREFINT, and allows this time for a
/// source of up to 33 kΩ, which is more than any divider on the board.
const SAMPLE_TIME: SampleTime = SampleTime::CYCLES640_5;

/// Holds about four frames from the main MCU.
static LINK_BUFFER: ConstStaticCell<[u8; 128]> = ConstStaticCell::new([0; 128]);

/// The peripherals of the board, set up and named by what they do.
pub struct Board {
    pub controls: Controls,
    pub switches: Switches,
    pub analog: Analog,
    /// EV-CAN, only to receive: the half that sends does not exist.
    pub ev_can: CanRx<'static>,
    pub to_main: UartTx<'static, Async>,
    pub from_main: RingBufferedUartRx<'static>,
    pub watchdog: Peri<'static, IWDG>,
}

impl Board {
    /// Takes the peripherals from `embassy_stm32::init`. SAFE PWR is driven
    /// low first. Until then the pull-down on the board keeps it off.
    pub fn new(p: Peripherals) -> Self {
        let controls = Controls {
            safe_power: Output::new(p.PA4, Level::Low, Speed::Low),
            main_ev_can_standby: Output::new(p.PB7, Level::Low, Speed::Low),
            main_reset: OutputOpenDrain::new(p.PB5, Level::High, Speed::Low),
            high_side_select0: Output::new(p.PA6, Level::Low, Speed::Low),
            high_side_select1: Output::new(p.PA7, Level::Low, Speed::Low),
            _high_side_sense_enable: Output::new(p.PA5, Level::High, Speed::Low),
            _high_side_latch: Output::new(p.PB0, Level::High, Speed::Low),
            _led: Output::new(p.PA15, Level::Low, Speed::Low),
        };
        // The board pulls an open input low, and that of the home switch high.
        let switches = Switches {
            interlock: Input::new(p.PA10, Pull::None),
            brake1: Input::new(p.PA8, Pull::None),
            brake2: Input::new(p.PA9, Pull::None),
            pedal_home: Input::new(p.PA12, Pull::None),
        };

        let adc1 = Adc::new(p.ADC1, AdcConfig::default());
        let vrefint = adc1.enable_vrefint();
        let analog = Analog {
            calibration: vrefint.calibrated_value(),
            adc1,
            adc2: Adc::new(p.ADC2, AdcConfig::default()),
            signal1: p.PB12,
            signal2: p.PB15,
            supply: p.PB11,
            high_side_sense: p.PA0,
            vrefint,
        };

        let mut link = usart::Config::default();
        link.baudrate = BAUD_RATE;
        // The main MCU does not drive the line while it is in reset.
        link.rx_pull = Pull::Up;
        let link = Uart::new(p.USART2, p.PA3, p.PA2, p.DMA1_CH1, p.DMA1_CH2, Irqs, link);
        // Only a bit rate that the clock cannot give is an error.
        let (to_main, from_main) = defmt::unwrap!(link).split();

        let can = CanConfigurator::new(p.FDCAN1, p.PB8, p.PB9, Irqs);
        let (_, ev_can, _) = BusMode::Restricted.start(can).split();

        Self {
            controls,
            switches,
            analog,
            ev_can,
            to_main,
            from_main: from_main.into_ring_buffered(LINK_BUFFER.take()),
            watchdog: p.IWDG,
        }
    }
}

/// The output pins.
pub struct Controls {
    safe_power: Output<'static>,
    main_ev_can_standby: Output<'static>,
    main_reset: OutputOpenDrain<'static>,
    high_side_select0: Output<'static>,
    high_side_select1: Output<'static>,
    // These never change. They are kept because a pin is released when its
    // driver is dropped.
    _high_side_sense_enable: Output<'static>,
    /// After an overload the outputs of the chip stay off until the VCM has
    /// slept. With the pin low SAFE PWR would come back by itself, and the
    /// contactors with it.
    _high_side_latch: Output<'static>,
    _led: Output<'static>,
}

impl Controls {
    /// Sets every pin, SAFE PWR first.
    pub fn apply(&mut self, outputs: &Outputs) {
        self.safe_power.set_level(outputs.safe_power.into());
        self.main_ev_can_standby
            .set_level(outputs.main_ev_can_standby.into());
        self.main_reset.set_level((!outputs.main_reset).into());
        self.select(outputs.high_side_select);
    }

    fn select(&mut self, channel: Channel) {
        let (select0, select1) = channel.select_pins();
        self.high_side_select0.set_level(select0.into());
        self.high_side_select1.set_level(select1.into());
    }
}

/// The switch inputs. The three 12 V inputs are high while their switch is
/// closed.
pub struct Switches {
    pub interlock: Input<'static>,
    pub brake1: Input<'static>,
    pub brake2: Input<'static>,
    /// A switch to ground, so it is low while closed.
    pub pedal_home: Input<'static>,
}

/// The analog inputs. The two accelerator signals are on different ADCs.
pub struct Analog {
    adc1: Adc<'static, ADC1>,
    adc2: Adc<'static, ADC2>,
    signal1: Peri<'static, PB12>,
    signal2: Peri<'static, PB15>,
    supply: Peri<'static, PB11>,
    high_side_sense: Peri<'static, PA0>,
    vrefint: VrefInt,
    /// The factory reading of VREFINT.
    calibration: u16,
}

/// The voltages at the ADC pins, all sampled for the same step.
pub struct Samples {
    pub accelerator: Accelerator,
    pub high_side_sense: Millivolts,
}

impl Analog {
    /// Samples every input, which takes about 0.1 ms. An ADC that never
    /// finishes hangs the step, and the watchdog then resets the MCU.
    pub fn sample(&mut self) -> Samples {
        let signal1 = self.adc1.blocking_read(&mut self.signal1, SAMPLE_TIME);
        let signal2 = self.adc2.blocking_read(&mut self.signal2, SAMPLE_TIME);
        let supply = self.adc1.blocking_read(&mut self.supply, SAMPLE_TIME);
        let sense = self
            .adc1
            .blocking_read(&mut self.high_side_sense, SAMPLE_TIME);
        // Last, because VREFINT needs 12 µs to start before the first step.
        let vrefint = self.adc1.blocking_read(&mut self.vrefint, SAMPLE_TIME);

        let reference = AdcReference::from_vrefint(self.calibration, vrefint);
        Samples {
            accelerator: Accelerator {
                signal1: reference.pin_voltage(signal1),
                signal2: reference.pin_voltage(signal2),
                supply: reference.pin_voltage(supply),
            },
            high_side_sense: reference.pin_voltage(sense),
        }
    }
}
