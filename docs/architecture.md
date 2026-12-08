# Gate architecture

The transport transfers one beat on each rising edge where `in_valid && in_ready`. The original `boundary_gate` interface accepts one byte per beat. Instantiate `boundary_gate_wide` with `DATA_WIDTH` set to 8, 32, or 64 to accept 1, 4, or 8 bytes per beat. Bit `i` of `in_keep` marks byte lane `i`, which occupies bits `8*i+7` through `8*i` of `in_data`. The first wire byte goes in lane 0. Every beat before `in_last` requires all lanes. The final beat requires one or more consecutive valid lanes starting at lane 0. Unused lanes on the final beat may carry any data.

Hold `in_valid`, `in_data`, `in_keep`, `in_last`, and `in_setup_auth_ok` stable while waiting for a transfer. A trusted adapter must delimit frames independently of the length declared by the sender. The gate stores each accepted beat in one clock and buffers up to 64 bytes. A malformed mask or oversized frame drains through its final beat and produces a frame-length rejection. A packet without a final beat produces no decision. Reset abandons it.

The gate asserts `decision_valid` at the edge that commits each frame's session and risk decision, with a reason and a forward flag. Setup and heartbeat are consumed locally. An admitted new order or cancel also becomes visible at the output. Wire byte zero occupies bits 7 through 0. The gate zero-fills bytes above `out_length`.

The output port transfers an entire frame on one rising edge with `out_valid && out_ready`. An admitted frame holds its slot until the receiver accepts the frame, kill revokes it, or reset clears it. The gate charges sequence, ID, and rate state at the decision edge. A later kill can suppress a packet that already has an admission decision. Count actual deliveries at the output handshake.

`kill` suppresses output immediately and latches on a clock edge. Hold it through that edge. Hard reset clears the latch and authentication. A trusted `rate_tick` starts a window even if input is idle or output is stalled. On a simultaneous tick and approval, the order counts as the first admission in the new window. Configure the tick interval in the surrounding simulator. Only accepted new orders count toward this limit.

## Notional pipeline and frame slots

`boundary_gate_wide` defaults to `NOTIONAL_PIPELINE=0` and `FRAME_SLOTS=1`. This is also the mode used by `boundary_gate`, so the original byte interface commits on the first rising edge after the final input beat. `NOTIONAL_PIPELINE=1` enables the registered notional check. `FRAME_SLOTS` selects one or two full-size frame slots.

For a structurally valid new order at the head, the pipeline registers eight unsigned 16-by-16 partial products, four 48-bit rows, two 64-bit sums, the full 96-bit product, and the comparison results. The following edge commits. This is six rising edges after the final input transfer when the frame is already the head, or six edges after an older head retires if the frame was already complete. Setup, cancel, heartbeat, and structurally invalid frames commit on the first available head edge. Runtime policy inputs apply at commit, including the notional limit when runtime policy ports are enabled.

With one slot, ingress stalls while the head awaits its decision or output transfer. With two slots, the gate can receive a second frame while the head is being validated or while its output is stalled. A complete second frame waits for the head to retire before validation starts. When both slots hold complete frames, the input stalls until a slot is free. Decisions and output handshakes preserve arrival order, and a stalled output holds its bytes and length stable until transfer, kill, or reset.

While a new order is in the pipeline, rate ticks still reset the window and kill still latches. The commit edge applies the current session, remembered IDs, effective kill and rate window, including a tick on that edge. A queued frame therefore sees any session or ID changes committed by its predecessor. Reset discards partial, queued, validating, and stalled frames and clears session state. Kill leaves pending frames in order for their normal decision and revokes any output already awaiting transfer.

The C++ reference handles complete frames and control commands. It verifies each setup HMAC before arming the session. For the RTL simulation, Rust independently verifies the same frame and supplies the trusted `in_setup_auth_ok` signal on its final beat. The hardware receives the verdict and maintains its own session state.

## Verification

The local Rust runner checks generated files, builds the C++ reference and Icarus testbench, and feeds both the same frame bytes. The comparison covers the decision, armed state, sticky kill, epoch, next sequence, ID count, rate count, and exact bytes transferred. Directed cases also check expected answers independently of agreement between the implementations. Random sessions mix structured orders with invalid fields, mutated headers, replay, truncation, input bubbles, and output stalls. See [text-context.md](../text-context.md) for the local verification workflow.

The stream testbench also interrupts a stalled accepted frame with kill and with reset, and resets a partial input whose final beat never arrived. The transport can signal an empty final beat on `boundary_gate_wide` with a zero mask, which receives a frame-length rejection. A zero-byte datagram has no representation on the original `boundary_gate` interface.

The temporal-induction proof checks all three ingress widths. It assumes reset is asserted initially and the transport holds each stalled beat stable until transfer or reset. It treats the authentication verdict on the final beat as trusted and allows arbitrary keep masks on transferred beats. The assertions check that malformed masks prevent admission, that output bytes match the accepted input, and that a stalled output stays stable until transfer, kill, or reset. The bounded cover checks look for a new order, a cancel, a stalled output that resumes, and a stalled output that kill revokes.
