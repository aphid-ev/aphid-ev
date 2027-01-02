# Host workspace (root Cargo.toml): shared crates, the CAN/USB host library,
# the desktop app and build tools. Everything here builds for the desktop.

# Check formatting and lints
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings

# Run all host tests, including the shared no_std crates
test:
    cargo test --workspace

# Remove the host workspace's target directory
clean:
    cargo clean

# Check that the units and the manager have the same major version, or the same 0.minor below 1.0.0
versions:
    #!/usr/bin/env bash
    set -euo pipefail
    cd '{{ source_directory() }}'
    shared=''
    for unit in ecus/{vcm/firmware/main,vcm/firmware/supervisor,bms/firmware,display/firmware} apps/manager{,-core,-cli}; do
        # A unit without firmware yet.
        [ -f "$unit/Cargo.toml" ] || continue
        version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$unit/Cargo.toml" | head -n 1)"
        IFS=. read -r major minor _ <<< "$version"
        [ -n "$major" ] || { echo "error: no version in $unit/Cargo.toml" >&2; exit 1; }
        [ "$major" != 0 ] || major="0.$minor"
        : "${shared:=$major}"
        [ "$major" = "$shared" ] || { echo "error: $unit has version $version and the units before it $shared.x" >&2; exit 1; }
    done

# What CI runs for the host workspace
ci: versions check test
