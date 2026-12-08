# FPGA order-entry boundary gate

Filter binary order-entry messages from a pipe, embed the C++ gate in an application, or synthesize the SystemVerilog core. A session starts closed. A signed setup establishes the epoch before orders and cancels can pass. The protocol and signing key are for research use.

## Use the workbench

[Open the FPGA workbench](https://roonil03.github.io/FPGABoundaryMessage/). Start a session, send an order, and inspect the decision, delivered bytes and clock cycles. Change the policy to see how the same order behaves with different limits. Applying a policy resets the gate and requires a new setup.

The static site clocks a WebAssembly build of the SystemVerilog design in your browser. You can download the source, export a policy for a native or synthesis build, and send exported records through the native filter. Physical deployment requires a board-specific clock, reset, transport and constraints. See [Browser engine](docs/browser-engine.md) and [Building the website](website/README.md).

For a prebuilt Linux container, run `docker pull ghcr.io/roonil03/fpgaboundarymessage:workbench`. Use its default filter with a binary stream, or choose the Rust CLI as the entry point to generate samples and run the verification tools. See [Container commands](docs/container.md).

## Run the packet filter

On Linux or WSL, install a C++17 compiler, CMake and the OpenSSL development headers. Build the filter and feed it a sample stream from the Rust CLI.

```sh
cmake -S model -B build/native -DCMAKE_BUILD_TYPE=Release
cmake --build build/native --target gate-filter
cargo run --quiet --locked -- sample | build/native/gate-filter --audit > accepted.sofh
```

With the default policy, the sample writes a signed setup, a new order and a cancel. The filter writes 67 bytes to `accepted.sofh`: the original 41-byte order followed by the 26-byte cancel. Diagnostics go to standard error. For the binary record format, policy builds and library API, see [Native integration](docs/native.md).

## Verify the hardware

Use Linux or Ubuntu under WSL with Rust and Cargo (tested with 1.91), a C++17 compiler, OpenSSL development headers, and Icarus Verilog. The Ubuntu packages for the C++ and RTL tools are `g++ libssl-dev iverilog`. Run the simulator from the repository root.

```sh
cargo run --locked -- simulate
```

On Ubuntu 24.04 with the versioned `cargo-1.91` package, run `export PATH="/usr/lib/rust-1.91/bin:$PATH"` once in the shell to use that toolchain.

Cargo downloads the locked Rust dependencies on the first build. The runner checks the generated files, builds both implementations in a temporary directory under `build/`, and compares their decisions, state, and delivered bytes on directed examples and seeded random sessions. On failure it prints the location of the simulation artifacts. To repeat a run offline with a different corpus, use `cargo run --locked --offline -- simulate --seed 17 --groups 100`.

Random frames and timing probes use the configured schema identifiers and policy limits. The timing sample contains up to three consecutive admitted orders, limited by the ID capacity and rate window. A policy that permits no new orders skips the admission-dependent timing and output-revocation probes and reports the reason. The partial-input reset probe still runs. To try another configuration, pass matching `--schema`, `--policy`, and `--out-dir` paths to the `generate` and `simulate` commands.

Run the tooling regression tests with `cargo test --locked`. For the RTL safety proof, install Yosys and run `cargo run --locked -- prove`. It checks complete-frame admission, authentication and risk prerequisites, absence of output under kill or reset, and byte preservation under backpressure. The proof assumes a trusted setup-verification result and the input ready/valid contract. The optional `cover --depth N` command asks Yosys for a witness for each of the four cover points within the specified cycle bound.

## Choose an input width

The original `boundary_gate` takes one byte per input handshake. `boundary_gate_wide` takes 1, 4, or 8 bytes when `DATA_WIDTH` is 8, 32, or 64. Put the first wire byte in the low lane and use `in_keep` to mark consecutive valid bytes in the final beat. The output transfers a complete admitted frame in one handshake. The [architecture](docs/architecture.md) defines the framing, stall, reset and kill behavior.

The [width comparison](benchmarks/comparison.md) reports cycles for a 41-byte order, delivery spacing, and results for a seeded 10,000-frame stream. It also compares logic use and post-route timing on the Lattice ECP5. The [simulation commands](benchmarks/simulation.md), [synthesis flow](synth/README.md) and [host setup measurements](benchmarks/README.md) reproduce each part independently.

## Files

| Subject | Source |
| --- | --- |
| Wire fields, reasons and session rules | [Simulator protocol](docs/protocol.md) |
| Stream handshakes, kill, validation and verification | [Architecture](docs/architecture.md) |
| Trusted inputs, replay after reset and availability limits | [Threat model](docs/threat-model.md) |
| Schema and risk limits | [SBE XML](schema/order-entry.xml), [policy](policy/default.json) |
| Source generation and input hashes | [Rust generator](src/profile.rs), [manifest](generated/manifest.json) |
| Reference model and hardware | [C++ gate](model/gate.cpp), [SystemVerilog gate](rtl/boundary_gate.sv) |
| Directed tests and formal properties | [Test vectors](generated/examples.json), [assertions](formal/boundary_gate_properties.svh) |

To change the policy, edit the JSON, run `cargo run --locked -- generate`, then rerun the simulation. Prices and notionals use integer ticks. The schema uses SOFH framing and a fixed subset of SBE. Session and risk rules belong to this simulator. [SOFH specification](https://fixtrading.org/sofh/) and [SBE specification](https://www.fixtrading.org/standards/simple-binary-encoding-sbe/).
