#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
output="${1:-$root/build/website}"
mkdir -p -- "$output"
output="$(cd -- "$output" && pwd)"

yosys="${YOSYS:-yosys}"
emxx="${EMXX:-em++}"
headers="${CXXRTL_INCLUDE_DIR:-$(yosys-config --datdir)/include}"
if [[ ! -f "$headers/backends/cxxrtl/cxxrtl.h" && ! -f "$headers/cxxrtl/cxxrtl.h" ]]; then
  echo "CXXRTL headers missing from $headers. Install yosys-dev or set CXXRTL_INCLUDE_DIR." >&2
  exit 1
fi
command -v "$emxx" >/dev/null || { echo "Install Emscripten (em++) or set EMXX." >&2; exit 1; }

scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
cd -- "$root"

policy_defs=(
  -DBOUNDARY_GATE_INSTRUMENT_SLOTS=8
  -DBOUNDARY_GATE_ID_STORAGE_CAPACITY=16
)
"$yosys" -Q -q -p "
  read_verilog -sv -Igenerated -DBOUNDARY_GATE_RUNTIME_POLICY ${policy_defs[*]} rtl/boundary_gate.sv
  prep -top boundary_gate
  write_cxxrtl \"$scratch/boundary_gate.cc\"
"

exports='["_gate_describe","_gate_reason_name","_gate_state","_gate_reset","_gate_kill","_gate_window_tick","_gate_policy_instruments","_gate_apply_policy","_gate_input","_gate_output","_gate_process"]'
"$emxx" -std=c++17 -O2 -fno-exceptions --no-entry \
  -I"$scratch" -I"$headers" -Igenerated "${policy_defs[@]}" \
  -s MODULARIZE=1 -s EXPORT_ES6=1 -s ENVIRONMENT=web,worker -s WASM_BIGINT=1 -s FILESYSTEM=0 \
  -s EXPORTED_FUNCTIONS="$exports" -s EXPORTED_RUNTIME_METHODS='["UTF8ToString"]' \
  website/engine-bridge.cpp -o "$scratch/gate.mjs"
cp -- "$scratch/gate.mjs" "$scratch/gate.wasm" "$output/"
