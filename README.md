# FPGA order-entry boundary gate

This simulation accepts synthetic order-entry messages, checks each complete frame in SystemVerilog, and compares its decision and output bytes with a C++ reference. A new session starts closed. Only new orders and cancels that pass validation can reach the simulated receiver.

## Run

Use Linux or Ubuntu under WSL with Python 3.10+, a C++17 compiler, OpenSSL development headers, and Icarus Verilog. The packages on Ubuntu are `python3 g++ libssl-dev iverilog`. From the repository root, run:

```sh
python3 simulate.py
```

The command checks the generated files, builds both implementations in `build/`, runs the directed examples and seeded random sessions, then checks their decisions, state, and output bytes. To change the random corpus, run `python3 simulate.py --seed 17 --groups 100`. No hardware or network connection is needed for a run.

Run `python3 -m unittest discover -s tests -v` with the same toolchain for the Python and reference CLI regressions. The CLI reads newline-delimited `FRAME <hex>` (or `FRAME -` for an empty frame), `RESET`, `KILL`, and `WINDOW` commands with bounded input memory. Well-formed oversized frames return `FRAME_LENGTH` without changing the session, so the next command can proceed. Malformed hex or extra tokens report an invalid command and exit with status 2. The CLI memory regressions use POSIX address-space limits and skip those checks on other platforms.

Random frames and timing probes use the configured schema identifiers and policy limits. The timing sample contains up to three consecutive admitted orders, limited by the ID capacity and rate window. A policy that permits no new orders skips the admission-dependent timing and output-revocation probes and reports the reason. The partial-input reset probe still runs. If generating from other input paths, pass the same `--schema` and `--policy` paths to both the generator and `simulate.py`.

For the RTL safety proof, install Yosys and run `sh formal/check.sh`. It checks complete-frame admission, authentication and risk prerequisites, absence of output under kill or reset, and byte preservation under backpressure. The proof assumes a trusted setup-verification result and the input ready/valid contract.

## Simulated performance

With the default policy, one input byte per clock, no stalls, and three consecutive 41-byte new orders after setup, Icarus measured **42 cycles from the first input handshake to the output handshake**. Successive deliveries were **43 cycles apart**, or 41/43 input payload bytes per cycle including headers. Each output handshake transfers one whole frame. The benchmark excludes setup verification and assumes the three orders fit the rate window. No FPGA clock or board timing has been measured.

## Files

| Subject | Source |
| --- | --- |
| Wire fields, reasons and session rules | [Simulator protocol](docs/protocol.md) |
| Stream handshakes, kill, validation and verification | [Architecture](docs/architecture.md) |
| Trusted inputs, replay after reset and availability limits | [Threat model](docs/threat-model.md) |
| Schema and risk limits | [SBE XML](schema/order-entry.xml), [policy](policy/default.json) |
| Source generation and input hashes | [Generator](tools/generate_profile.py), [manifest](generated/manifest.json) |
| Reference model and hardware | [C++ gate](model/gate.cpp), [SystemVerilog gate](rtl/boundary_gate.sv) |
| Directed tests and formal properties | [Test vectors](generated/examples.json), [assertions](formal/boundary_gate_properties.svh) |

To change the policy, edit the JSON, run `python3 tools/generate_profile.py`, then rerun the simulation. Prices and notionals use integer ticks. The schema uses SOFH framing and a fixed subset of SBE. Session and risk rules belong to this simulator. [SOFH specification](https://fixtrading.org/sofh/) and [SBE specification](https://www.fixtrading.org/standards/simple-binary-encoding-sbe/).
