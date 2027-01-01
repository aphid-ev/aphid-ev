---
id: zeyx.ae
title: Send the values of the inverter and the DC/DC converter on Aphid-CAN for the manager
status: open
priority: P3
created: "2027-01-01T01:31:20.544350539Z"
updated: "2027-01-01T15:03:19.055998877Z"
tags:
  - crates
  - vcm
  - site
depends_on:
  - 6y59.5n
  - 6y59.a4
---

## Summary
The live data of the VCM from `6y59.5n` gets the values that the inverter and the DC/DC converter report on EV-CAN, so that the manager can show them. They were left out of `6y59.5n` because nobody has verified the fields, and the manager would show numbers that may be wrong. The user asked for this task on 2027-01-01.

## Component
`crates/aphid-can` for the messages, `crates/ev-can`, `crates/vcm-control`, the `ev-can`, `aphid-can` and `main-firmware` wiki pages.

## Acceptance criteria
- [ ] From the inverter: the voltage and the current of the DC link, the temperatures of the motor and the inverter, and its error code.
- [ ] From the DC/DC converter: its output voltage and current, and its temperature, as far as it reports them.
- [ ] Only fields that were verified on our own parts are sent.
- [ ] A value that is not known, or whose sender is silent, is sent as unknown.
- [ ] The messages use free places in the turn of the status messages, see `vcm_control::status`, so that the contactor command waits behind no more frames than before.
- [ ] Encoding and decoding with the expected bytes written out, and a test in the simulated car.

## Implementation notes
- `6y59.a4` measures the fields of the inverter on the bench.
- The DC/DC converter is part of the Mitsubishi OBC. Its messages come with the charging epic `m9a5` and are not in `crates/ev-can` yet. Do the inverter first and split this task if the converter is not verified by then.
- The VCM drops the temperatures of the inverter today. `6y59.6n` needs them for the fan.

## Verification
- `just host ci`, `just vcm ci-firmware`, `just bms build`, `just display build`, `just site build`.