# Manager command line

The program `manager-cli`. It does what the manager does on the bus from a
terminal, a script or an agent. The library is in `../manager-core`.

```sh
just manager cli --help
just manager cli flash --node <id> <image.bin>
```

The firmware update follows the protocol on
[the bootloader wiki page](https://bladlus.se/wiki/bootloader/).
