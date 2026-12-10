# FPGA order-entry boundary gate

Filter binary order-entry messages from a pipe, embed the C++ gate in an application, or synthesize the SystemVerilog core. A session starts closed. A signed setup establishes the epoch before orders and cancels can pass. The protocol and signing key are for research use.

## Use the workbench

[Open the FPGA workbench](https://roonil03.github.io/FPGABoundaryMessage/). Start a session, send an order, and inspect the decision, delivered bytes and clock cycles. Change the policy to see how the same order behaves with different limits. Applying a policy resets the gate and requires a new setup.

The static site clocks a WebAssembly build of the SystemVerilog design in your browser. You can download the source, export a policy for a native or synthesis build, and send exported records through the native filter. Physical deployment requires a board-specific clock, reset, transport and constraints. See [Browser engine](docs/browser-engine.md) and [Building the website](website/README.md).

For the prebuilt Linux amd64 release, run `docker pull --platform linux/amd64 ghcr.io/roonil03/fpgaboundarymessage:V1.0.0`. Use its default filter with a binary stream, or choose the Rust CLI as the entry point to generate a synthetic stream or compile a profile. See [Container commands](docs/container.md).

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

The Rust generator and binary sample producer are the public successors to the Python simulation workflow. To build a synthetic source and receiver for independent verification, use the [frame contract](text-context.md).

The Python driver, bounded text CLI and regression fixtures are kept in a local verification checkout. The [verification notes](docs/architecture.md#verification) describe the checks for bounded input, concurrent simulation and rate-window timing.

## Choose an input width

The original `boundary_gate` takes one byte per input handshake. `boundary_gate_wide` takes 1, 4, or 8 bytes when `DATA_WIDTH` is 8, 32, or 64. Put the first wire byte in the low lane and use `in_keep` to mark consecutive valid bytes in the final beat. The output transfers a complete admitted frame in one handshake. The [architecture](docs/architecture.md) defines the framing, stall, reset and kill behavior.

The [width comparison](benchmarks/comparison.md) reports cycles for a 41-byte order, delivery spacing, and results for a seeded 10,000-frame stream. It also compares logic use and post-route timing on the Lattice ECP5.

## Choose a notional pipeline and frame count

For the pipelined 64-bit interface, instantiate `boundary_gate_wide #(.DATA_WIDTH(64), .NOTIONAL_PIPELINE(1), .FRAME_SLOTS(1))`. Select `FRAME_SLOTS(2)` to allow the next frame to enter while an older frame awaits validation or delivery. The default is the original single-slot, combinational design. The `boundary_gate` byte wrapper keeps its original ports and cycle behavior.

| 64-bit configuration | Worst / median routed MHz | Median setup slack at 100 MHz | First 41-byte order (cycles) | Ready-high delivery spacing (cycles) | Core LUT4 / FF / DSP |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 33.65 / 34.67 | −18.84 ns | 7 | 8 | 2,992 / 1,171 / 8 |
| Pipeline, one slot | 56.26 / 59.45 | −6.82 ns | 12 | 13 | 2,081 / 1,664 / 8 |
| Pipeline, two slots | 52.85 / 53.45 | −8.71 ns | 12 | 7 | 4,945 / 2,003 / 8 |

Across five placement seeds on the same ECP5, the single-slot pipeline improved median routed Fmax by **71.5%** over the original, exceeding the 25% target. Against a combinational control with matching storage and output padding, the gain was **58.9%**. At the respective median clocks, the estimated time to first delivery was approximately **202 ns** for both original and single-slot pipelined gates. All configurations missed the 100 MHz constraint. These times are derived from routing estimates. [Timing, slack and area report](benchmarks/pipeline-timing.md)

On the same 10,000-frame stream, the two-slot pipeline reduced ready-high workload time from 96,114 to 64,997 cycles relative to one pipelined slot. Under burst stalls, p99 input-to-delivery latency increased from 36 to 37 cycles while p99 spacing between deliveries fell from 314 to 206 cycles. Every decision and delivered byte matched the reference in order across the 12 runs. [Latency, occupancy and backpressure report](benchmarks/buffering.md)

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
