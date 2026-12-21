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
[[Monitor firmware]] describe what the two [[vcm|VCM]] applications do.

Most of this is planned. Today `crates/ecu-core`, `crates/ev-can`,
`crates/boot-protocol` and `crates/vcm-core` exist, and the VCM binaries
only start up.

# Crates {#crates}

| Crate | Used by | Holds |
| --- | --- | --- |
| `crates/ecu-core` | Every ECU | Units, time, debounce and timeout filters, the latched fault set |
| `crates/ev-can` | VCM main and monitor | The [[EV-CAN]] messages on CAN1 |
| CAN2 message crate | VCM main, BMS, manager | The messages between the DIY ECUs, with their alive counter and CRC checks |
| Parameter crate | Every ECU that has parameters, manager | The parameter model and its protocol |
| `crates/boot-protocol` | Bootloader, every application, manager | The [[bootloader]] protocol and the image header |
| `crates/vcm-common` | VCM main and monitor | The serial link between the two MCUs, the scaling of the board's dividers, the diagnosis of the high-side switches, the monitor's fixed limits |
| `crates/vcm-control` | VCM main | The main application |
| `crates/vcm-supervisor` | VCM monitor | The monitor application |
| `crates/bms-control` | BMS | The BMS application |
| `ecus/common` | Every firmware binary | Clock setup, CAN controller setup, parameter storage in flash, the watchdog |

`crates/vcm-common` is today's `crates/vcm-core` under a new name.

Three rules keep the split:

- A crate under `crates/` depends on no HAL, so it builds on the host and
  CI runs its tests. `ecus/common` depends on embassy and has no host
  tests, so it holds only setup code that is the same on every ECU.
- `vcm-control` and `vcm-supervisor` never depend on each other. Each MCU
  links its own application crate, and the dependency list of the monitor
  binary names all the code that runs in the monitor.
- A change to the serial link in `vcm-common` changes the wire format
  between the two MCUs, so both have to be flashed.

The VCM main application and the BMS run on the same MCU, the STM32G491,
and `bms-control` has the same form as `vcm-control`. The host tests can
therefore run the two applications against each other.

# The step function {#step}

Each application crate has one state struct with one function:

```rust
fn step(&mut self, now: Instant, inputs: &Inputs, config: &Config) -> Outputs
```

- `now` is the time since start in milliseconds. The crate reads no clock,
  so a test sets the time.
- `inputs` is a snapshot: voltages in millivolts, switch levels and the
  messages received since the last step, already decoded.
- `config` holds the parameters, each checked against its bounds before it
  gets here. The monitor has none; see [[Monitor firmware#fixed-limits]].
- `Outputs` is complete on every step: the level of every output pin and
  every frame to send. The binary applies all of it each time.

The step runs every 10 ms, which is the period of the torque request and
of the contactor command.

Each application has one list of faults and one table that gives the
reaction to each. The table is the code form of the table under
[[safety#fault-reactions]].

The step function has no path that panics. It takes no value out of an
`Option` or a `Result` without handling the other case, and it does not
index a slice with a value that can be out of range.

# The binary {#binary}

- `board.rs` is the only module that names pins. It states which board
  revision the firmware supports.
- One task owns the application state. Every 10 ms it gathers the
  snapshot, calls the step function and applies the outputs.
- The other tasks receive: CAN frames, bytes on the serial link and ADC
  samples. They decode what arrives and pass it to the first task. None of
  them decides anything.

The binary has no behaviour of its own, so `just <ecu> build` is its only
check in CI.

# Tests {#tests}

- Each module of an application crate has unit tests with the limits from
  this wiki.
- A simulation on the host runs `vcm-control` and `vcm-supervisor`
  together. They exchange the encoded bytes of the serial link, and a
  simulated inverter and two simulated BMS answer on CAN. The
  [[contactors#closing|closing sequence]] is one test, and every row of
  the [[safety#fault-reactions|fault table]] is one test.
- Property tests check rules that hold for any input: no safe power while
  the interlock loop is open, no accelerating torque while a brake switch
  is closed, zero torque outside the drive state, and no panic.
- Every wire format has a test with the expected bytes written out.

# VCM serial link {#link}

The two MCUs of the VCM exchange [postcard](https://docs.rs/postcard)
messages over a UART, each framed with COBS and protected by a CRC. Each
MCU sends its whole state at a fixed period. There are no requests and no
replies, so a lost frame needs no retry.

Every message carries a protocol version, a sequence number and the last
sequence number received from the other MCU. An MCU that still sends but
no longer receives is found by the sequence number it returns. The 100 ms
timeouts are in the table under [[safety#fault-reactions]].
