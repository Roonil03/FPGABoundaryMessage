#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

prepare="read_verilog -formal -sv -Igenerated -Iformal rtl/boundary_gate.sv formal/boundary_gate_formal.sv;
    prep -top boundary_gate_formal;
    async2sync"

case "${1:-prove}" in
    prove)
        yosys -Q -q -p "$prepare;
            flatten;
            memory_map;
            opt;
            chformal -cover -remove;
            sat -verify -set-assumes -prove-asserts -seq 3 -tempinduct -maxsteps 8"
        printf '%s\n' 'Boundary gate assertions passed by temporal induction.'
        ;;
    cover)
        work=$(mktemp -d)
        trap 'rm -rf "$work"' EXIT HUP INT TERM
        yosys -Q -q -p "$prepare;
            dffunmap;
            write_smt2 -wires $work/gate.smt2"
        yosys-smtbmc -c -s "${SOLVER:-z3}" -t "${2:-128}" "$work/gate.smt2"
        ;;
    *)
        printf '%s\n' 'Usage: sh formal/check.sh [prove|cover [depth]]' >&2
        exit 2
        ;;
esac
