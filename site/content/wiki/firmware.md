---
title: ECU firmware structure
category: Firmware
tags: [software, vcm, bms, safety]
created: 2026-12-21
---

The firmware of every DIY ECU is split the same way. The behaviour is in
library crates that build and run their tests on the host. The binary that
runs on the MCU reads the inputs, calls the library and drives the outputs.
This page describes the split and the crates. [[Main firmware]] and
[[Supervisor firmware]] describe what the two [[vcm|VCM]] applications do.

Most of this is planned. Today `crates/ecu-core`, `crates/ev-can`,
`crates/aphid-can`, `crates/parameters`, `crates/drivers`, `crates/boot-protocol`,
`crates/vcm-common`, `crates/vcm-control`, `crates/vcm-supervision`,
`crates/bms-control`, `crates/display-control` and `crates/display-ui` exist.
`bms-control` so far follows the [[contactors#bms-rules|contactor command]], corrects the
current, counts the [[bms#charge-counter|charge]], tracks the
[[bms#freshness|age of the measurements]], calculates the
[[bms#current-limits|current limits]], checks the
[[contactors#measurements|pack voltages]] and the
[[contactors#aux-contacts|auxiliary contacts]], and makes the
[[safety#cell-protection|open requests and trips]]. It also estimates the
[[bms#soc|state of charge]], [[bms#balancing|balances]] the cells and makes all the
[[contactors#aphid-can|messages of a BMS]]. It scales the readings of the
[[bms#measurement|isolated amplifiers]] and decides when the BMS [[Aphid-CAN#sleep|sleeps]]. `ecus/common` has the clocks, the CAN
setup, the mailbox for received messages and the step loop. Both VCM binaries and the BMS
binary run their application in that loop, connected to the pins of the board. None of them has
run on a board. The BMS binary cannot read the [[bms#isospi|cell boards]] yet, so it stays blocked
and closes no contactor. The [[display]] binary shows the dial with simulated messages on a
development kit.

# Crates {#crates}

| Crate | Used by | Holds |
| --- | --- | --- |
| `crates/ecu-core` | Every ECU | Units, the scaling of ADC readings, time, debounce and timeout filters, the latched fault set, the tasks the watchdog guards, the bounds of a parameter, the rule for sleep on Aphid-CAN, see [[Aphid-CAN#sleep]] |
| `crates/ev-can` | VCM main and supervisor | The messages on [[EV-CAN]] |
| `crates/aphid-can` | VCM main, BMS, display, manager | The messages between the DIY ECUs, with their alive counter and CRC, the check for repeated or missing messages, see [[Aphid-CAN#messages]], and the list of the VCM's faults with their texts, see [[main-firmware#fault-reports]] |
| `crates/parameters` | Every ECU that has parameters, manager | The parameter model, the protocol and the storage format, see [[Parameters]] |
| `crates/drivers` | VCM main, BMS, later the display | The drivers for the chips around the MCU. So far that is the FRAM that stores the parameters, see [[parameters#storage]] |
| `crates/boot-protocol` | Bootloader, every application, manager | The [[bootloader]] protocol and the image header |
| `crates/vcm-common` | VCM main and supervisor | The serial link between the two MCUs, the scaling of the board's dividers, the diagnosis of the high-side switches, the supervisor's fixed limits |
| `crates/vcm-control` | VCM main | The main application |
| `crates/vcm-supervision` | VCM supervisor | The supervisor application |
| `crates/bms-control` | BMS | The BMS application |
| `crates/display-control` | Display | The display application: what to show from the messages on Aphid-CAN, and a demo that makes such messages without a bus |
| `crates/display-ui` | Display | The graphics of the display and the code that draws them, see [[display#graphics]] |
| `ecus/common` | The binaries of the VCM and the BMS | Clock setup, CAN controller setup, the mailbox for received messages, the step loop and its watchdog |

Three rules keep the split:

- A crate under `crates/` depends on no HAL, so it builds on the host and
  CI runs its tests. `ecus/common` depends on embassy and has no host
  tests, so it holds only setup code that is the same on every ECU.
- `vcm-control` and `vcm-supervision` never depend on each other. Each MCU
  links its own application crate, and the dependency list of the supervisor
  binary names all the code that runs in the supervisor.
- A change to the serial link in `vcm-common` changes the wire format
  between the two MCUs, so both have to be flashed.

The VCM main application and the BMS run on the same MCU, the STM32G491,
and `bms-control` has the same form as `vcm-control`. The host tests can
therefore run the two applications against each other.

# The step function {#step}

Each application crate has one state struct that implements the
`Application` trait from `ecu-core`:

```rust
fn step(&mut self, now: Instant, inputs: &Inputs, config: &Config) -> Outputs
```

- `now` is the time since start in milliseconds. The crate reads no clock,
  so a test sets the time.
- `inputs` is a snapshot: voltages in millivolts, switch levels and the
  messages received since the last step, already decoded.
- `config` holds the parameters, each checked against its bounds before it
  gets here. A parameter written while the unit is awake takes effect at
  the next step. The supervisor has none, so its `Config` is `()`; see
  [[Supervisor firmware#fixed-limits]].
- `Outputs` is complete on every step: the level of every output pin and
  every frame to send. The binary applies all of it each time.

The binary makes a new application at every wake or reset. That is how a
key cycle clears the latched faults. The binary's 10 ms task and the
host simulation call the step through the trait, so the same code runs
every application.

The step runs every 10 ms, which is the period of the torque request and
of the contactor command.

Each application has one list of faults and one table that gives the
reaction to each. The table is the code form of the table under
[[safety#fault-reactions]].

## State machines {#state-machines}

An application can hold several state machines, such as the supervisor's
Init, Active and Fault or the direction between R, N and D. There is no
framework for them. Each one follows the same form, so that a review of a
safety change reads the transitions directly:

- The state is an enum. A state that carries data, such as the fault that
  latched it, holds it in its variant.
- The state machine has a step that takes `now` and its inputs and returns
  its outputs.
- All transitions are in one `match` on the current state, which gives the
  next state.
- The outputs follow from the state after the transition, never from the
  state before it or from the transition taken.
- A state machine reads time only through the debounce and timeout
  filters, `Heartbeat`, `SleepRule` and the serial link's `Link`. It keeps
  no timestamps of its own.

## No panics {#no-panic}

The step function has no path that panics. It takes no value out of an
`Option` or a `Result` without handling the other case, and it does not
index a slice with a value that can be out of range.

# The binary {#binary}

- `board.rs` is the only module that names pins. It states which board
  revision the firmware supports.
- One task owns the application state. Every 10 ms it gathers the
  snapshot, calls the step function, applies the outputs and feeds the
  watchdog. The loop is generic over the `Application` trait and is in
  `ecus/common`. The [[display]] and the [[can-usb|CAN/USB interface]] do not
  use it yet.
- The watchdog resets the MCU 100 ms after it was last fed. A hung MCU holds
  its outputs until then. A BMS opens its contactors after the same time
  without commands.
- The [[bootloader#watchdog|bootloader]] has already started the watchdog when
  the binary starts. The first step must come within 480 ms.
- Nothing else feeds the watchdog. A binary can name other tasks that must
  not stop, such as the CAN receiver, each with the longest time it may be
  silent. The loop stops feeding the watchdog when one of them no longer
  reports in time, so the reset comes 100 ms after that.
  After a reset the [[bootloader#watchdog|bootloader]] waits 500 ms for an update.
- A task that waits for frames also reports while the bus is quiet. A silent
  bus is for the application to react to, not a reason to reset.
- The watchdog stands still while a debugger halts the core.
- The other tasks receive CAN frames and bytes on the serial link. They
  decode what arrives and pass it to the first task. None of them decides
  anything.
- In the main MCU of the VCM they also pass frames between the two CAN buses, in the
  [[main-firmware#service-mode|service mode]]. The first task says in each step which frames may.
- In the two VCM binaries no other task is guarded. If one that receives stops, its
  messages stop, and the application already treats that as a fault.
- A CAN controller that is off the bus recovers by itself. Up to five frames from before
  then go out first. A BMS that has missed the commands for 100 ms is blocked, so
  an old command closes no contactor.

The binary has no behaviour of its own, so `just <ecu> build` is its only
check in CI.

## ADC readings {#adc}

An ADC measures relative to its reference pin, VREF+. That is the 3.3 V supply
of the MCU, which is not exact. The MCU also has an internal reference, VREFINT,
and a factory reading of it, `VREFINT_CAL`, taken with VREF+ at 3.0 V. The
binary samples VREFINT together with the inputs, and `AdcReference` in `ecu-core`
scales every reading. Both VCM binaries sample their inputs at the start of each step.
That takes about 0.1 ms in the supervisor and 0.15 ms in the main MCU. If an ADC never
finishes, the step hangs and the watchdog resets the MCU.

```
VREF+ = 3.0 V × VREFINT_CAL / VREFINT
pin   = VREF+ × reading / 4095
```

A supply that drifts therefore changes no measured voltage. It is not a fault
of its own. If VREFINT or the ADC fails, the scaled readings are wrong
together. An error of more than about 10 % makes the accelerator supply read
outside 4.5 V to 5.5 V, which is a fault in the [[supervisor firmware|supervisor]].

The checks that compare the accelerator signals with their supply do not need
the scaling, because the error is the same in both.

# Tests {#tests}

- Each module of an application crate has unit tests with the limits from
  this wiki.
- A simulation on the host runs `vcm-control` and `vcm-supervision`
  together. They exchange the encoded bytes of the serial link, and a
  simulated inverter and two simulated packs answer on CAN. The packs
  follow the contactor commands with the code of `bms-control`. The
  [[contactors#closing|closing sequence]] is one test, and every row of
  the [[safety#fault-reactions|fault table]] that the VCM handles has a test.
  The row for the balancing gets one when the VCM can balance.
- Property tests check rules that hold for any input: no safe power while
  the interlock loop is open, no accelerating torque while a brake switch
  is closed, zero torque outside the drive state, and no panic.
- A simulated battery runs two `bms-control` applications, one for each pack, see
  [[#battery-sim]].
- Every wire format has a test with the expected bytes written out.

## Simulated battery {#battery-sim}

`tools/battery-sim` runs the applications of both BMS controllers on a simulated
battery. It knows the true state of every cell, so the tests check the
[[bms#current-limits|current limits]], the [[bms#soc|state of charge]] and the
[[bms#balancing|balancing]] against it.

- **Cells.** Each pack has 48 cell pairs in series, with a random spread of capacity,
  resistance and starting charge. A cell has an open-circuit voltage, a resistance
  that acts at once and two parts that build up over 15 s and 300 s. The filter of the
  BMS has only one such part, so it is not tested against its own model. The
  resistance rises in the cold, and the losses warm the cell.
- **Measurements.** Each BMS gets a current from its own shunt every millisecond, and its
  cells every 100 ms, 77 ms after the conversion.
- **Aphid-CAN.** The units exchange encoded frames, which arrive in the next step of 10 ms.
- **Errors.** A run can have an offset, a gain error and noise on the current of each shunt,
  the cell voltages and the temperatures. It can lose messages and readings of the cell boards.
  For a set time the bus or a cell board can be silent, a shunt lead can be broken, or a BMS can
  be without supply.
- **The car.** The current follows a profile: driving with regeneration, charging at
  12 A, a constant current or rest. It stays within the limits that the BMS controllers
  report, and follows a change with a time constant of 50 ms. A simplified VCM closes the contactors with a precharge, and opens them on an open request. It does not
  replace a test of `vcm-control`.

The same seed gives the same run. No value of the cell model has been measured. They are
typical for NMC cells, and the resistance is chosen to fit the table under
[[bms#voltage-limit]].

`just bms sim` runs one profile and writes the true and the reported values to a CSV file,
one line per second. `just bms sim --help` lists the options. For each pack the file has the true state of charge of the
lowest and the highest cell, the estimate and the variance of the filter for its lowest cell,
the value that the BMS reports, and how many cells it balances. The simulated VCM sends a target
for the balancing in the charge profile, from the cell extremes that both BMS controllers send.

# VCM serial link {#link}

The two MCUs of the VCM exchange [postcard](https://docs.rs/postcard)
messages over a UART at 115200 bit/s, each framed with COBS and protected by a
CRC. Each MCU sends its whole state every 10 ms, once per step. A frame takes at
most about 3 ms. There are no
requests and no replies, so a lost frame needs no retry.

| Message | Carries |
| --- | --- |
| Main to supervisor | The main application's state, the selected direction, the safe power request, and ACCEL 1, ACCEL 2 and the sensor supply as the main MCU measures them |
| Supervisor to main | The supervisor's state with the fault that latched it, whether safe power is on, the interlock input, ACCEL 1, ACCEL 2 and the sensor supply as the supervisor measures them, and the version of its firmware |

A frame holds the protocol version in one byte, the message, and a
CRC-16/IBM-3740 of both. COBS encodes the frame and a zero byte ends it.
A receiver that starts in the middle of a frame or loses bytes drops that
frame and finds the next one at the next zero byte. A frame with a bad
CRC is dropped.

## Sequence numbers {#sequence}

Every message carries a 16-bit sequence number, one more than in the
sender's previous message. It also carries the echo: the last sequence
number the sender received from the other MCU. Both wrap from 65535 to 0
and are compared within half their range, so the wrap happens about every
11 minutes and needs no special case.

A message counts when all of these hold:

- Its sequence number is newer than that of the last message received.
- Its echo is one of the numbers the receiver sent in the last 100 ms.
- Its echo is newer than the echo of the last message that counted.

The other MCU is lost when no message has counted for 100 ms. An MCU that
still sends but no longer receives keeps sending the same echo, so the
other side loses it like an MCU that has stopped. The reactions are in the table under
[[safety#fault-reactions]].

An MCU that resets begins its numbers again at 0, and the other MCU drops them as old. The
supervisor therefore forgets the numbers of the main MCU when it loses it in
[[Supervisor firmware#init|Init]], with safe power off. A main application that starts after an
[[bootloader#reset-request|update]] is then accepted. After a reset with safe power on it is
not, until the next key cycle.

After a wake the main application gives the supervisor 1 s until its first message counts.
The supervisor's bootloader [[bootloader#power-on|waits]] 500 ms at the start, and that of the main MCU
50 ms. The start times have not been measured. The
contactors [[contactors#closing|stay open]] until that message. The supervisor waits for the
main application without a limit, with safe power off.

## Protocol version {#version}

A change to a message changes the protocol version, and both MCUs have to
be flashed. A frame with another version is dropped like a damaged frame,
so two MCUs on different versions never accept each other's messages.
The main application then finds the supervisor missing 1 s after wake and does not
close the contactors. The supervisor never receives a safe power request and stays
in `Init`. The decoder returns the version it received, and the binary
logs it.
