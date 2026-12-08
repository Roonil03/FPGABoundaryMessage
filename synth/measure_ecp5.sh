#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
repo=$PWD
output=${1:-build/ecp5}
mkdir -p -- "$output/staging"
output=$(cd -- "$output" && pwd)

yosys_version=$(yosys -V)
nextpnr_version=$(nextpnr-ecp5 --version 2>&1)
jq_version=$(jq --version)

# Stable source names and newlines keep paths and provenance portable across checkouts.
sed 's/\r$//' rtl/boundary_gate.sv > "$output/staging/boundary_gate.sv"
sed 's/\r$//' generated/profile.svh > "$output/staging/profile.svh"
sed 's/\r$//' synth/placement_harness.sv > "$output/staging/placement_harness.sv"
sed 's/\r$//' synth/ecp5.lpf > "$output/staging/ecp5.lpf"

cd -- "$output/staging"
target_mhz=100
seed=1

measure() {
    local width=$1
    local core_top=boundary_gate_wide
    local core_param="chparam -set DATA_WIDTH $width $core_top;"
    if [[ $width == 8 ]]; then
        core_top=boundary_gate
        core_param=""
    fi

    printf 'Synthesizing %s-bit core and harness\n' "$width"
    yosys -ql "../yosys-core-$width.log" -p "read_verilog -sv -I. boundary_gate.sv;
        $core_param synth_ecp5 -top $core_top -json ../core-$width.json"
    yosys -ql "../yosys-harness-$width.log" -p "read_verilog -sv -I. boundary_gate.sv placement_harness.sv;
        chparam -set DATA_WIDTH $width placement_harness;
        synth_ecp5 -top placement_harness -json ../harness-$width.json"

    # The narrower harnesses use a prefix of the shared data/keep ball map.
    awk -F '[][]' -v width="$width" '
        /COMP "in_data\[/ && $2 >= width { next }
        /COMP "in_keep\[/ && $2 >= width/8 { next }
        { print }
    ' ecp5.lpf > "../pins-$width.lpf"

    printf 'Placing and routing %s-bit harness\n' "$width"
    nextpnr-ecp5 --85k --package CABGA381 --speed 6 --freq "$target_mhz" \
        --seed "$seed" --threads 1 --placer heap --router router1 --timing-allow-fail \
        --lpf "../pins-$width.lpf" --json "../harness-$width.json" \
        --write "../routed-$width.json" --report "../nextpnr-$width.json" \
        --log "../nextpnr-$width.log" -q

    jq -n --argjson width "$width" --arg core_top "$core_top" \
        --slurpfile core "../core-$width.json" --slurpfile harness "../harness-$width.json" \
        --slurpfile routed "../nextpnr-$width.json" \
        -f "$repo/synth/summarize_ecp5.jq" > "../summary-$width.json"
}

pids=()
for width in 8 32 64; do
    measure "$width" &
    pids+=("$!")
done
failed=0
for pid in "${pids[@]}"; do
    wait "$pid" || failed=1
done
if (( failed )); then
    exit 1
fi

sha256() {
    sha256sum "$1" | cut -d ' ' -f 1
}

jq -n --arg yosys "$yosys_version" --arg nextpnr "$nextpnr_version" --arg jq "$jq_version" \
    --arg rtl_sha256 "$(sha256 boundary_gate.sv)" --arg profile_sha256 "$(sha256 profile.svh)" \
    --arg harness_sha256 "$(sha256 placement_harness.sv)" --arg lpf_sha256 "$(sha256 ecp5.lpf)" \
    --argjson seed "$seed" --argjson target_mhz "$target_mhz" \
    --slurpfile w8 ../summary-8.json --slurpfile w32 ../summary-32.json --slurpfile w64 ../summary-64.json '
    {
        tools: {$yosys, $nextpnr, $jq},
        source_sha256: {rtl: $rtl_sha256, profile: $profile_sha256, harness: $harness_sha256, lpf: $lpf_sha256},
        setup: {device: "LFE5U-85F", package: "CABGA381", speed_grade: 6, $seed, $target_mhz,
                threads: 1, placer: "heap", router: "router1"},
        runs: [$w8[0], $w32[0], $w64[0]]
    }
' > ../summary.json
printf 'Timing, utilization, and raw reports are in %s\n' "$output"
