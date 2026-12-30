---
id: zeyx.rv
title: Watch the resolver video and document how the offset is written
status: open
priority: P1
created: "2026-12-30T11:29:11.842970788Z"
updated: "2026-12-30T11:29:11.842970788Z"
tags:
  - manual
  - vcm
  - site
---

## Summary
The motor and the inverter come from different cars, so the number engraved on the motor housing has to be written to the inverter. The video at <https://youtu.be/Of2vCYgblY4> describes the resolver configuration. Watch it and write the details on the wiki, so that the later tasks do not have to guess.

A search on 2026-12-30 found the inverter's diagnostic identifiers, `0x784` for requests and `0x78C` for answers, in <https://github.com/dalathegreat/leaf_can_bus_messages>, and that LeafSpy Pro can write the offset, in <https://github.com/dalathegreat/Nissan-LEAF-Inverter-Upgrade>. It found no description of the bytes.

## Steps
1. Watch the video and note, with the time in the video for each:
   - Which tool writes the offset, how it connects, and to which bus.
   - Where the number is on the motor, its format, unit and sign, and how it is typed into the tool.
   - Whether the tool shows the old value first, and reads the new one back.
   - What state the car is in: ignition, high voltage, gear, and whether other ECUs have to be present.
   - Whether the inverter needs a power cycle afterwards.
   - How a wrong value shows, and any warnings.
   - Any CAN identifiers or bytes that are visible.
2. Read the number on the motor in the workshop and take a photo of it.
3. Write it down on the `inverter` wiki page in a section "Resolver offset", with the video as the source. Link to it from the note on the `motor` page.

## Expected result
- The `inverter` page describes the procedure, and says which of the points above the video does not answer.
- The page has the number on this motor.
- `just site build` passes.