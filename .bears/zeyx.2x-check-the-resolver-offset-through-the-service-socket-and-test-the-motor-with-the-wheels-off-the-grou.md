---
id: zeyx.2x
title: Check the resolver offset through the service socket and test the motor with the wheels off the ground
status: open
priority: P2
created: "2026-12-30T11:30:29.416289124Z"
updated: "2026-12-30T11:30:29.416289124Z"
tags:
  - manual
  - vcm
  - safety
depends_on:
  - zeyx.cn
  - 6y59.8z
---

## Summary
Read and write the resolver offset from the manager through the service socket, and check that the motor turns as it should.

## Steps
1. With the key in RUN and the contactors open in the service mode, read the offset. Compare it with the number on the motor.
2. Write the same number, read it back, turn the key off and on, and read it again.
3. Try to read it in Ready.
4. Lift the driven wheels off the ground and secure the car. Nobody is near the wheels. Keep a hand on the emergency switch.
5. Give a small torque forward, then in reverse.

## Expected result
- The number is the one on the motor and stays after a key cycle.
- The contactors stay open during the service mode, and until the key has been off.
- The request in Ready is refused.
- The wheels start smoothly in the right direction, without jerks or noise, and stop when the pedal is released.