# KiCad recipes shared by the ECUs. Imported by an ECU's justfile, which must
# set `ecu` to its directory name. Recipes run relative to that directory and
# cover every KiCad project found under ./hardware. `erc`, `drc` and `fab` take
# the directory of one board under ./hardware, such as `just bms erc master`.

generated := source_directory() / '../site/static/generated/hardware'
fab := source_directory() / '../fab'
placement := source_directory() / 'jlcpcb-placement.tsv'

# Run the electrical rules check on every schematic
erc board='**':
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob globstar
    board={{ quote(board) }}
    for pro in hardware/$board/*.kicad_pro; do
        sch="${pro%.kicad_pro}.kicad_sch"
        report="$(mktemp)"
        kicad-cli sch erc --severity-error --exit-code-violations -o "$report" "$sch" || { cat "$report"; exit 1; }
    done

# Run the design rules check on every board
drc board='**':
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob globstar
    board={{ quote(board) }}
    for pro in hardware/$board/*.kicad_pro; do
        pcb="${pro%.kicad_pro}.kicad_pcb"
        [ -f "$pcb" ] || continue
        report="$(mktemp)"
        kicad-cli pcb drc --schematic-parity --severity-error --exit-code-violations -o "$report" "$pcb" || { cat "$report"; exit 1; }
    done

# Export schematics (PDF and SVG) for the site
export:
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob globstar
    out="{{ generated }}/{{ ecu }}"
    rm -rf "$out"
    for pro in hardware/**/*.kicad_pro; do
        name="$(basename "$pro" .kicad_pro)"
        sch="${pro%.kicad_pro}.kicad_sch"
        mkdir -p "$out/$name"
        kicad-cli sch export pdf -o "$out/$name/schematic.pdf" "$sch"
        kicad-cli sch export svg --no-background-color --exclude-drawing-sheet -o "$out/$name" "$sch"
    done

# What CI runs for the hardware
ci-hardware: erc drc

# Build the files to order one board from JLCPCB into fab/<tag>/, named after its release tag
fab board='': (erc board) (drc board)
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob
    fail() { echo "error: $*" >&2; exit 1; }

    board={{ quote(board) }}
    projects=(hardware/$board/*.kicad_pro)
    [ ${#projects[@]} -eq 1 ] || fail "expected one KiCad project in {{ ecu }}/hardware/$board, found ${#projects[@]}"
    sch="${projects[0]%.kicad_pro}.kicad_sch"
    pcb="${projects[0]%.kicad_pro}.kicad_pcb"
    [ -f "$pcb" ] || fail "$pcb does not exist"

    # The title blocks hold the revision, and every sheet has its own.
    rev=''
    for file in "$pcb" "${sch%/*}"/*.kicad_sch; do
        found="$(sed -n '/^\t\t(rev "/{s/.*"\(.*\)".*/\1/p;q}' "$file")"
        [[ "$found" =~ ^[A-Z]$ ]] || fail "$file has revision '$found', expected one capital letter"
        [ "$found" = "${rev:=$found}" ] || fail "$file has revision $found, but $pcb has $rev"
    done

    # KiCad reports a difference between schematic and board as a warning,
    # which `drc` leaves out.
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    kicad-cli pcb drc --schematic-parity --severity-error --severity-warning -o "$tmp/drc.rpt" "$pcb" > /dev/null
    grep -qxF '** Found 0 Footprint errors **' "$tmp/drc.rpt" \
        || { sed -n '/Footprint errors/,/^$/p' "$tmp/drc.rpt" >&2; fail "the board differs from the schematic, update it in KiCad (F8)"; }

    # Parts marked "Do not populate" are not mounted by JLCPCB. Every other
    # part needs a part number and a position.
    kicad-cli sch export bom --exclude-dnp --fields 'Reference,JLCPCB' \
        --field-delimiter $'\t' --string-delimiter '' -o "$tmp/parts.tsv" "$sch" > /dev/null
    kicad-cli pcb export pos --exclude-dnp --format csv --units mm -o "$tmp/pos.csv" "$pcb" > /dev/null
    missing="$(tail -n +2 "$tmp/parts.tsv" | grep -vP '\tC[0-9]+$' || true)"
    [ -z "$missing" ] || fail $'no valid part number in the JLCPCB field:\n'"$missing"
    # Correct the parts whose footprint at JLCPCB differs from the one in
    # KiCad. The position file has Y up. The columns count from the end,
    # because a value can contain a comma.
    awk -F '\t' '
        FILENAME == ARGV[1] { if ($0 !~ /^#/) { rot[$1] = $2; x[$1] = $3; y[$1] = $4 }; next }
        FILENAME == ARGV[2] { part[$1] = $2; next }
        FNR == 1 { print "Designator,Val,Package,Mid X,Mid Y,Rotation,Layer"; next }
        {
            ref = $1; gsub(/"/, "", ref); p = part[ref]
            if (p in rot) {
                if ($NF != "top") { print "error: " ref " is on the bottom, where the correction of " p " is not tested" > "/dev/stderr"; exit 1 }
                a = $(NF-1) * atan2(0, -1) / 180
                $(NF-3) = sprintf("%.6f", $(NF-3) + x[p] * cos(a) + y[p] * sin(a))
                $(NF-2) = sprintf("%.6f", $(NF-2) + x[p] * sin(a) - y[p] * cos(a))
                $(NF-1) = sprintf("%.6f", ($(NF-1) + rot[p] + 360) % 360)
            }
            print
        }' {{ quote(placement) }} "$tmp/parts.tsv" FS=, OFS=, "$tmp/pos.csv" > "$tmp/placement.csv"

    tail -n +2 "$tmp/parts.tsv" | cut -f 1 | sort -u > "$tmp/bom.refs"
    tail -n +2 "$tmp/placement.csv" | cut -d , -f 1 | tr -d '"' | sort -u > "$tmp/pos.refs"
    [ -s "$tmp/bom.refs" ] || fail "the BOM is empty"
    diff --label BOM --label placement -U 0 "$tmp/bom.refs" "$tmp/pos.refs" >&2 \
        || fail "the BOM and the placement file list different parts"

    tag="{{ ecu }}${board:+-$board}-hw-rev$rev"
    out="{{ fab }}/$tag"
    rm -rf "$out"
    mkdir -p "$out" "$tmp/gerbers"
    kicad-cli pcb export gerbers --check-zones --subtract-soldermask \
        --layers '*.Cu,F.Paste,B.Paste,F.Silkscreen,B.Silkscreen,F.Mask,B.Mask,Edge.Cuts' \
        -o "$tmp/gerbers/" "$pcb" > /dev/null
    kicad-cli pcb export drill --excellon-separate-th -o "$tmp/gerbers/" "$pcb" > /dev/null
    zip -q -X -j "$out/$tag-gerbers.zip" "$tmp"/gerbers/*
    # The column names are the ones JLCPCB expects.
    kicad-cli sch export bom --exclude-dnp --ref-range-delimiter '' \
        --fields 'Value,Reference,Footprint,JLCPCB' --group-by 'Value,Footprint,JLCPCB' \
        --labels 'Comment,Designator,Footprint,JLCPCB Part #' -o "$out/$tag-bom.csv" "$sch" > /dev/null
    cp "$tmp/placement.csv" "$out/$tag-placement.csv"
    kicad-cli sch export pdf -o "$out/$tag-schematic.pdf" "$sch" > /dev/null
    echo "$(wc -l < "$tmp/bom.refs") parts to mount, files in fab/$tag:"
    ls "$out"
