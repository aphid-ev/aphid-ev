# The manager, in the host workspace. `just host ci` checks and tests it.

# Open the window
run:
    cargo run --release -p manager

# Show the live plot with made-up data and print the time per frame
plot:
    cargo run --release -p manager --example plot

# Write pictures of every page with the simulated car to a directory
[no-cd]
screenshots directory:
    cargo run --quiet --manifest-path '{{ source_directory() }}/../Cargo.toml' -p manager --example screenshots -- '{{ directory }}'

# Run the command line in the current directory, see `just manager cli --help`
[no-cd]
[positional-arguments]
cli *args:
    cargo run --quiet --manifest-path '{{ source_directory() }}/../Cargo.toml' -p manager-cli -- "$@"

# Build the window and the command line
build:
    cargo build -p manager -p manager-cli

# The firmware that goes inside the manager. The display is missing, because it
# does not run behind the bootloader yet.
firmware := 'vcm-main vcm-supervisor bms'
package_directory := source_directory() / '../target/manager-package'

# The build of the manager fails when an image is missing or is not the one of
# its Cargo.toml. The programs are copied, because `just manager run` builds
# over them without firmware.
#
# Build the window and the command line with the firmware of the ECUs inside
package:
    #!/usr/bin/env bash
    set -euo pipefail
    cd '{{ source_directory() }}/..'
    {{ just_executable() }} vcm build
    {{ just_executable() }} bms build
    MANAGER_FIRMWARE='{{ firmware }}' cargo build --release -p manager -p manager-cli
    mkdir -p '{{ package_directory }}'
    for program in manager manager-cli; do
        # macOS does not start a signed program that was written over.
        rm -f '{{ package_directory }}'/"$program"
        cp "target/release/$program" '{{ package_directory }}/'
    done
    '{{ package_directory }}/manager-cli' firmware
    echo "The programs are in target/manager-package."
