//! The board this firmware runs on: revision A of the VCM, the KiCad project
//! in `ecus/vcm/hardware`. No other revision is supported.
//!
//! This is the only module that names pins. Everything else gets its
//! peripherals from [`Board`]. The names are those of the nets in the
//! schematic.
//!
//! | Signal | Pin | Notes |
//! | --- | --- | --- |
//! | `POWER_HOLD` | PA8 | high = the VCM holds its own supply |
//! | `BRAKE_LIGHT_CMD` | PC1 | STOP, high-side chip 1, output 0 |
//! | `REVERSE_LIGHT_CMD` | PA0 | chip 1, output 1 |
//! | `EV_CTRL_CMD` | PA1 | chip 1, output 2 |
//! | `FAN_CTRL_CMD` | PA2 | chip 1, output 3 |
//! | `HS1_FAULT_NRST` | PA3 | high = an overloaded output stays off |
//! | `HS1_ISENSE` | PA4, ADC2 | sense pin of chip 1 |
//! | `HS1_SENSE_EN` | PA5 | high = the sense pin is on |
//! | `HS1_SEL0` / `HS1_SEL1` | PC5 / PB0 | output on the sense pin |
//! | `DCDC_EN_CMD` | PB10 | chip 2 |
//! | `CHG_LED_RED_CMD` / `CHG_LED_GREEN_CMD` | PB2 / PB1 | chip 2 |
//! | `LOCK_A_CMD` / `LOCK_B_CMD` | PB11 / PB14 | inputs of the H-bridge |
//! | `LOCK_NSLEEP` | PB6 | low = the H-bridge sleeps |
//! | `IGN_DIN` / `CRANK_DIN` | PC6 / PC7 | high = closed |
//! | `BRAKE1_DIN` / `BRAKE2_DIN` | PC13 / PC15 | high = closed |
//! | `D1_DIN` / `D2_DIN` | PC8 / PC9 | high = closed |
//! | `R1_DIN` / `R2_DIN` | PA12 / PB5 | high = closed |
//! | `PARK_BRAKE_DIN` | PC14 | high = closed |
//! | `INTLK_DIN` | PB7 | high = closed |
//! | `ACCEL_HOME_DIN` | PA11 | low = closed |
//! | `LOCK_FB_DIN` | PC4 | low = closed |
//! | `CHG_STOP_DIN` | PA15 | low = closed |
//! | `ACCEL1_AIN` | PC0, ADC1 | |
//! | `ACCEL2_AIN` | PC2, ADC2 | |
//! | `ACCEL_5V_AIN` | PC3, ADC1 | |
//! | `SAFE_PWR_AIN` | PA6, ADC2 | |
//! | `VIN_AIN` | PA7, ADC2 | the protected B+ supply |
//! | `PP_AIN` | PB15, ADC2 | |
//! | `LINK_MAIN_TO_MON` | PA9, USART1 TX | |
//! | `LINK_MON_TO_MAIN` | PA10, USART1 RX | |
//! | `APHID_CAN_RX` / `APHID_CAN_TX` | PB8 / PB9, FDCAN1 | PB8 is also BOOT0, see the option bytes on the wiki |
//! | `EV_CAN_RX` / `EV_CAN_TX` | PB12 / PB13, FDCAN2 | the supervisor holds the transceiver in standby |
//! | `FRAM_SCK` / `FRAM_MISO` / `FRAM_MOSI` | PC10 / PC11 / PC12, SPI3 | |
//! | `FRAM_CS` | PD2 | low = selected |
//! | `MAIN_LED` | PB4 | off, it has no use yet |
//! | HSE | PF0 / PF1 | 16 MHz crystal |

use ecu_common::BusMode;
use ecu_core::AdcReference;
use embassy_stm32::adc::{Adc, AdcConfig, SampleTime, VrefInt};
use embassy_stm32::can::{
    self, BufferedCanReceiver, BufferedCanSender, CanConfigurator, CanRx, CanTx, RxBuf, TxBuf,
};
use embassy_stm32::gpio::{AnyPin, Input, Level, Output, Pull, Speed};
use embassy_stm32::mode::{Async, Blocking};
use embassy_stm32::peripherals::{
    ADC1, ADC2, DMA1_CH1, DMA1_CH2, FDCAN1, FDCAN2, IWDG, PA4, PA6, PA7, PB15, PC0, PC2, PC3,
    USART1,
};
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::time::Hertz;
use embassy_stm32::usart::{self, RingBufferedUartRx, Uart, UartTx};
use embassy_stm32::{Peri, Peripherals, bind_interrupts, dma};
use embedded_hal_bus::spi::{ExclusiveDevice, NoDelay};
use static_cell::ConstStaticCell;
use vcm_common::high_side::Channel;
use vcm_common::link::BAUD_RATE;
use vcm_control::inputs::{Analog, Switches};
use vcm_control::outputs::{InletLock, Pins};

bind_interrupts!(struct Irqs {
    FDCAN1_IT0 => can::IT0InterruptHandler<FDCAN1>;
    FDCAN1_IT1 => can::IT1InterruptHandler<FDCAN1>;
    FDCAN2_IT0 => can::IT0InterruptHandler<FDCAN2>;
    FDCAN2_IT1 => can::IT1InterruptHandler<FDCAN2>;
    USART1 => usart::InterruptHandler<USART1>;
    DMA1_CHANNEL1 => dma::InterruptHandler<DMA1_CH1>;
    DMA1_CHANNEL2 => dma::InterruptHandler<DMA1_CH2>;
});

/// How long each ADC input is sampled: 18 µs at the 36 MHz of the ADC. The
/// datasheet asks for at least 4 µs for VREFINT, and allows this time for a
/// source of up to 33 kΩ. The sources above that have 100 nF at the pin.
const SAMPLE_TIME: SampleTime = SampleTime::CYCLES640_5;

/// Holds about four frames from the supervisor.
static LINK_BUFFER: ConstStaticCell<[u8; 128]> = ConstStaticCell::new([0; 128]);

/// The clock of the FRAM, an eighth of the system clock. The chip allows
/// 40 MHz, but 36 MHz would leave only 5 ns to read its answer.
const FRAM_CLOCK: Hertz = Hertz(18_000_000);

/// How many frames for Aphid-CAN wait outside the controller. Few, so that a contactor
/// command is not held up.
pub const APHID_CAN_SEND_BUFFER: usize = 1;
/// How many frames from Aphid-CAN can wait for their task. The controller holds only
/// three, which a full bus fills in 0.7 ms, and a step can take longer. These last
/// for 3.5 ms.
const APHID_CAN_RECEIVE_BUFFER: usize = 16;

static APHID_CAN_TO_SEND: ConstStaticCell<TxBuf<APHID_CAN_SEND_BUFFER>> =
    ConstStaticCell::new(TxBuf::new());
static APHID_CAN_RECEIVED: ConstStaticCell<RxBuf<APHID_CAN_RECEIVE_BUFFER>> =
    ConstStaticCell::new(RxBuf::new());

/// The FRAM, alone on its bus.
pub type Fram = drivers::fram::Fram<
    ExclusiveDevice<Spi<'static, Blocking, spi::mode::Master>, Output<'static>, NoDelay>,
>;

/// The peripherals of the board, set up and named by what they do.
pub struct Board {
    pub controls: Controls,
    pub switches: SwitchPins,
    pub analog: AnalogPins,
    pub to_ev_can: CanTx<'static>,
    pub from_ev_can: CanRx<'static>,
    pub to_aphid_can: BufferedCanSender,
    pub from_aphid_can: BufferedCanReceiver,
    pub to_supervisor: UartTx<'static, Async>,
    pub from_supervisor: RingBufferedUartRx<'static>,
    pub fram: Fram,
    pub watchdog: Peri<'static, IWDG>,
}

impl Board {
    /// Takes the peripherals from `embassy_stm32::init`. POWER_HOLD is driven
    /// high first. With the key off, the supply lasts about 90 ms without it.
    pub fn new(p: Peripherals) -> Self {
        let power_hold = Output::new(p.PA8, Level::High, Speed::Low);
        let off = |pin: Peri<'static, AnyPin>| Output::new(pin, Level::Low, Speed::Low);
        let controls = Controls {
            power_hold,
            stop: off(p.PC1.into()),
            reverse: off(p.PA0.into()),
            ev_ctrl: off(p.PA1.into()),
            fan_ctrl: off(p.PA2.into()),
            dcdc_en: off(p.PB10.into()),
            led_red: off(p.PB2.into()),
            led_green: off(p.PB1.into()),
            lock_a: off(p.PB11.into()),
            lock_b: off(p.PB14.into()),
            lock_awake: off(p.PB6.into()),
            high_side_select0: off(p.PC5.into()),
            high_side_select1: off(p.PB0.into()),
            _high_side_sense_enable: Output::new(p.PA5, Level::High, Speed::Low),
            _high_side_latch: Output::new(p.PA3, Level::High, Speed::Low),
            _led: off(p.PB4.into()),
        };
        // Every input has its pull-up or pull-down on the board.
        let input = |pin: Peri<'static, AnyPin>| Input::new(pin, Pull::None);
        let switches = SwitchPins {
            ign: input(p.PC6.into()),
            crank: input(p.PC7.into()),
            brake1: input(p.PC13.into()),
            brake2: input(p.PC15.into()),
            d1: input(p.PC8.into()),
            d2: input(p.PC9.into()),
            r1: input(p.PA12.into()),
            r2: input(p.PB5.into()),
            pedal_home: input(p.PA11.into()),
            park_brake: input(p.PC14.into()),
            interlock: input(p.PB7.into()),
            lock_fb: input(p.PC4.into()),
            chg_stop: input(p.PA15.into()),
        };

        let adc1 = Adc::new(p.ADC1, AdcConfig::default());
        let vrefint = adc1.enable_vrefint();
        let analog = AnalogPins {
            calibration: vrefint.calibrated_value(),
            adc1,
            adc2: Adc::new(p.ADC2, AdcConfig::default()),
            accel1: p.PC0,
            accel2: p.PC2,
            accel_supply: p.PC3,
            safe_power: p.PA6,
            b_plus: p.PA7,
            pp: p.PB15,
            high_side_sense: p.PA4,
            vrefint,
        };

        let mut link = usart::Config::default();
        link.baudrate = BAUD_RATE;
        // The supervisor does not drive the line while it is in reset.
        link.rx_pull = Pull::Up;
        let link = Uart::new(p.USART1, p.PA10, p.PA9, p.DMA1_CH1, p.DMA1_CH2, Irqs, link);
        // Only a bit rate that the clock cannot give is an error.
        let (to_supervisor, from_supervisor) = defmt::unwrap!(link).split();

        let aphid_can = CanConfigurator::new(p.FDCAN1, p.PB8, p.PB9, Irqs);
        let aphid_can = BusMode::Normal
            .start(aphid_can)
            .buffered(APHID_CAN_TO_SEND.take(), APHID_CAN_RECEIVED.take());
        let ev_can = CanConfigurator::new(p.FDCAN2, p.PB12, p.PB13, Irqs);
        let (to_ev_can, from_ev_can, _) = BusMode::Normal.start(ev_can).split();

        let mut spi = spi::Config::default();
        spi.frequency = FRAM_CLOCK;
        let spi = Spi::new_blocking(p.SPI3, p.PC10, p.PC12, p.PC11, spi);
        let select = Output::new(p.PD2, Level::High, Speed::VeryHigh);
        let Ok(fram) = ExclusiveDevice::new_no_delay(spi, select);

        Self {
            controls,
            switches,
            analog,
            to_ev_can,
            from_ev_can,
            to_aphid_can: aphid_can.writer(),
            from_aphid_can: aphid_can.reader(),
            to_supervisor,
            from_supervisor: from_supervisor.into_ring_buffered(LINK_BUFFER.take()),
            fram: Fram::new(fram),
            watchdog: p.IWDG,
        }
    }
}

/// The output pins.
pub struct Controls {
    power_hold: Output<'static>,
    stop: Output<'static>,
    reverse: Output<'static>,
    ev_ctrl: Output<'static>,
    fan_ctrl: Output<'static>,
    dcdc_en: Output<'static>,
    led_red: Output<'static>,
    led_green: Output<'static>,
    lock_a: Output<'static>,
    lock_b: Output<'static>,
    lock_awake: Output<'static>,
    high_side_select0: Output<'static>,
    high_side_select1: Output<'static>,
    // These never change. They are kept because a pin is released when its
    // driver is dropped.
    _high_side_sense_enable: Output<'static>,
    /// After an overload an output of the chip stays off until the VCM has
    /// slept. With the pin low it would switch on into the same short again
    /// and again, and could blow the VCM's own fuse.
    _high_side_latch: Output<'static>,
    _led: Output<'static>,
}

impl Controls {
    /// Sets every pin.
    pub fn apply(&mut self, pins: &Pins, high_side_select: Channel) {
        self.power_hold.set_level(pins.keep_alive.into());
        self.stop.set_level(pins.stop.into());
        self.reverse.set_level(pins.reverse.into());
        self.ev_ctrl.set_level(pins.ev_ctrl.into());
        self.fan_ctrl.set_level(pins.fan_ctrl.into());
        self.dcdc_en.set_level(pins.dcdc_en.into());
        self.led_red.set_level(pins.led_red.into());
        self.led_green.set_level(pins.led_grn.into());
        self.drive_lock(pins.inlet_lock);
        self.select(high_side_select);
    }

    /// The H-bridge sleeps while the motor is off.
    fn drive_lock(&mut self, lock: InletLock) {
        let (a, b) = lock.pins();
        self.lock_a.set_level(a.into());
        self.lock_b.set_level(b.into());
        self.lock_awake.set_level((a || b).into());
    }

    fn select(&mut self, channel: Channel) {
        let (select0, select1) = channel.select_pins();
        self.high_side_select0.set_level(select0.into());
        self.high_side_select1.set_level(select1.into());
    }
}

/// The switch inputs.
pub struct SwitchPins {
    ign: Input<'static>,
    crank: Input<'static>,
    brake1: Input<'static>,
    brake2: Input<'static>,
    d1: Input<'static>,
    d2: Input<'static>,
    r1: Input<'static>,
    r2: Input<'static>,
    pedal_home: Input<'static>,
    park_brake: Input<'static>,
    interlock: Input<'static>,
    lock_fb: Input<'static>,
    chg_stop: Input<'static>,
}

impl SwitchPins {
    /// The levels as they are now.
    pub fn read(&self) -> Switches {
        Switches {
            ign: self.ign.is_high(),
            crank: self.crank.is_high(),
            brake1: self.brake1.is_high(),
            brake2: self.brake2.is_high(),
            d1: self.d1.is_high(),
            d2: self.d2.is_high(),
            r1: self.r1.is_high(),
            r2: self.r2.is_high(),
            pedal_home: self.pedal_home.is_high(),
            park_brake: self.park_brake.is_high(),
            interlock: self.interlock.is_high(),
            lock_fb: self.lock_fb.is_high(),
            chg_stop: self.chg_stop.is_high(),
        }
    }
}

/// The analog inputs. The two accelerator signals are on different ADCs.
pub struct AnalogPins {
    adc1: Adc<'static, ADC1>,
    adc2: Adc<'static, ADC2>,
    accel1: Peri<'static, PC0>,
    accel2: Peri<'static, PC2>,
    accel_supply: Peri<'static, PC3>,
    safe_power: Peri<'static, PA6>,
    b_plus: Peri<'static, PA7>,
    pp: Peri<'static, PB15>,
    high_side_sense: Peri<'static, PA4>,
    vrefint: VrefInt,
    /// The factory reading of VREFINT.
    calibration: u16,
}

impl AnalogPins {
    /// Samples every input, which takes about 0.15 ms. An ADC that never
    /// finishes hangs the step, and the watchdog then resets the MCU.
    pub fn sample(&mut self) -> Analog {
        let accel1 = self.adc1.blocking_read(&mut self.accel1, SAMPLE_TIME);
        let accel2 = self.adc2.blocking_read(&mut self.accel2, SAMPLE_TIME);
        let accel_supply = self.adc1.blocking_read(&mut self.accel_supply, SAMPLE_TIME);
        let safe_power = self.adc2.blocking_read(&mut self.safe_power, SAMPLE_TIME);
        let b_plus = self.adc2.blocking_read(&mut self.b_plus, SAMPLE_TIME);
        let pp = self.adc2.blocking_read(&mut self.pp, SAMPLE_TIME);
        let high_side_sense = self
            .adc2
            .blocking_read(&mut self.high_side_sense, SAMPLE_TIME);
        // Last, because VREFINT needs 12 µs to start before the first step.
        let vrefint = self.adc1.blocking_read(&mut self.vrefint, SAMPLE_TIME);

        let reference = AdcReference::from_vrefint(self.calibration, vrefint);
        Analog {
            accel1: reference.pin_voltage(accel1),
            accel2: reference.pin_voltage(accel2),
            accel_supply: reference.pin_voltage(accel_supply),
            b_plus: reference.pin_voltage(b_plus),
            safe_power: reference.pin_voltage(safe_power),
            pp: reference.pin_voltage(pp),
            high_side_sense: reference.pin_voltage(high_side_sense),
        }
    }
}
