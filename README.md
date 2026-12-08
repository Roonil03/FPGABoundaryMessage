# FPGA order-entry boundary gate

Filter binary order-entry messages from a pipe, embed the C++ gate in an application, or synthesize the SystemVerilog core. A session starts closed. A signed setup establishes the epoch before orders and cancels can pass. The protocol and signing key are for research use.

## Use the workbench

[Open the FPGA workbench](https://roonil03.github.io/FPGABoundaryMessage/). Start a session, send an order, and inspect the decision, delivered bytes and clock cycles. Change the policy to see how the same order behaves with different limits. Applying a policy resets the gate and requires a new setup.

The static site clocks a WebAssembly build of the SystemVerilog design in your browser. You can download the source, export a policy for a native or synthesis build, and send exported records through the native filter. Physical deployment requires a board-specific clock, reset, transport and constraints. See [Browser engine](docs/browser-engine.md) and [Building the website](website/README.md).

For a prebuilt Linux container, run `docker pull ghcr.io/roonil03/fpgaboundarymessage:workbench`. Use its default filter with a binary stream, or choose the Rust CLI as the entry point to generate a synthetic stream or compile a profile. See [Container commands](docs/container.md).

## Run the packet filter

On Linux or WSL, install a C++17 compiler, CMake and the OpenSSL development headers. Build the filter and feed it a sample stream from the Rust CLI.

```sh
cmake -S model -B build/native -DCMAKE_BUILD_TYPE=Release
cmake --build build/native --target gate-filter
cargo run --quiet --locked -- sample | build/native/gate-filter --audit > accepted.sofh
```

With the default policy, the sample writes a signed setup, a new order and a cancel. The filter writes 67 bytes to `accepted.sofh`: the original 41-byte order followed by the 26-byte cancel. Diagnostics go to standard error. For the binary record format, policy builds and library API, see [Native integration](docs/native.md).

## Generate a profile

Build the Rust CLI on Linux or WSL, then check or regenerate the constants from the public schema and policy. To keep a custom build separate, supply `--policy` and `--out-dir`.

```sh
cargo run --locked -- generate --check
cargo run --locked -- generate --policy my-policy.json --out-dir build/custom-profile
```

Use the [public frame contract and case-generation instructions](text-context.md) to exercise the gate with your own synthetic source and receiver. Private verification drivers, corpora and tool outputs stay in the local checkout.

## Choose an input width

The original `boundary_gate` takes one byte per input handshake. `boundary_gate_wide` takes 1, 4, or 8 bytes when `DATA_WIDTH` is 8, 32, or 64. Put the first wire byte in the low lane and use `in_keep` to mark consecutive valid bytes in the final beat. The output transfers a complete admitted frame in one handshake. The [architecture](docs/architecture.md) defines the framing, stall, reset and kill behavior.

The [width comparison](benchmarks/comparison.md) reports cycles for a 41-byte order, delivery spacing, and results for a seeded 10,000-frame stream. It also compares logic use and post-route timing on the Lattice ECP5.

## Files

| Subject | Source |
| --- | --- |
| Wire fields, reasons and session rules | [Simulator protocol](docs/protocol.md) |
| Stream handshakes, kill, validation and verification | [Architecture](docs/architecture.md) |
| Trusted inputs, replay after reset and availability limits | [Threat model](docs/threat-model.md) |
| Schema and risk limits | [SBE XML](schema/order-entry.xml), [policy](policy/default.json) |
| Source generation and input hashes | [Rust generator](src/profile.rs), [manifest](generated/manifest.json) |
| Reference model and hardware | [C++ gate](model/gate.cpp), [SystemVerilog gate](rtl/boundary_gate.sv) |
| Public verification interface and synthetic case generation | [Frame contract](text-context.md) |

To change the policy, edit the JSON, run `cargo run --locked -- generate`, then rebuild consumers with the generated headers. Prices and notionals use integer ticks. The schema uses SOFH framing and a fixed subset of SBE. Session and risk rules belong to this simulator. [SOFH specification](https://fixtrading.org/sofh/) and [SBE specification](https://www.fixtrading.org/standards/simple-binary-encoding-sbe/).
