"""Build wire examples with explicit expected decisions for the simulator profile."""

import hashlib
import hmac
import struct


def build_examples(schema, policy, key, encoding):
    templates = {template.name: template for template in schema.templates}
    cases = []

    def payload(name, **fields):
        template = templates[name]
        frame = bytearray(template.frame_bytes)
        struct.pack_into(">IH", frame, 0, template.frame_bytes, encoding)
        struct.pack_into("<HHHH", frame, 6, template.block_length,
                         template.id, schema.id, schema.version)
        for field, value in fields.items():
            offset, width = template.fields[field]
            frame[offset:offset + width] = value.to_bytes(width, "little")
        return bytes(frame)

    def setup(epoch=1, sequence=0, *, bad_mac=False):
        frame = payload("Setup", epoch=epoch, sequence=sequence)
        offset, _ = templates["Setup"].fields["mac"]
        digest = hmac.new(key, frame[:offset], hashlib.sha256).digest()
        if bad_mac:
            digest = digest[:-1] + bytes([digest[-1] ^ 1])
        return frame[:offset] + digest

    def heartbeat(sequence, epoch=1):
        return payload("Heartbeat", epoch=epoch, sequence=sequence)

    def order(sequence, order_id=1, epoch=1, **override):
        fields = {
            "epoch": epoch,
            "sequence": sequence,
            "orderId": order_id,
            "instrument": policy["allowed_instruments"][0],
            "side": 1,
            "quantity": 1,
            "price": policy["min_price"],
        }
        fields.update(override)
        return payload("NewOrder", **fields)

    def cancel(sequence, order_id, epoch=1):
        return payload("Cancel", epoch=epoch, sequence=sequence, orderId=order_id)

    def frame(data, reason, *, forwarded=False, stall_cycles=0, **state):
        step = {"op": "frame", "hex": data.hex(), "reason": reason, "forwarded": forwarded}
        if stall_cycles:
            step["stall_cycles"] = stall_cycles
        if state:
            step["expect_state"] = state
        return step

    def case(name, *steps):
        cases.append({"name": name, "steps": steps})

    def replace(data, offset, field):
        return data[:offset] + field + data[offset + len(field):]

    ready = frame(setup(), "SETUP_ACCEPTED", armed=True, epoch=1, expected=1)
    case("unarmed", frame(order(1), "UNARMED", armed=False))
    case("authentication_and_setup_validation",
         frame(setup(sequence=1, bad_mac=True), "SETUP_SEQ", armed=False, epoch=0),
         frame(setup(epoch=0, bad_mac=True), "EPOCH", armed=False, epoch=0),
         frame(setup(bad_mac=True), "AUTH", armed=False, epoch=0),
         frame(order(1), "UNARMED"),
         ready,
         frame(setup(bad_mac=True), "EPOCH", armed=True, epoch=1, expected=1),
         frame(setup(epoch=2, bad_mac=True), "AUTH", armed=False, epoch=1, expected=1),
         frame(heartbeat(1), "UNARMED"),
         frame(setup(2), "RECOVERED", armed=True, epoch=2, expected=1),
         frame(heartbeat(1, epoch=2), "OK", expected=2))

    good_heartbeat = heartbeat(1)
    unknown_id = next(i for i in range(65536) if i not in {item.id for item in templates.values()})
    oversized = replace(good_heartbeat + bytes(65 - len(good_heartbeat)), 0, struct.pack(">I", 65))
    short_block = replace(good_heartbeat[:-4], 0, struct.pack(">I", len(good_heartbeat) - 4))
    case("malformed_frames_allow_retransmission", ready,
         frame(good_heartbeat[:13], "FRAME_LENGTH", expected=1),
         frame(good_heartbeat[:-1], "FRAME_LENGTH", expected=1),
         frame(oversized, "FRAME_LENGTH", expected=1),
         frame(replace(good_heartbeat, 4, b"\x00\x00"), "ENCODING", expected=1),
         frame(replace(good_heartbeat, 10, struct.pack("<H", schema.id ^ 1)), "SCHEMA", expected=1),
         frame(replace(good_heartbeat, 12, struct.pack("<H", schema.version ^ 1)), "SCHEMA", expected=1),
         frame(replace(good_heartbeat, 8, struct.pack("<H", unknown_id)), "TEMPLATE", expected=1),
         frame(replace(good_heartbeat, 6, b"\x00\x00"), "BLOCK_LENGTH", expected=1),
         frame(short_block, "BLOCK_LENGTH", expected=1),
         frame(good_heartbeat, "OK", expected=2))

    case("sequence_and_recovery", ready,
         frame(heartbeat(0), "STALE_SEQ", expected=1),
         frame(heartbeat(1, epoch=2), "EPOCH", armed=True, expected=1),
         frame(heartbeat(1), "OK", expected=2),
         frame(heartbeat(1), "DUPLICATE_SEQ", expected=2),
         frame(heartbeat(2), "OK", expected=3),
         frame(heartbeat(1), "STALE_SEQ", expected=3),
         frame(heartbeat(4), "GAP", armed=False, epoch=1, expected=3),
         frame(heartbeat(3), "UNARMED"),
         frame(setup(), "EPOCH", armed=False),
         frame(setup(2), "RECOVERED", armed=True, epoch=2, expected=1),
         frame(heartbeat(1, epoch=2), "OK", expected=2))

    denied = set(policy["allowed_instruments"])
    bad_instrument = next(i for i in range(65536) if i not in denied)
    invalid_orders = [
        ("FIELD", {"order_id": 0}),
        ("FIELD", {"side": 0}),
        ("INSTRUMENT", {"instrument": bad_instrument}),
        ("QUANTITY", {"quantity": 0}),
        ("PRICE", {"price": policy["min_price"] - 1}),
    ]
    if policy["max_quantity"] < 0xFFFFFFFF:
        invalid_orders.append(("QUANTITY", {"quantity": policy["max_quantity"] + 1}))
    if policy["max_price"] < 0xFFFFFFFFFFFFFFFF:
        invalid_orders.append(("PRICE", {"price": policy["max_price"] + 1}))
    if policy["max_quantity"] >= 2:
        invalid_orders.append(("OVERFLOW", {"quantity": 2, "price": 0xFFFFFFFFFFFFFFFF}))
    non_overflow_qty = min(policy["max_quantity"], 0xFFFFFFFFFFFFFFFF // policy["max_price"])
    if non_overflow_qty * policy["max_price"] > policy["max_notional"]:
        invalid_orders.append(("NOTIONAL", {"quantity": non_overflow_qty, "price": policy["max_price"]}))
    invalid = [frame(order(seq, **fields), reason, expected=seq + 1, used_ids=0, rate_count=0)
               for seq, (reason, fields) in enumerate(invalid_orders, start=1)]
    sequence = len(invalid) + 1
    case("fields_and_limits_consume_sequence", ready, *invalid,
         frame(cancel(sequence, 0), "FIELD", expected=sequence + 1),
         frame(cancel(sequence + 1, 1), "UNKNOWN_ID", expected=sequence + 2),
         frame(heartbeat(sequence + 2), "OK", expected=sequence + 3))

    case("kill_survives_recovery_and_clears_on_hard_reset", ready,
         {"op": "kill"},
         frame(order(1), "KILLED", armed=True, killed=True, expected=2),
         frame(cancel(2, 1), "KILLED", expected=3),
         frame(heartbeat(3), "OK", expected=4),
         frame(setup(2), "RECOVERED", killed=True, expected=1),
         frame(order(1, epoch=2), "KILLED", expected=2),
         {"op": "reset"},
         frame(order(1), "UNARMED", armed=False, killed=False, epoch=0, expected=0),
         ready)

    if policy["min_price"] <= policy["max_notional"]:
        case("orders_and_cancels_preserve_bytes_under_backpressure", ready,
             frame(order(1, side=2), "OK", forwarded=True, stall_cycles=9, used_ids=1, rate_count=1),
             frame(cancel(2, 1), "OK", forwarded=True, stall_cycles=5, used_ids=1, rate_count=1),
             frame(order(3), "DUPLICATE_ID", used_ids=1, rate_count=1),
             frame(cancel(4, 1), "OK", forwarded=True, used_ids=1, rate_count=1),
             frame(setup(2), "RECOVERED", used_ids=0, rate_count=0),
             frame(order(1, epoch=2), "OK", forwarded=True, used_ids=1, rate_count=1))

        # Keep the generated smoke corpus small even for much larger configured limits.
        limit = policy["max_orders_per_window"]
        capacity = policy["order_id_capacity"]
        if limit < capacity and limit <= 64:
            accepted = [frame(order(seq, seq), "OK", forwarded=True) for seq in range(1, limit + 1)]
            case("rate_window", ready, *accepted,
                 frame(order(limit + 1, limit + 1), "RATE", used_ids=limit, rate_count=limit),
                 {"op": "window_tick"},
                 frame(order(limit + 2, limit + 1), "OK", forwarded=True, used_ids=limit + 1, rate_count=1))
        if capacity <= 64:
            filled = []
            for seq in range(1, capacity + 1):
                if seq > 1 and (seq - 1) % limit == 0:
                    filled.append({"op": "window_tick"})
                filled.append(frame(order(seq, seq), "OK", forwarded=True))
            case("id_capacity_has_no_eviction", ready, *filled,
                 {"op": "window_tick"},
                 frame(order(capacity + 1, capacity + 1), "CAPACITY", used_ids=capacity, rate_count=0),
                 frame(order(capacity + 2), "DUPLICATE_ID", used_ids=capacity, rate_count=0),
                 frame(cancel(capacity + 3, 1), "OK", forwarded=True, used_ids=capacity, rate_count=0))

    return {"test_key_hex": key.hex(), "cases": cases}
