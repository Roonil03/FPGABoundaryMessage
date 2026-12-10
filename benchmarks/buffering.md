# 64-bit frame buffering

All 12 simulated workload runs matched the C++ reference on every decision, reason, public state update, and delivered frame in order. Each replay delivered 1,304 of 10,000 frames, including 1,167 new orders and 137 cancels.

## Workload cycles and latency

| Egress | RTL | Workload cycles | Input to output p50 / p99 | Output spacing p50 / p99 | Blocked / eligible edges |
| --- | --- | ---: | ---: | ---: | ---: |
| Ready | Original | 68,464 | 7 / 7 | 36 / 220 | 0 / 1,304 |
| Ready | Pipeline, 1 slot | 96,114 | 12 / 12 | 52 / 300 | 0 / 1,304 |
| Ready | Pipeline, 2 slots | 64,997 | 12 / 13 | 35 / 204 | 0 / 1,304 |
| Seeded 5% | Original | 68,526 | 7 / 8 | 36 / 220 | 62 / 1,366 |
| Seeded 5% | Pipeline, 1 slot | 96,176 | 12 / 13 | 52 / 300 | 62 / 1,366 |
| Seeded 5% | Pipeline, 2 slots | 65,052 | 12 / 13 | 35 / 204 | 62 / 1,366 |
| Seeded 20% | Original | 68,822 | 7 / 9 | 37 / 220 | 358 / 1,662 |
| Seeded 20% | Pipeline, 1 slot | 96,472 | 12 / 14 | 52 / 300 | 358 / 1,662 |
| Seeded 20% | Pipeline, 2 slots | 65,298 | 12 / 15 | 35 / 205 | 358 / 1,662 |
| 24-edge bursts | Original | 72,208 | 7 / 31 | 40 / 229 | 3,744 / 5,048 |
| 24-edge bursts | Pipeline, 1 slot | 99,858 | 12 / 36 | 56 / 314 | 3,744 / 5,048 |
| 24-edge bursts | Pipeline, 2 slots | 68,627 | 12 / 37 | 38 / 206 | 3,744 / 5,048 |

The two-slot pipeline completed the ready-high workload in 5.1% fewer cycles than the original and the burst workload in 5.0% fewer. Under the burst schedule it also took 31.3% fewer cycles than the one-slot pipeline.

Each row has 1,303 output spacing samples. The counts below group all successive delivery gaps, including those that span rejected frames or session controls.

| Egress | RTL | 1–8 cycles | 9–16 | 17–32 | 33–64 | >64 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Ready | Original | 146 | 183 | 258 | 320 | 396 |
| Ready | Pipeline, 1 slot | 29 | 152 | 267 | 304 | 551 |
| Ready | Pipeline, 2 slots | 148 | 176 | 298 | 320 | 361 |
| Seeded 5% | Original | 143 | 184 | 259 | 321 | 396 |
| Seeded 5% | Pipeline, 1 slot | 29 | 152 | 265 | 306 | 551 |
| Seeded 5% | Pipeline, 2 slots | 148 | 175 | 299 | 319 | 362 |
| Seeded 20% | Original | 117 | 204 | 264 | 322 | 396 |
| Seeded 20% | Pipeline, 1 slot | 28 | 152 | 263 | 309 | 551 |
| Seeded 20% | Pipeline, 2 slots | 142 | 179 | 299 | 320 | 363 |
| 24-edge bursts | Original | 130 | 161 | 243 | 356 | 413 |
| 24-edge bursts | Pipeline, 1 slot | 27 | 133 | 237 | 336 | 570 |
| 24-edge bursts | Pipeline, 2 slots | 135 | 154 | 275 | 356 | 383 |

## Frame-slot occupancy

| Egress | RTL | 0 occupied | 1 occupied | 2 occupied | Mean occupied | Max occupied | Receive during blocked output |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Ready | Original | 11,409 | 57,055 | 0 | 0.833 | 1 | 0 |
| Ready | Pipeline, 1 slot | 11,409 | 84,705 | 0 | 0.881 | 1 | 0 |
| Ready | Pipeline, 2 slots | 2,819 | 36,397 | 25,781 | 1.353 | 2 | 0 |
| Seeded 5% | Original | 11,409 | 57,117 | 0 | 0.834 | 1 | 0 |
| Seeded 5% | Pipeline, 1 slot | 11,409 | 84,767 | 0 | 0.881 | 1 | 0 |
| Seeded 5% | Pipeline, 2 slots | 2,819 | 36,395 | 25,838 | 1.354 | 2 | 7 |
| Seeded 20% | Original | 11,409 | 57,413 | 0 | 0.834 | 1 | 0 |
| Seeded 20% | Pipeline, 1 slot | 11,409 | 85,063 | 0 | 0.882 | 1 | 0 |
| Seeded 20% | Pipeline, 2 slots | 2,819 | 36,362 | 26,117 | 1.357 | 2 | 59 |
| 24-edge bursts | Original | 11,409 | 60,799 | 0 | 0.842 | 1 | 0 |
| 24-edge bursts | Pipeline, 1 slot | 11,409 | 88,449 | 0 | 0.886 | 1 | 0 |
| 24-edge bursts | Pipeline, 2 slots | 2,819 | 36,739 | 29,069 | 1.383 | 2 | 138 |

## Back-to-back 41-byte orders

The source continuously offers three orders after setup, with six input transfers per order. The second schedule holds the first order's output for 24 eligible edges, then keeps the receiver ready.

| RTL | Ready-high order latencies | Ready-high output gaps | Stalled-first order latencies | Stalled-first output gaps |
| --- | --- | --- | --- | --- |
| Original | 7, 7, 7 | 8, 8 | 31, 7, 7 | 8, 8 |
| Pipeline, 1 slot | 12, 12, 12 | 13, 13 | 36, 12, 12 | 13, 13 |
| Pipeline, 2 slots | 12, 13, 13 | 7, 7 | 36, 37, 13 | 7, 7 |

## Reproduction

- Use the default profile, corpus generator and C++17 reference at `d4e3f3b`. The generator seed is `20261128` and the 10,000-frame command stream SHA-256 is `d37f5b0d53c1b21abb93973a69b469481298eda695140e01266e492949c023f0`. Rebuilding the C++ reference reproduced the full historical benchmark result SHA-256 `c03e4eb9e9a2afbe8a6806b248e0e5d6816503492fa5b03db6809ca2aca4dede`, including the original directed cases. The replay used Icarus Verilog 12.0, GCC 13.3.0, and Python 3.12.
- Use `DATA_WIDTH=64` for all three variants. The original is the 64-bit core at `d4e3f3b` (RTL blob `b3c7463f2e48ffa3e6cab8df4f31f6ae09a7abfe`). The pipelined variants use `52e61cb` (RTL blob `8e825003c4a2c6b5281bf5ee81720666fd2a7093`) with `NOTIONAL_PIPELINE=1` and `FRAME_SLOTS=1` or `2`.
- Present the next beat or frame immediately, holding valid, data, final mask, last, and authentication through each input handshake. This replay omits the original benchmark's input bubbles. Apply session resets and window ticks after earlier frames drain and before admitting the next frame. The original per-frame stall draws supply the seeded 5% and 20% schedules. The burst schedule refuses the first 24 eligible output edges of every eighth input frame if that frame is admitted.
- Count workload cycles from the first workload input handshake through the last workload frame's decision or delivery, inclusive. Latency is the first-input to output handshake edge difference for a delivered frame. Spacing is the difference between successive output handshake edges. Percentiles use nearest rank. A first input handshake claims a slot. Rejection, delivery, or revocation releases it. Sample all owned slots immediately before each edge in the workload interval. The overlap column counts edges with an input handshake and `out_valid && !out_ready` on the same edge.
- Compare decision validity, reason and forward flag, armed and killed flags, epoch, next sequence, remembered count, window count, exact output length and bytes, and delivery order. Check output stability and zero padding. Directed runs cover the 109 stream frames from the historical directed suite, sixteen quantity/price boundary cases, and pending revocation. With both slots occupied, kill revoked the stalled output and the queued order observed sticky kill at commit. Reset revoked the output and discarded the queued frame without a decision. With the rate limit already reached, ticking during multiplication or on the decision edge admitted the next order and left the rate count at one. The corresponding no-tick control rejected it.
