# ECP5 synthesis and routing comparison

The comparison uses the default checked-in profile on the Lattice LFE5U-85F, CABGA381 package, speed grade 6. The 8-bit case uses the legacy byte interface, which ties its keep bit high. The 32- and 64-bit cases use the parameterized core with explicit keep inputs. All three use the same checker and atomic 512-bit egress.

## Reproduce

On Ubuntu 24.04 amd64, install the measured tool versions and run the script from the checkout.

```sh
sudo apt-get update
sudo apt-get install yosys=0.33-5build2 nextpnr-ecp5=0.6-3build5 \
  nextpnr-ecp5-chipdb=0.6-3build5 jq=1.7.1-3build1
bash synth/measure_ecp5.sh
```

The script writes to `build/ecp5` by default. An optional argument selects a different output directory relative to the checkout. Each width produces logs, the bare core and harness Yosys netlists, the routed netlist, and the native nextpnr report. The three route jobs use one thread each, seed `1`, the `heap` placer, and `router1`. Each run uses the same 100 MHz target and the applicable members of the shared [package map](ecp5.lpf). The clock uses ball A9. The other sites use test-harness assignments from the [Project Trellis package database](https://github.com/YosysHQ/prjtrellis-db/blob/master/ECP5/LFE5U-85F/iodb.json).

## Measurement boundary

The [harness](placement_harness.sv) registers the ingress beat and all drive sidebands, including reset and downstream ready. A bank of registers captures the 512-bit payload, length, ready and valid signals, decision outputs, and gate state on a common edge. The read selector presents eight bits of the held snapshot at a time, beginning with payload byte zero. This keeps every egress data bit observable within the package pin limit. `capture` is driven high to sample and low to hold the snapshot while reading it out.

Bare-core Yosys counts and harness counts come from separate mappings. The harness mapping includes source and sink registers, read selection logic, and optimization across the instantiated DUT boundary. Packed utilization and routed timing describe the complete harness. The summary counts mapped source and sink flip-flops separately, including the 512 payload capture flip-flops. Subtracting the two synthesis mappings can include mapping changes in addition to wrapper overhead.

The timing result is for the routed rising-edge register-to-register paths. Setup slack is the 10 ns target period minus the sum of the reported critical-path delay entries. `--timing-allow-fail` retains a completed route and report when a design misses the clock target. The reports characterize one seed and the static policy. Board timing would also need board-specific I/O delay constraints and reset timing analysis. The registered source and snapshot interface are measurement fixtures.

## Evidence

All three designs completed routing and missed the 100 MHz target. In 8-, 32-, and 64-bit order, the achieved clocks were 35.95, 33.11, and 34.53 MHz, with setup slack of −17.817, −20.204, and −18.959 ns. Packed harness utilization was 4,517, 4,400, and 4,548 `TRELLIS_COMB` cells and 1,844, 1,872, and 1,908 `TRELLIS_FF` cells. Each used eight `MULT18X18D` cells. The standalone core mappings used 3,067, 3,038, and 2,992 `LUT4` cells and 1,171 flip-flops each.

The longest synchronous path in each run starts and ends at DUT frame-slot registers and passes through the notional arithmetic. Routing accounts for 17.348, 19.042, and 18.010 ns of the three paths. The mapped cell names, ports, and individual delays are in the reports below.

The [summary](results/summary.json) records normalized source hashes, tool versions, mapped cell counts, routed utilization, and exact synchronous critical-path endpoints and delay totals. The native nextpnr reports for [8-bit](results/nextpnr-8.json), [32-bit](results/nextpnr-32.json), and [64-bit](results/nextpnr-64.json) preserve the timing edges, routing coordinates, and utilization totals.
