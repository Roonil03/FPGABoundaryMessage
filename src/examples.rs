use serde_json::{json, Value};

use crate::profile::{Profile, KEY, MAX_FRAME_BYTES, SOFH_BYTES};
use crate::wire::{Order, Wire};

const NO_STATE: Value = Value::Null;

pub fn build(profile: &Profile) -> Value {
    let wire = Wire::new(profile);
    let policy = &profile.policy;
    let order = wire.default_order(1);
    let ready = frame(
        wire.setup(1),
        "SETUP_ACCEPTED",
        json!({"armed": true, "epoch": 1, "expected": 1}),
    );
    let bad_setup = |epoch, sequence| {
        let mut packet = wire.setup_with_sequence(epoch, sequence);
        *packet.last_mut().unwrap() ^= 1;
        packet
    };

    let mut cases = vec![
        case(
            "unarmed",
            vec![frame(
                wire.order(1, 1, order),
                "UNARMED",
                json!({"armed": false}),
            )],
        ),
        case(
            "authentication_and_setup_validation",
            vec![
                frame(
                    bad_setup(1, 1),
                    "SETUP_SEQ",
                    json!({"armed": false, "epoch": 0}),
                ),
                frame(
                    bad_setup(0, 0),
                    "EPOCH",
                    json!({"armed": false, "epoch": 0}),
                ),
                frame(bad_setup(1, 0), "AUTH", json!({"armed": false, "epoch": 0})),
                frame(wire.order(1, 1, order), "UNARMED", NO_STATE),
                ready.clone(),
                frame(
                    bad_setup(1, 0),
                    "EPOCH",
                    json!({"armed": true, "epoch": 1, "expected": 1}),
                ),
                frame(
                    bad_setup(2, 0),
                    "AUTH",
                    json!({"armed": false, "epoch": 1, "expected": 1}),
                ),
                frame(wire.heartbeat(1, 1), "UNARMED", NO_STATE),
                frame(
                    wire.setup(2),
                    "RECOVERED",
                    json!({"armed": true, "epoch": 2, "expected": 1}),
                ),
                frame(wire.heartbeat(2, 1), "OK", expected(2)),
            ],
        ),
    ];

    let heartbeat = wire.heartbeat(1, 1);
    let mut oversized = heartbeat.clone();
    let oversized_length = (MAX_FRAME_BYTES + 1) as u32;
    oversized.resize(oversized_length as usize, 0);
    oversized[..4].copy_from_slice(&oversized_length.to_be_bytes());
    let short_length = heartbeat.len() - 4;
    let short_block = replace(
        &heartbeat[..short_length],
        0,
        &(short_length as u32).to_be_bytes(),
    );
    cases.push(case(
        "malformed_frames_allow_retransmission",
        vec![
            ready.clone(),
            frame(
                heartbeat[..SOFH_BYTES + profile.header_bytes - 1].to_vec(),
                "FRAME_LENGTH",
                expected(1),
            ),
            frame(
                heartbeat[..heartbeat.len() - 1].to_vec(),
                "FRAME_LENGTH",
                expected(1),
            ),
            frame(oversized, "FRAME_LENGTH", expected(1)),
            frame(replace(&heartbeat, 4, &[0, 0]), "ENCODING", expected(1)),
            frame(
                replace(&heartbeat, SOFH_BYTES + 4, &(profile.id ^ 1).to_le_bytes()),
                "SCHEMA",
                expected(1),
            ),
            frame(
                replace(
                    &heartbeat,
                    SOFH_BYTES + 6,
                    &(profile.version ^ 1).to_le_bytes(),
                ),
                "SCHEMA",
                expected(1),
            ),
            // Template IDs are positive in every supported schema.
            frame(
                replace(&heartbeat, SOFH_BYTES + 2, &[0, 0]),
                "TEMPLATE",
                expected(1),
            ),
            frame(
                replace(&heartbeat, SOFH_BYTES, &[0, 0]),
                "BLOCK_LENGTH",
                expected(1),
            ),
            frame(short_block, "BLOCK_LENGTH", expected(1)),
            frame(heartbeat, "OK", expected(2)),
        ],
    ));

    cases.push(case(
        "sequence_and_recovery",
        vec![
            ready.clone(),
            frame(wire.heartbeat(1, 0), "STALE_SEQ", expected(1)),
            frame(
                wire.heartbeat(2, 1),
                "EPOCH",
                json!({"armed": true, "expected": 1}),
            ),
            frame(wire.heartbeat(1, 1), "OK", expected(2)),
            frame(wire.heartbeat(1, 1), "DUPLICATE_SEQ", expected(2)),
            frame(wire.heartbeat(1, 2), "OK", expected(3)),
            frame(wire.heartbeat(1, 1), "STALE_SEQ", expected(3)),
            frame(
                wire.heartbeat(1, 4),
                "GAP",
                json!({"armed": false, "epoch": 1, "expected": 3}),
            ),
            frame(wire.heartbeat(1, 3), "UNARMED", NO_STATE),
            frame(wire.setup(1), "EPOCH", json!({"armed": false})),
            frame(
                wire.setup(2),
                "RECOVERED",
                json!({"armed": true, "epoch": 2, "expected": 1}),
            ),
            frame(wire.heartbeat(2, 1), "OK", expected(2)),
        ],
    ));

    let mut invalid_orders = vec![
        (
            "FIELD",
            Order {
                order_id: 0,
                ..order
            },
        ),
        ("FIELD", Order { side: 0, ..order }),
        // Instrument IDs are positive in every supported policy.
        (
            "INSTRUMENT",
            Order {
                instrument: 0,
                ..order
            },
        ),
        (
            "QUANTITY",
            Order {
                quantity: 0,
                ..order
            },
        ),
        (
            "PRICE",
            Order {
                price: policy.min_price - 1,
                ..order
            },
        ),
    ];
    if let Some(quantity) = policy.max_quantity.checked_add(1) {
        invalid_orders.push(("QUANTITY", Order { quantity, ..order }));
    }
    if let Some(price) = policy.max_price.checked_add(1) {
        invalid_orders.push(("PRICE", Order { price, ..order }));
    }
    if policy.max_quantity >= 2 {
        invalid_orders.push((
            "OVERFLOW",
            Order {
                quantity: 2,
                price: u64::MAX,
                ..order
            },
        ));
    }
    let non_overflow_qty = u64::from(policy.max_quantity).min(u64::MAX / policy.max_price);
    if non_overflow_qty * policy.max_price > policy.max_notional {
        invalid_orders.push((
            "NOTIONAL",
            Order {
                quantity: non_overflow_qty as u32,
                price: policy.max_price,
                ..order
            },
        ));
    }
    let mut invalid = vec![ready.clone()];
    for (index, (reason, invalid_order)) in invalid_orders.into_iter().enumerate() {
        let sequence = 1 + index as u32;
        invalid.push(frame(
            wire.order(1, sequence, invalid_order),
            reason,
            json!({"expected": sequence + 1, "used_ids": 0, "rate_count": 0}),
        ));
    }
    let sequence = invalid.len() as u32;
    invalid.extend([
        frame(wire.cancel(1, sequence, 0), "FIELD", expected(sequence + 1)),
        frame(
            wire.cancel(1, sequence + 1, 1),
            "UNKNOWN_ID",
            expected(sequence + 2),
        ),
        frame(
            wire.heartbeat(1, sequence + 2),
            "OK",
            expected(sequence + 3),
        ),
    ]);
    cases.push(case("fields_and_limits_consume_sequence", invalid));

    cases.push(case(
        "kill_survives_recovery_and_clears_on_hard_reset",
        vec![
            ready.clone(),
            json!({"op": "kill"}),
            frame(
                wire.order(1, 1, order),
                "KILLED",
                json!({"armed": true, "killed": true, "expected": 2}),
            ),
            frame(wire.cancel(1, 2, 1), "KILLED", expected(3)),
            frame(wire.heartbeat(1, 3), "OK", expected(4)),
            frame(
                wire.setup(2),
                "RECOVERED",
                json!({"killed": true, "expected": 1}),
            ),
            frame(wire.order(2, 1, order), "KILLED", expected(2)),
            json!({"op": "reset"}),
            frame(
                wire.order(1, 1, order),
                "UNARMED",
                json!({"armed": false, "killed": false, "epoch": 0, "expected": 0}),
            ),
            ready.clone(),
        ],
    ));

    if policy.min_price <= policy.max_notional {
        cases.push(case(
            "orders_and_cancels_preserve_bytes_under_backpressure",
            vec![
                ready.clone(),
                forwarded(
                    wire.order(1, 1, Order { side: 2, ..order }),
                    9,
                    counts(1, 1),
                ),
                forwarded(wire.cancel(1, 2, 1), 5, counts(1, 1)),
                frame(wire.order(1, 3, order), "DUPLICATE_ID", counts(1, 1)),
                forwarded(wire.cancel(1, 4, 1), 0, counts(1, 1)),
                frame(wire.setup(2), "RECOVERED", counts(0, 0)),
                forwarded(wire.order(2, 1, order), 0, counts(1, 1)),
            ],
        ));

        // Cap the number of generated smoke tests for high configured limits.
        let limit = u32::from(policy.max_orders_per_window);
        let capacity = u32::from(policy.order_id_capacity);
        let numbered_order = |sequence, id| wire.order(1, sequence, wire.default_order(id));
        if limit < capacity && limit <= 64 {
            let mut steps = vec![ready.clone()];
            for sequence in 1..=limit {
                steps.push(forwarded(numbered_order(sequence, sequence), 0, NO_STATE));
            }
            steps.extend([
                frame(
                    numbered_order(limit + 1, limit + 1),
                    "RATE",
                    counts(limit, limit),
                ),
                json!({"op": "window_tick"}),
                forwarded(
                    numbered_order(limit + 2, limit + 1),
                    0,
                    counts(limit + 1, 1),
                ),
            ]);
            cases.push(case("rate_window", steps));
        }
        if capacity <= 64 {
            let mut steps = vec![ready];
            for sequence in 1..=capacity {
                if sequence > 1 && (sequence - 1) % limit == 0 {
                    steps.push(json!({"op": "window_tick"}));
                }
                steps.push(forwarded(numbered_order(sequence, sequence), 0, NO_STATE));
            }
            steps.extend([
                json!({"op": "window_tick"}),
                frame(
                    numbered_order(capacity + 1, capacity + 1),
                    "CAPACITY",
                    counts(capacity, 0),
                ),
                frame(
                    wire.order(1, capacity + 2, order),
                    "DUPLICATE_ID",
                    counts(capacity, 0),
                ),
                forwarded(wire.cancel(1, capacity + 3, 1), 0, counts(capacity, 0)),
            ]);
            cases.push(case("id_capacity_has_no_eviction", steps));
        }
    }

    json!({"test_key_hex": hex::encode(KEY), "cases": cases})
}

fn case(name: &str, steps: Vec<Value>) -> Value {
    json!({"name": name, "steps": steps})
}

fn frame(packet: Vec<u8>, reason: &str, state: Value) -> Value {
    frame_step(packet, reason, false, 0, state)
}

fn forwarded(packet: Vec<u8>, stall_cycles: u32, state: Value) -> Value {
    frame_step(packet, "OK", true, stall_cycles, state)
}

fn frame_step(
    packet: Vec<u8>,
    reason: &str,
    forwarded: bool,
    stall_cycles: u32,
    state: Value,
) -> Value {
    let mut step = json!({"op": "frame", "hex": hex::encode(packet), "reason": reason, "forwarded": forwarded});
    if stall_cycles != 0 {
        step["stall_cycles"] = json!(stall_cycles);
    }
    if !state.is_null() {
        step["expect_state"] = state;
    }
    step
}

fn expected(sequence: u32) -> Value {
    json!({"expected": sequence})
}

fn counts(used_ids: u32, rate_count: u32) -> Value {
    json!({"used_ids": used_ids, "rate_count": rate_count})
}

fn replace(packet: &[u8], offset: usize, bytes: &[u8]) -> Vec<u8> {
    let mut changed = packet.to_vec();
    changed[offset..offset + bytes.len()].copy_from_slice(bytes);
    changed
}
