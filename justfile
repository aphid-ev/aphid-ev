# Aphid EV task runner.
#
# Recipes are the single entry point for local work and for CI: workflows only
# install tools, restore caches and call `just`. Each component is a module
# with its own justfile, so `just vcm build` works from the repository root
# and `just build` works from inside `ecus/vcm/`.

# Tool versions CI installs. Bump here to adopt a newer release.
aphid_version := 'v0.8.0'
wirebug_version := 'v0.4.0'
# The hoster release running on hoster.lhelge.se, for `hoster stack check`.
hoster_version := 'v0.16.0'
bin := env('HOME') / '.local/bin'

# Host workspace: shared crates, host library, desktop app, tools
mod host 'host.just'
# Manager: the programs that manage the ECUs over CAN
mod manager 'apps/manager.just'
# Documentation site (aphid)
mod site
# Vehicle wiring model (wirebug)
mod wiring
# CAN/USB interface
mod can-usb 'ecus/can-usb'
# Vehicle control module
mod vcm 'ecus/vcm'
# Battery management system
mod bms 'ecus/bms'
# Driver display
mod display 'ecus/display'
# Library shared by the ECU firmwares
mod common 'ecus/common'
# ECU bootloader
mod bootloader 'ecus/bootloader'

[private]
default:
    @just --list --list-submodules

# Export KiCad schematics for every board into site/static/generated/hardware
hardware-export: can-usb::export vcm::export bms::export display::export

# Generate every artifact the site embeds
artifacts: hardware-export wiring::render

# Generate all artifacts and build the site
docs: artifacts site::build

# Everything CI runs, across all components
ci: host::ci can-usb::ci vcm::ci bms::ci display::ci common::ci bootloader::ci wiring::check site::check-stack docs

# Remove the cargo target directory of every Rust workspace
clean: host::clean can-usb::clean vcm::clean bms::clean display::clean common::clean bootloader::clean

# Build the files to order a board from JLCPCB into fab/, by board (can-usb, bms-master) or release tag (can-usb-hw-revA)
fab board:
    #!/usr/bin/env bash
    set -euo pipefail
    board={{ quote(board) }}
    name="${board%-hw-rev*}"
    # A unit with several boards has a directory for each under hardware/.
    unit="$name" dir=''
    [ -d "ecus/$unit" ] || unit="${name%-*}" dir="${name##*-}"
    [ -d "ecus/$unit/hardware/$dir" ] || { echo "error: no board '$name' under ecus/" >&2; exit 1; }
    # A tag names the revision, which has to be the one in the title blocks.
    # Files from an earlier run must not pass for it.
    [ "$board" = "$name" ] || rm -rf "fab/$board"
    {{ just_executable() }} "$unit" fab "$dir"
    [ "$board" = "$name" ] || [ -d "fab/$board" ] || { echo "error: the board does not have the revision of $board" >&2; exit 1; }

# Release notes of a component: its tag on this commit, or else the changes since its last tag (vcm, vcm-hw, bms, bms-master-hw, bms-slave-hw, display, display-hw, can-usb, can-usb-hw, bootloader, manager)
changelog component:
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ component }}" in
        vcm | bms | display | can-usb)
            paths=("ecus/{{ component }}/firmware/**" "ecus/common/**" "crates/**")
            tags='^{{ component }}-fw-v[0-9]' ;;
        vcm-hw | display-hw | can-usb-hw)
            unit="{{ trim_end_match(component, '-hw') }}"
            paths=("ecus/$unit/hardware/**")
            tags="^$unit-hw-rev" ;;
        bms-master-hw | bms-slave-hw)
            board="{{ trim_end_match(component, '-hw') }}"
            paths=("ecus/bms/hardware/${board#bms-}/**")
            tags="^$board-hw-rev" ;;
        bootloader)
            paths=("ecus/bootloader/**" "crates/**")
            tags='^bootloader-fw-v[0-9]' ;;
        manager)
            paths=("apps/**" "ecus/can-usb/host/**" "crates/**")
            tags='^manager-v[0-9]' ;;
        *)
            echo "unknown component '{{ component }}'" >&2
            exit 1 ;;
    esac
    args=()
    for path in "${paths[@]}"; do args+=(--include-path "$path"); done
    range=--unreleased
    if git tag --points-at HEAD | grep -q "$tags"; then range=--latest; fi
    git cliff "$range" --tag-pattern "$tags" "${args[@]}"

# aphid-server image tag for the site: the aphid release that builds it
aphid-server-version:
    @echo "{{ trim_start_match(aphid_version, 'v') }}"

# Install the pinned aphid release (Linux x86_64)
install-aphid:
    mkdir -p {{ bin }}
    curl -fsSL https://github.com/LHelge/aphid/releases/download/{{ aphid_version }}/aphid-{{ aphid_version }}-x86_64-unknown-linux-gnu.tar.gz | tar xz -C {{ bin }} aphid
    {{ bin }}/aphid --version

# Install the pinned wirebug release (Linux x86_64)
install-wirebug:
    mkdir -p {{ bin }}
    curl -fsSL -o {{ bin }}/wirebug https://github.com/LHelge/wirebug/releases/download/{{ wirebug_version }}/wirebug-linux-x86_64
    chmod +x {{ bin }}/wirebug
    {{ bin }}/wirebug --version

# Install the pinned hoster release (Linux x86_64), checked against its SHA256SUMS
install-hoster:
    #!/usr/bin/env bash
    set -euo pipefail
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    url=https://github.com/LHelge/hoster/releases/download/{{ hoster_version }}
    curl -fsSL -o "$tmp/hoster-x86_64-unknown-linux-musl" "$url/hoster-x86_64-unknown-linux-musl"
    curl -fsSL -o "$tmp/SHA256SUMS" "$url/SHA256SUMS"
    (cd "$tmp" && sha256sum --check --ignore-missing --quiet SHA256SUMS)
    mkdir -p {{ bin }}
    install -m 755 "$tmp/hoster-x86_64-unknown-linux-musl" {{ bin }}/hoster
    {{ bin }}/hoster --version
