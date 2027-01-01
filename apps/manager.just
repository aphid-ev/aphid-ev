# The manager, in the host workspace. `just host ci` checks and tests it.

# Run the command line in the current directory, see `just manager cli --help`
[no-cd]
[positional-arguments]
cli *args:
    cargo run --quiet --manifest-path '{{ source_directory() }}/../Cargo.toml' -p manager-cli -- "$@"
