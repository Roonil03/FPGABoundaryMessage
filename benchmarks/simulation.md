# Wide RTL simulation

Run from the repository root with Rust, a C++17 compiler, OpenSSL development headers, and Icarus Verilog. The benchmark verifies the checked-in generated profile before building the C++ model and RTL.

```sh
mkdir -p build
git show 17f495f:rtl/boundary_gate.sv > build/original-byte.sv
cargo run --locked -- simulate --benchmark --seed 20261128 \
    --legacy-rtl build/original-byte.sv
```

The original byte RTL comes from the pre-width revision `17f495f` and has Git blob ID `92c05d0dbca536c31f6e621ee8594e94415ad58e`. Omitting `--legacy-rtl` compares the current byte wrapper alongside the direct 8-, 32-, and 64-bit interfaces. Plain `simulate` runs the existing byte-interface suite and retains `--groups` and `--seed`.

Each benchmark run compares the C++ decision reason, six observable state fields, and the exact downstream bytes against RTL. It covers generated directed examples, reset and kill while an admitted output is waiting, missing final beat, 65- and 129-byte oversize frames, dirty unused lanes, and malformed final and nonfinal masks. The direct 8-bit interface can represent a zero final mask. Where an interface cannot represent a malformed mask, the testbench replays the same short byte string used as the C++ transport-rejection oracle. The testbench verifies that a stalled packet stays stable and that bytes above the delivered length are zero. Empty datagrams are scored by the C++ model because there is no equivalent byte-stream transfer.

The separate seeded corpus contains exactly 10,000 synthetic frames and includes full session resets and window-control events. Every width and stall target uses identical frame bytes and control events. The corpus SHA-256 covers the random-session C++ commands (`FRAME` with lowercase hexadecimal, `RESET`, or `WINDOW`, with LF line endings). The reference SHA-256 covers the full C++ result stream, including directed cases and delivered bytes.

For each random frame, the harness assigns an independent RNG stream from the corpus seed XOR `0x6a09e667f3bcc909`. Successive draws decide whether the receiver refuses each eligible output attempt at the requested probability of 0%, 5%, or 20%, up to the first ready edge. The same frame index and output attempt see the same draw at every width. The testbench measures the number of `out_valid && !out_ready` rising edges, including consecutive refusals. The denominator is the number of those blocked edges plus successful output transfers from the 10,000-frame corpus. Directed stalls do not enter this rate.

Workload cycles count from the first random frame's first input transfer edge through the last random frame's decision or output transfer edge, inclusive. They include intervening session resets, rate-window ticks, backpressure, and the generator's input bubbles. For frames marked for bubbles, the same beat-index rule applies at each width.

The unstalled timing probe uses three consecutive valid 41-byte orders under the default policy. Latency spans the rising edge of the first `in_valid && in_ready` transfer to the rising edge of the whole-frame `out_valid && out_ready` transfer. Spacing spans successive output transfer edges. The source presents each following timing frame for the first edge after the preceding output transfer, and the testbench counts actual input handshakes. Results are reported in RTL clock cycles.

The [reference run](wide-simulation.txt) records observed counts, rates, and the timing samples. A failed run retains its generated inputs, C++ result stream, and available RTL trace outputs under `build/simulation-*`.
