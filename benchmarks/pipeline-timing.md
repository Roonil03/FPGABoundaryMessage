# 64-bit ECP5 pipeline timing

## Method

The reference is the 64-bit single-slot core from `d4e3f3b`. The pipeline configurations use `52e61cb` with `DATA_WIDTH=64` and `NOTIONAL_PIPELINE=1`, with `FRAME_SLOTS=1` or `2`. The single-slot control uses the candidate's frame bank and output padding with `NOTIONAL_PIPELINE=0`. The control fixes the two guards for legacy storage and padding to false in a local copy of the candidate. The single-slot pipeline and this control share frame storage, zero padding, and interface logic. Selecting the arithmetic pipeline also adds result registers and a validation wait.

Every configuration uses the checked-in static profile, Lattice LFE5U-85F-6BG381C, a 100 MHz clock target on ball A9, the original fixed package pin assignments, and the same registered source and sink as the ingress-width timing comparison. The source registers sample the 64-bit beat and its sidebands. The sink captures the same 512-bit egress, length, handshake, decision, and gate state on a common edge and presents the snapshot eight bits at a time. The DUT parameters are the only changes to the harness.

Synthesis uses Yosys 0.33 (`2584903a060`, Ubuntu package `0.33-5build2`) and `synth_ecp5`. The separate bare-core and harness mappings use the same DUT parameters. Place and route uses nextpnr-ecp5 and the ECP5 chip database at version `0.6-3build5`. Each configuration uses seeds 1 through 5 with `--85k --package CABGA381 --speed 6 --freq 100 --threads 1 --placer heap --router router1 --timing-allow-fail`. The achieved clock is nextpnr's routed rising-edge register-to-register Fmax. Setup slack is 10 ns minus the reported synchronous critical-path delay. The seed-1 original report matched the prior ingress-width run byte for byte.

## Routed clock and setup slack

All twenty routes completed with negative setup slack at the 100 MHz target.

- **Original single slot.** Worst and median clocks were 33.654 and 34.670 MHz. Worst and median setup slack were −19.714 and −18.843 ns. Clocks in seed order were 34.532, 35.196, 34.790, 34.670, and 33.654 MHz.
- **Combinational single-slot control.** Worst and median clocks were 36.588 and 37.410 MHz. Worst and median setup slack were −17.331 and −16.731 ns. Clocks in seed order were 37.425, 37.410, 36.588, 38.891, and 37.266 MHz.
- **Pipelined single slot.** Worst and median clocks were 56.259 and 59.450 MHz. Worst and median setup slack were −7.775 and −6.821 ns. Clocks in seed order were 61.229, 57.753, 60.277, 59.450, and 56.259 MHz.
- **Pipelined double slot.** Worst and median clocks were 52.846 and 53.447 MHz. Worst and median setup slack were −8.923 and −8.710 ns. Clocks in seed order were 52.846, 53.807, 52.955, 53.847, and 53.447 MHz.

The single-slot pipeline improved worst and median Fmax by 67.17% and 71.47% over the original and by 53.76% and 58.91% over the combinational control. The control improved worst and median Fmax by 8.72% and 7.90% over the original. The original and the control had critical paths starting at frame storage. Every single-slot pipeline critical path started at the remembered order count and ended in rate bookkeeping, emit state, or the frame bank's byte count.

## Area

- **Original single slot.** The bare core mapped to 2,992 LUT4s and 1,171 flip-flops. The harness mapped to 3,172 LUT4s and 1,908 flip-flops and packed to 4,548 TRELLIS_COMB cells.
- **Combinational single-slot control.** The bare core mapped to 2,386 LUT4s and 987 flip-flops. The harness mapped to 2,545 LUT4s and 1,540 flip-flops and packed to 3,921 TRELLIS_COMB cells.
- **Pipelined single slot.** The bare core mapped to 2,081 LUT4s and 1,664 flip-flops. The harness mapped to 2,344 LUT4s and 2,217 flip-flops and packed to 3,800 TRELLIS_COMB cells.
- **Pipelined double slot.** The bare core mapped to 4,945 LUT4s and 2,003 flip-flops. The harness mapped to 5,116 LUT4s and 2,556 flip-flops and packed to 6,606 TRELLIS_COMB cells.

Each mapping used eight MULT18X18D blocks. The original maps 512 payload capture flip-flops. The pipeline configurations and the control map 328 because 184 bits above the largest forwarded frame are constant zero. The second pipelined slot adds 2,864 bare-core LUT4s, 339 bare-core and harness flip-flops, and 2,806 packed harness TRELLIS_COMB cells.

## Timing and throughput in cycles

The ready-high replay offered three consecutive accepted 41-byte NewOrder frames after authenticated setup, with each input frame taking six transfers. Latency counts rising edges from the first accepted ingress beat to the corresponding egress transfer. Output spacing counts edges between consecutive egress transfers. The time estimates use 1,000 times the replay cycle count divided by the worst or median routed clock in MHz.

- **Original single slot.** Latency was 7 cycles and spacing was 8 cycles. At the worst routed clock those are 208.0 ns and 237.7 ns. At the median clock they are 201.9 ns and 230.7 ns.
- **Pipelined single slot.** Latency was 12 cycles and spacing was 13 cycles. At the worst routed clock those are 213.3 ns and 231.1 ns. At the median clock they are 201.9 ns and 218.7 ns.
- **Pipelined double slot.** The first order took 12 cycles and the next two queued orders took 13 cycles each. Spacing was 7 cycles. At the worst routed clock those are 227.1 ns, 246.0 ns, and 132.5 ns. At the median clock they are 224.5 ns, 243.2 ns, and 131.0 ns.
