# Simulator order-entry profile

This profile uses Simple Open Framing Header (SOFH) and a fixed-length subset of Simple Binary Encoding (SBE). All messages and authentication keys are synthetic. The profile defines its own session and order rules for simulation. [SOFH specification](https://github.com/FIXTradingCommunity/fix-simple-open-framing-header/blob/master/v1-1-RC1/sofh.md) · [SBE schema specification](https://github.com/FIXTradingCommunity/fix-simple-binary-encoding/blob/master/v1-0-STANDARD/doc/04MessageSchema.md)

## Wire format

Offsets start at byte zero of the frame. Every field is unsigned. SOFH fields are big-endian. SBE header and body integers are little-endian. Fields are packed without padding.

- Bytes 0–3 hold the total frame length, including SOFH. The receive limit is 64 bytes.
- Bytes 4–5 hold the SOFH encoding type `0xEB50` for little-endian SBE 1.0.
- Bytes 6–7 hold the SBE block length, equal to the exact template body size.
- Bytes 8–9 hold the template ID. Bytes 10–11 hold the schema ID `1`. Bytes 12–13 hold the schema version `1`.
- Bytes 14–17 hold the session epoch. Bytes 18–21 hold the sequence number.

The remaining fields depend on the template.

- **Setup**, ID `1`, body 40 bytes, frame 54 bytes. Bytes 22–53 hold the 32-byte HMAC-SHA-256 tag over bytes 0–21, including both headers, epoch, and sequence. Sequence is `0`.
- **NewOrder**, ID `2`, body 27 bytes, frame 41 bytes. Bytes 22–25 hold the nonzero client order ID. Bytes 26–27 hold the instrument ID. Byte 28 holds the side (`1` buy or `2` sell). Bytes 29–32 hold a positive whole-unit quantity. Bytes 33–40 hold the price in integer ticks.
- **Cancel**, ID `3`, body 12 bytes, frame 26 bytes. Bytes 22–25 hold the nonzero client order ID of a previously accepted NewOrder in this epoch.
- **Heartbeat**, ID `4`, body 8 bytes, frame 22 bytes. The epoch and sequence are its entire body.

Only the layout in [order-entry.xml](../schema/order-entry.xml) is supported. The generator accepts the fixed message header, named unsigned integer encodings, one fixed 32-byte tag, and the four required field lists. Other schema constructs, including nullable fields, optional fields, padding, repeating groups, variable-length data, version extensions, and additional templates, are rejected. The gate requires the generated schema ID, version, block length, and frame length exactly.

## Session and sequence

Hard reset clears the armed flag, epoch high-water mark, expected sequence, kill latch, rate counter, and ID set. The first valid setup must use a nonzero epoch and sequence `0`. The software reference verifies the tag with the synthetic test key `fpga-sim-test-key`. In RTL, a trusted external verifier supplies the authentication result for that exact frame. This result is part of the trusted simulator interface. The RTL implements the state transition without holding a key or computing HMAC.

A setup with sequence `0` and an epoch strictly greater than the high-water mark is eligible for verification. An eligible setup that fails verification disarms the gate and preserves the high-water mark and counters. Successful setup arms the gate at the new epoch, sets the expected sequence to `1`, and clears the ID set and rate counter. The first successful setup reports `SETUP_ACCEPTED`. A later successfully authenticated higher epoch reports `RECOVERED`. A setup with an invalid sequence or an epoch at or below the high-water mark leaves session state intact.

NewOrder, Cancel, and Heartbeat require the armed state and the current epoch. Sequence `0` is stale. A positive sequence one below the expected value is a duplicate. Smaller values are stale. A gap disarms the gate and preserves the high-water mark and counters. If the expected sequence is `0xffffffff`, receipt of that value reports `SEQ_EXHAUSTED` and disarms the gate, so the counter cannot wrap. A gap or sequence exhaustion requires a successful setup with a higher epoch or a hard reset. Duplicates and stale sequences leave the current session intact.

A structurally valid message for the current armed epoch with the expected nonterminal sequence consumes that sequence, including an order rejected by a required-field, kill, duplicate-ID, or policy check. A framing, encoding, schema, template, or block length rejection has no effect on sequence, rate, or ID state. A successful heartbeat consumes sequence and reports `OK`. Setup and heartbeat are control messages consumed inside the gate. Accepted NewOrder and Cancel frames are delivered unchanged.

## Pre-trade policy

[default.json](../policy/default.json) supplies compile-time values for the allowed instruments, quantity cap, inclusive price band, notional cap, per-window order count, and per-epoch ID capacity. Quantity times price yields notional in integer tick-units. The gate rejects products wider than 64 bits before checking the price band and maximum notional. The rate counter and ID set charge only admitted new orders and the gate checks their limits before insertion or increment.

The rate window begins at successful setup or a trusted window tick. The simulator sends each window tick independently of message input. The configured count applies to accepted new orders in each externally aligned window. A cancel requires a known ID and preserves that ID for the rest of the epoch. Repeated cancels of a known ID are permitted with fresh sequence numbers. IDs are kept until successful setup for a higher epoch or hard reset. An ID set at capacity rejects further new IDs without eviction.

The sticky kill input blocks both NewOrder and Cancel and suppresses a pending frame at the output before it can transfer. Setup and heartbeat can still update session state. A frame admitted before kill can already have charged rate and ID state. A hard reset clears the latch.

## Decision precedence

The first matching check supplies the reason. Numeric values are defined in the [generated C++ contract](../generated/profile.hpp) and [generated RTL constants](../generated/profile.svh).

1. Check the actual frame size against the 14-byte header minimum, the 64-byte receive limit, and the SOFH length (`FRAME_LENGTH`). Check the encoding (`ENCODING`), schema ID and version (`SCHEMA`), template ID (`TEMPLATE`), and the template's block length and body extent (`BLOCK_LENGTH`).
2. For Setup, check sequence (`SETUP_SEQ`), strictly increasing epoch (`EPOCH`), and authentication (`AUTH`). Report `SETUP_ACCEPTED` or `RECOVERED` on success.
3. For NewOrder, Cancel, and Heartbeat, check armed state (`UNARMED`), matching epoch (`EPOCH`), and sequence (`STALE_SEQ`, `DUPLICATE_SEQ`, `GAP`, or `SEQ_EXHAUSTED`).
4. After the sequence is consumed, finish Heartbeat with `OK`. For NewOrder and Cancel, check the kill latch (`KILLED`), then required fields (`FIELD`).
5. Resolve the client order ID (`DUPLICATE_ID` for NewOrder or `UNKNOWN_ID` for Cancel). A Cancel with a known ID returns `OK`.
6. For NewOrder, check instrument (`INSTRUMENT`), positive quantity within its cap (`QUANTITY`), representable notional (`OVERFLOW`), price band (`PRICE`), notional cap (`NOTIONAL`), order rate (`RATE`), and ID capacity (`CAPACITY`). A passing NewOrder returns `OK`.

## Regeneration

Run `python tools/generate_profile.py` after editing the schema or policy. Run `python tools/generate_profile.py --check` to verify the checked-in output. The [manifest](../generated/manifest.json) records SHA-256 hashes of the exact schema and policy input bytes and the generated outputs. The [examples](../generated/examples.json) include synthetic wire data, expected decisions, output stalls, and selected state checks. Each case starts after a hard reset.
