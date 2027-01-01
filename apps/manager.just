# The manager, in the host workspace. `just host ci` checks and tests it.

# Open the window
run:
    cargo run --release -p manager

# Show the live plot with made-up data and print the time per frame
plot:
    cargo run --release -p manager --example plot

# Run the command line in the current directory, see `just manager cli --help`
[no-cd]
[positional-arguments]
cli *args:
    cargo run --quiet --manifest-path '{{ source_directory() }}/../Cargo.toml' -p manager-cli -- "$@"

# Build the window and the command line
build:
    cargo build -p manager -p manager-cli
