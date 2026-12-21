# Shared crates

`no_std` Rust crates shared between firmware, the bootloader and host code:
the CAN protocol, the parameter model, the bootloader protocol, and the units,
time, filters, fresh values, heartbeat and fault set every ECU's logic shares (`ecu-core`). They are
members of the host workspace, so `just host test` runs their tests on the
desktop.
