---
id: zeyx.cn
title: Read and write the resolver offset of the inverter from the manager
status: open
priority: P2
created: "2026-12-30T11:30:07.088623609Z"
updated: "2026-12-30T11:30:07.088623609Z"
tags:
  - manager
  - crates
  - safety
depends_on:
  - zeyx.x4
  - 6y59.2t
---

## Summary
The motor and the inverter come from different cars, and the number on the motor has to be in the inverter. The manager reads and writes it through the service socket and the service mode of the VCM. The frames come from the recording of `zeyx.x4`.

## Component
`crates/ev-can` for the frames, `apps/manager`, core library and command line, the `inverter` wiki page.

## Acceptance criteria
- [ ] Reading shows the offset in the same form as on the motor housing.
- [ ] Writing shows the old value, saves it to a file, asks the user to type the new number twice, writes it and reads it back. Another value than the one written is an error.
- [ ] After a write it says to switch the inverter off and on if the recording shows that this is needed, and to do the first test with the driven wheels off the ground.
- [ ] A number outside the range that the wiki gives is refused.
- [ ] Host tests against a fake inverter made from the recording: read, write, a refusal, no answer, and a write that does not take.

## Implementation notes
- Only the bytes that the recording or a source on the wiki shows. Do not guess. Stop and ask if the recording is not enough, for example when the inverter wants a key that changes.
- Do not copy code or tables from `leaf_can_bus_messages`, which is GPL-3.0.
- If LeafSpy already did the job and the user does not want this any more, cancel the task.

## Safety
A wrong offset makes the inverter drive the motor with the wrong angle. The torque can then be wrong or unintended.

## Verification
`just host ci`, `just site build`.