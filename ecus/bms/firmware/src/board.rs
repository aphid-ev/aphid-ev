//! The board this firmware runs on: revision A of the BMS master, as the
//! `bms` wiki page describes it under "Microcontroller". Its schematic is not
//! drawn yet. No other revision is supported.
//!
//! This is the only module that names pins. Everything else gets its
//! peripherals from [`Board`].
//!
//! | Signal | Pin | Notes |
//! | --- | --- | --- |
//! | String current, positive and negative output | PA0 / PA1, ADC2 | |
//! | `V_stack`, positive and negative output | PC0 / PC1, ADC1 | |
//! | `V_out`, positive and negative output | PC2 / PC3, ADC1 | |
//! | Safe power | PA2, ADC1 | |
//! | DIAG of the amplifiers | PB1 | low = an isolated supply is dead |
//! | Contactor switches: positive, negative, precharge | PC6 / PC7 / PC8 | high = on |
//! | Auxiliary contacts: positive, negative | PC9 / PA8 | low = closed, during the pulse |
//! | Pulse for the auxiliary contacts | PB2 | |
//! | Aphid-CAN: RXD, TXD | PB8 / PB9, FDCAN1 | PB8 is also BOOT0, see the option bytes on the wiki |
//! | CAN transceiver: EN, STB_N | PB6 / PB7 | |
//! | FRAM: NCS, SCK, MISO, MOSI | PB12 / PB13 / PB14 / PB15, SPI2 | |
//! | PACK ID | PC13 | low = front pack |
//! | HSE | PF0 / PF1 | 16 MHz crystal |
//!
//! The firmware leaves these pins alone. The board pulls DIS of the L9963T
//! high, so the chip sleeps until it has a driver, task `2h7v.ur`.
//!
//! | Signal | Pin |
//! | --- | --- |
//! | Status of the contactor switches | PC10, PC11, PC12 |
//! | L9963T | PA4 to PA7, PC4, PC5, PB0 |
//! | Second L9963T, not populated | PA3, PB11, PA11, PA12 |
//! | ERR_N of the CAN transceiver | PD2 |
//! | Status LED | PB10 |

use aphid_can::{Bms, Contactors};
use bms_control::amplifiers::{AmplifierReading, Readings};
use bms_control::auxiliary::MainContacts;
use bms_control::inputs::MAX_CURRENTS;
use boot_protocol::NodeId;
use ecu_common::BusMode;
use ecu_core::AdcReference;
use embassy_stm32::adc::{
    Adc, AdcChannel, AdcConfig, AnyAdcChannel, DefaultInstance, SampleTime, VrefInt,
};
use embassy_stm32::can::{
    self, BufferedCanReceiver, BufferedCanSender, CanConfigurator, RxBuf, TxBuf,
};
use embassy_stm32::gpio::{AnyPin, Input, Level, Output, Pull, Speed};
use embassy_stm32::mode::Blocking;
use embassy_stm32::pac::vrefbuf::vals::{Hiz, Vrs};
use embassy_stm32::peripherals::{ADC1, ADC2, FDCAN1, IWDG, PA2, VREFBUF};
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::time::Hertz;
use embassy_stm32::vrefbuf::VoltageReferenceBuffer;
use embassy_stm32::{Peri, Peripherals, bind_interrupts};
use embassy_time::{Duration, Instant, Timer, block_for};
use embedded_hal_bus::spi::{ExclusiveDevice, NoDelay};
use static_cell::ConstStaticCell;

bind_interrupts!(struct Irqs {
    FDCAN1_IT0 => can::IT0InterruptHandler<FDCAN1>;
    FDCAN1_IT1 => can::IT1InterruptHandler<FDCAN1>;
});

/// How long each ADC input is sampled: 18 µs at the 36 MHz of the ADC. The
/// datasheet asks for at least 4 µs for VREFINT. Every pin has a capacitor.
const SAMPLE_TIME: SampleTime = SampleTime::CYCLES640_5;

/// The reference of the ADCs needs at most 0.8 ms to start with 1.5 µF
/// (DS13122 Rev 4, table 72).
const REFERENCE_START: Duration = Duration::from_millis(2);

/// The clock of the FRAM, an eighth of the system clock, as on the VCM.
const FRAM_CLOCK: Hertz = Hertz(18_000_000);

/// The pull-up on the board charges the filter of PACK ID after the start. Read
/// too early, the rear pack looks like the front one.
const PACK_ID_SETTLE: Duration = Duration::from_millis(50);

/// How long the auxiliary contacts get their current before they are read.
const CONTACT_PULSE: Duration = Duration::from_millis(5);
/// The capacitor of the pulse circuit can end the pulse 13 ms after its start.
/// A reading later than this does not count.
const CONTACT_LIMIT: Duration = Duration::from_millis(10);

/// How long the transceiver is told to sleep. It needs 50 µs, and the supply is
/// gone long before this. The watchdog allows 100 ms.
const SLEEP_ATTEMPT: Duration = Duration::from_millis(50);

/// How many frames for Aphid-CAN wait outside the controller.
const SEND_BUFFER: usize = 1;
/// How many frames from Aphid-CAN can wait for their task. The controller holds
/// only three, which a full bus fills in 0.7 ms, and a step can take longer.
const RECEIVE_BUFFER: usize = 16;

static TO_SEND: ConstStaticCell<TxBuf<SEND_BUFFER>> = ConstStaticCell::new(TxBuf::new());
static RECEIVED: ConstStaticCell<RxBuf<RECEIVE_BUFFER>> = ConstStaticCell::new(RxBuf::new());

/// The FRAM, alone on its bus.
pub type Fram = drivers::fram::Fram<
    ExclusiveDevice<Spi<'static, Blocking, spi::mode::Master>, Output<'static>, NoDelay>,
>;

/// The peripherals of the board, set up and named by what they do.
pub struct Board {
    pub contactors: ContactorPins,
    pub contacts: ContactPins,
    pub pack_id: PackId,
    pub analog: AnalogPins,
    pub shunt: ShuntPins,
    pub transceiver: Transceiver,
    pub to_aphid_can: BufferedCanSender,
    pub from_aphid_can: BufferedCanReceiver,
    pub fram: Fram,
    pub watchdog: Peri<'static, IWDG>,
}

impl Board {
    /// Takes the peripherals from `embassy_stm32::init`. The contactor outputs
    /// are driven low first.
    pub fn new(p: Peripherals) -> Self {
        let off = |pin: Peri<'static, AnyPin>| Output::new(pin, Level::Low, Speed::Low);
        // Every input has its pull-up on the board.
        let input = |pin: Peri<'static, AnyPin>| Input::new(pin, Pull::None);
        let contactors = ContactorPins {
            positive: off(p.PC6.into()),
            negative: off(p.PC7.into()),
            precharge: off(p.PC8.into()),
        };
        let contacts = ContactPins {
            pulse: off(p.PB2.into()),
            positive: input(p.PC9.into()),
            negative: input(p.PA8.into()),
        };

        // The bootloader has released both pins, and the transceiver is in
        // standby until now.
        let transceiver = Transceiver {
            _enable: Output::new(p.PB6, Level::High, Speed::Low),
            standby_n: Output::new(p.PB7, Level::High, Speed::Low),
        };
        let can = CanConfigurator::new(p.FDCAN1, p.PB8, p.PB9, Irqs);
        let can = BusMode::Normal
            .start(can)
            .buffered(TO_SEND.take(), RECEIVED.take());

        let reference = VoltageReferenceBuffer::new(p.VREFBUF, Vrs::VREF2, Hiz::CONNECTED);
        // The ADCs calibrate themselves against it.
        block_for(REFERENCE_START);
        let adc = Adc::new(p.ADC1, AdcConfig::default());
        let vrefint = adc.enable_vrefint();
        let analog = AnalogPins {
            calibration: vrefint.calibrated_value(),
            adc,
            vrefint,
            stack: AmplifierPins::new(p.PC0, p.PC1),
            output: AmplifierPins::new(p.PC2, p.PC3),
            safe_power: p.PA2,
            diag: input(p.PB1.into()),
            _reference: reference,
        };
        let shunt = ShuntPins {
            adc: Adc::new(p.ADC2, AdcConfig::default()),
            pins: AmplifierPins::new(p.PA0, p.PA1),
        };

        let mut config = spi::Config::default();
        config.frequency = FRAM_CLOCK;
        let spi = Spi::new_blocking(p.SPI2, p.PB13, p.PB15, p.PB14, config);
        let select = Output::new(p.PB12, Level::High, Speed::VeryHigh);
        let Ok(fram) = ExclusiveDevice::new_no_delay(spi, select);

        Self {
            contactors,
            contacts,
            pack_id: PackId(input(p.PC13.into())),
            analog,
            shunt,
            transceiver,
            to_aphid_can: can.writer(),
            from_aphid_can: can.reader(),
            fram: Fram::new(fram),
            watchdog: p.IWDG,
        }
    }
}

/// The low-side switches of the contactor coils.
pub struct ContactorPins {
    positive: Output<'static>,
    negative: Output<'static>,
    precharge: Output<'static>,
}

impl ContactorPins {
    pub fn apply(&mut self, contactors: Contactors) {
        self.positive.set_level(contactors.positive.into());
        self.negative.set_level(contactors.negative.into());
        self.precharge.set_level(contactors.precharge.into());
    }
}

/// The auxiliary contacts, and the switch of the current through them.
pub struct ContactPins {
    pulse: Output<'static>,
    positive: Input<'static>,
    negative: Input<'static>,
}

impl ContactPins {
    /// Reads both contacts at the end of a pulse. `None` when another task has
    /// held up this one for so long that the pulse may have ended.
    pub async fn read(&mut self) -> Option<MainContacts> {
        let start = Instant::now();
        self.pulse.set_high();
        Timer::after(CONTACT_PULSE).await;
        // A closed contact pulls its pin to ground.
        let contacts = MainContacts {
            negative: self.negative.is_low(),
            positive: self.positive.is_low(),
        };
        let taken = start.elapsed();
        self.pulse.set_low();
        (taken <= CONTACT_LIMIT).then_some(contacts)
    }
}

/// The wire that tells which pack the board is in.
pub struct PackId(Input<'static>);

impl PackId {
    /// Waits until the input has settled after the start of the MCU.
    pub async fn read(self) -> Bms {
        Timer::at(Instant::MIN + PACK_ID_SETTLE).await;
        // Both levels give the node of a BMS.
        defmt::unwrap!(
            Bms::try_from(NodeId::from_pack_id(self.0.is_high())).ok(),
            "PACK ID gives no BMS"
        )
    }
}

/// The CAN transceiver, which also switches the supply of the board.
pub struct Transceiver {
    /// High all the time. Kept because a pin is released when its driver is
    /// dropped.
    _enable: Output<'static>,
    standby_n: Output<'static>,
}

impl Transceiver {
    /// Switches the supply of the board off. This returns when a frame on the
    /// bus has kept it on.
    pub fn sleep(&mut self) {
        self.standby_n.set_low();
        block_for(SLEEP_ATTEMPT);
        self.standby_n.set_high();
    }
}

/// The two outputs of an isolated amplifier.
struct AmplifierPins<T: 'static> {
    positive: AnyAdcChannel<'static, T>,
    negative: AnyAdcChannel<'static, T>,
}

impl<T: DefaultInstance> AmplifierPins<T> {
    fn new(positive: impl AdcChannel<T> + 'static, negative: impl AdcChannel<T> + 'static) -> Self {
        Self {
            positive: positive.degrade_adc(),
            negative: negative.degrade_adc(),
        }
    }

    /// Reads each output against ground. The check of their mean needs both,
    /// and the difference follows from them, so the differential mode of the ADC
    /// is not used.
    fn read(&mut self, adc: &mut Adc<'static, T>) -> AmplifierReading {
        AmplifierReading {
            positive: adc.blocking_read(&mut self.positive, SAMPLE_TIME),
            negative: adc.blocking_read(&mut self.negative, SAMPLE_TIME),
        }
    }
}

/// The amplifier of the shunt, with an ADC of its own, because it is read
/// between the steps too.
pub struct ShuntPins {
    adc: Adc<'static, ADC2>,
    pins: AmplifierPins<ADC2>,
}

impl ShuntPins {
    /// Takes about 40 µs.
    pub fn read(&mut self) -> AmplifierReading {
        self.pins.read(&mut self.adc)
    }
}

/// The inputs that are read once in each step.
pub struct AnalogPins {
    adc: Adc<'static, ADC1>,
    vrefint: VrefInt,
    /// The factory reading of VREFINT.
    calibration: u16,
    stack: AmplifierPins<ADC1>,
    output: AmplifierPins<ADC1>,
    safe_power: Peri<'static, PA2>,
    diag: Input<'static>,
    /// 2.9 V for both ADCs.
    _reference: VoltageReferenceBuffer<'static, VREFBUF>,
}

impl AnalogPins {
    /// Samples every input, which takes about 0.1 ms, and adds the `currents`
    /// since the last step. An ADC that never finishes hangs the step, and the
    /// watchdog then resets the MCU.
    pub fn sample(&mut self, currents: [Option<AmplifierReading>; MAX_CURRENTS]) -> Readings {
        let stack = self.stack.read(&mut self.adc);
        let output = self.output.read(&mut self.adc);
        let safe_power = self.adc.blocking_read(&mut self.safe_power, SAMPLE_TIME);
        // Last, because VREFINT needs 12 µs to start before the first step.
        let vrefint = self.adc.blocking_read(&mut self.vrefint, SAMPLE_TIME);

        Readings {
            reference: AdcReference::from_vrefint(self.calibration, vrefint),
            diag: self.diag.is_high(),
            currents,
            stack,
            output,
            safe_power,
        }
    }
}
