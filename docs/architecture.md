# Gate architecture

The receiver supplies one byte on each rising edge where `in_valid && in_ready`. It marks the final byte with `in_last` and holds data and sidebands stable until transfer. A trusted adapter must delimit frames independently of the length declared by the sender. A single 64-byte register stores the frame. An oversized packet saturates the byte counter and drains through its final beat. A packet without a final beat produces no decision. Reset abandons it.

The next clock edge validates the stored bytes and commits the session and risk decision. The gate pulses `decision_valid` for one cycle and supplies a reason and a forward flag. Setup and heartbeat are consumed locally. An admitted new or cancel also becomes visible at the output. Wire byte zero occupies bits 7 through 0. Only the first `out_length` bytes have meaning.

The output port transfers an entire frame on one rising edge with `out_valid && out_ready`. The buffer stays occupied until the receiver accepts the frame, kill revokes it, or reset clears it. There is no byte-serial packet prefix for the receiver to retract. The gate charges sequence, ID, and rate state at the validation edge. A later kill can suppress a packet that already has an admission decision. Count actual deliveries at the output handshake.

`kill` suppresses output immediately and latches on a clock edge. Hold it through that edge. Hard reset clears the latch and authentication. A trusted `rate_tick` starts a window even if input is idle or output is stalled. On a simultaneous tick and approval, the order counts as the first admission in the new window. Configure the tick interval in the surrounding simulator. Only accepted new orders count toward this limit.

The C++ reference handles complete frames and control commands. The software verifies setup HMAC before arming the session. In the RTL experiment an independent Python verifier generates the trusted `in_setup_auth_ok` sideband for the final beat of that same setup frame. The hardware receives the verdict and maintains its own session state.

## Verification

`simulate.py` checks generated files, builds the C++ reference and Icarus testbench, and feeds both the same frame bytes. The comparison covers the decision, armed state, sticky kill, epoch, next sequence, ID count, rate count, and exact bytes transferred. Directed cases also check expected answers independently of agreement between the implementations. Random sessions mix structured orders with invalid fields, mutated headers, replay, truncation, input bubbles, and output stalls.

The stream testbench also interrupts a stalled accepted frame with kill and with reset, and resets a partial input whose final beat never arrived. A zero-byte datagram has no representation on the byte-wide RTL interface. The reference can reject one directly.

Run `python3 -m unittest discover -s tests` for the directed rate-tick regression and corpus-construction checks. The rate-tick bench fills the previous window before pulsing `rate_tick` on a new order's validation edge, then independently pulses it while an admitted packet is stalled. It checks counts, byte and length stability, and exactly one subsequent transfer. It also exercises custom schema identifiers and constrained policies using isolated temporary builds. To probe a specific configuration, run `python3 tests/test_rate_tick.py --schema schema/order-entry.xml --policy policy/default.json`. A full-window validation probe requires ID capacity greater than the rate limit; admission probes report a skip if the policy permits no new orders.
