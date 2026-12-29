# battery-sim

Simulates the two battery packs and runs the application of both BMS
controllers, `crates/bms-control`, on them. The integration tests use the
library, and the command line tool writes a run to a CSV file.

```sh
just bms sim                                # an hour of driving
just bms sim charge --minutes 600 --start 30
just bms sim --help
```

[The wiki](https://bladlus.se/wiki/firmware/#battery-sim) says what is
simulated.
