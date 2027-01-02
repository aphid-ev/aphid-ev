# Manager command line

The program `manager-cli`. It does what the manager does on the bus from a
terminal, a script or an agent. The library is in `../manager-core`.

```sh
just manager cli --help
just manager cli scan
just manager cli parameters list --node <id>
just manager cli update
just manager cli flash --node <id> <image.bin>
just manager cli --simulate flash --node <id> <image.bin>
```

The last one uses a simulated car and needs no hardware. The
[manager wiki page](https://bladlus.se/wiki/manager/) has the JSON output and the
exit codes.

The firmware update follows the protocol on
[the bootloader wiki page](https://bladlus.se/wiki/bootloader/).
