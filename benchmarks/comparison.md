# Input width comparison

## RTL simulation

**Zero reference mismatches across all 12 runs.** For each width and stall target, 1,304 of the same 10,000 synthetic frames were delivered. The replay compares each admission decision and reason, armed and killed flags, epoch, next sequence, remembered-order and rate counts, and every delivered byte. It uses seed `20261128` and frame-relative session and window controls. The byte baseline is the RTL from `17f495f`, before the wide interface was introduced. [Reproduction commands and corpus definition](simulation.md) · [Raw results](wide-simulation.txt)

| Downstream stall target | Blocked / eligible output edges | Original 8-bit cycles | Wide 8-bit cycles | 32-bit cycles | 64-bit cycles |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0% | 0 / 1,304 (0.000%) | 416,607 | 416,607 | 121,863 | 71,544 |
| 5% | 62 / 1,366 (4.539%) | 416,669 | 416,669 | 121,925 | 71,606 |
| 20% | 358 / 1,662 (21.540%) | 416,965 | 416,965 | 122,221 | 71,902 |

Workload cycles span the first random frame's input handshake through the final random frame's decision or delivery, inclusive. They include the corpus's input bubbles, control events and output stalls. Each eligible output attempt uses the same seeded draw for the same frame at every width. Widening the input changes which clock edge that attempt falls on. With no downstream stalls the 64-bit gate processes this mix in 17.2% of the cycles needed by the original byte gate.

The timing probe sends three consecutive 41-byte new orders to an authenticated session. An input beat and a delivered frame each count only on a rising edge with ready and valid asserted. Latency is the difference between the first input edge and the output edge for one order. Spacing is the difference between successive output edges. The simulated receiver is always ready for this probe.

| Input | Input transfers per order | First input to output (cycles) | Delivery spacing (cycles) |
| --- | ---: | ---: | ---: |
| Original 8-bit RTL | 41 | 42 | 43 |
| 8-bit wide interface | 41 | 42 | 43 |
| 32-bit | 11 | 12 | 13 |
| 64-bit | 6 | 7 | 8 |

The 64-bit gate meets the 12-cycle target with five cycles to spare. The 41st byte requires a sixth beat. One edge validates the buffered order and the following edge transfers it. The single frame buffer becomes available to the next order on the edge after delivery. A downstream stall holds the whole frame in that buffer and delays the next input.

## Synthesis and routed timing

Yosys mapped the standalone cores to a Lattice LFE5U-85F-6BG381C. For place-and-route, a common registered harness captures the complete output while exposing a narrower set of physical pins. The 8-bit baseline uses the original byte interface. The wider configurations expose their final-byte masks. nextpnr used seed 1 and a 10 ns clock constraint in all three runs.

| Input | Core LUT4 | Core FF | Core DSP | Routed harness combinational cells | Routed harness FF | Estimated Fmax (MHz) | Critical path (ns) | Setup slack (ns) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8-bit | 3,067 | 1,171 | 8 | 4,517 | 1,844 | 35.95 | 27.817 | −17.817 |
| 32-bit | 3,038 | 1,171 | 8 | 4,400 | 1,872 | 33.11 | 30.204 | −20.204 |
| 64-bit | 2,992 | 1,171 | 8 | 4,548 | 1,908 | 34.53 | 28.959 | −18.959 |

All three routes missed 100 MHz. Their critical paths pass through the quantity-by-price notional calculation. In the 64-bit design this path runs from frame slot 3 to slot 1, with 18.010 ns of routing in a 28.959 ns path. A wider ingress reduced the number of transfers while the gate still had to make its admission decision in a single validation cycle. The [synthesis flow](../synth/README.md) and [machine-readable results](../synth/results/summary.json) give the exact toolchain, constraints, mapped cells and timing endpoints. These are post-route estimates for one device and seed. Physical-board timing was not measured.

## Setup and transport

The C++ verifier measured a median **2.28 µs per setup** across nine batches on the [recorded host](README.md). The signed setup frame itself is 54 bytes and takes 54, 14 or 7 unstalled input beats. The RTL trusts the verdict sampled with its final beat. Setup is consumed locally. The order-latency probe starts after setup. Its clock counts exclude host cryptography and physical transport. All traffic used synthetic frames and a simulated receiver.
