import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { createEngine, POLICY_BOUNDS, serializePolicy } from "../website/engine.mjs";

const output = process.argv[2] ?? "build/website";
const options = {
  moduleUrl: pathToFileURL(resolve(output, "gate.mjs")),
  wasmBinary: await readFile(resolve(output, "gate.wasm")),
  crypto: webcrypto,
};
const { cases } = JSON.parse(await readFile(new URL("../generated/examples.json", import.meta.url), "utf8"));
const manifest = JSON.parse(await readFile(new URL("../generated/manifest.json", import.meta.url), "utf8"));
const engine = await createEngine({ ...options, manifest });
const empty = { armed: false, epoch: 0, expected: 0, killed: false, rate_count: 0, used_ids: 0 };
const controls = { reset: engine.reset, kill: engine.kill, window_tick: engine.windowTick };
let frames = 0;

for (const scenario of cases) {
  assert.deepEqual(engine.reset(), empty);
  for (const [index, step] of scenario.steps.entries()) {
    const label = `${scenario.name}, step ${index + 1}`;
    if (step.op !== "frame") {
      assert.equal(typeof controls[step.op], "function", label);
      controls[step.op]();
      continue;
    }
    const result = await engine.processHex(step.hex, { stallCycles: step.stall_cycles });
    assert.equal(result.reason, step.reason, label);
    assert.equal(result.forwarded, step.forwarded, label);
    assert.equal(result.forwardedHex, step.forwarded ? step.hex : null, label);
    for (const [field, expected] of Object.entries(step.expect_state ?? {})) {
      assert.equal(result.state[field], expected, `${label}, ${field}`);
    }
    const input = step.hex.length / 2;
    const stall = step.forwarded ? step.stall_cycles ?? 0 : 0;
    const transfer = Number(step.forwarded);
    assert.deepEqual(result.cycles, {
      input, decision: 1, stall, output: transfer, total: input + 1 + stall + transfer,
    }, `${label}, cycles`);
    frames++;
  }
}

engine.reset();
const validSetup = await engine.setup({ epoch: 1 });
assert.equal(validSetup.reason, "SETUP_ACCEPTED");
const canonicalSetup = cases[3].steps[0].hex;
assert.equal(validSetup.inputHex, canonicalSetup);
assert.equal((await engine.setup({ epoch: 2, validMac: false })).reason, "AUTH");
assert.equal(engine.getState().armed, false);
assert.equal((await engine.setup({ epoch: 2 })).reason, "RECOVERED");

const defaultPolicy = engine.getPolicy();
const exact = POLICY_BOUNDS.maxPrice;
const custom = {
  ...defaultPolicy, allowed_instruments: [65535], max_quantity: 2, max_price: exact,
  max_notional: exact, max_orders_per_window: 1, order_id_capacity: 1,
};
assert.throws(() => engine.applyPolicy({ ...custom, order_id_capacity: 17 }), /order_id_capacity/);
assert.throws(() => engine.applyPolicy({ ...custom, allowed_instruments: [2, 2] }), /unique/);
assert.throws(() => engine.applyPolicy({ ...custom, max_price: Number(exact) }), /exact/);
assert.deepEqual(engine.getPolicy(), defaultPolicy);
assert.equal(engine.getState().epoch, 2);
assert.match(serializePolicy(custom), /"max_price": 18446744073709551615/);
assert.deepEqual(engine.applyPolicy(custom), empty);
assert.equal(engine.getPolicy().max_price, exact);
assert.equal((await engine.setup({ epoch: 0x80000000 })).state.epoch, 0x80000000);

const baseline = {
  epoch: 0x80000000, orderId: 0xffffffff, instrument: 65535, side: "buy", quantity: 1, price: exact,
};
assert.equal((await engine.newOrder({ ...baseline, sequence: 1, instrument: 1 })).reason, "INSTRUMENT");
assert.equal((await engine.newOrder({ ...baseline, sequence: 2, quantity: 3 })).reason, "QUANTITY");
assert.equal((await engine.newOrder({ ...baseline, sequence: 3, quantity: 2 })).reason, "OVERFLOW");
const accepted = await engine.newOrder({ ...baseline, sequence: 4 }, { stallCycles: 7 });
assert.equal(accepted.reason, "OK");
assert.equal(accepted.forwardedHex, accepted.inputHex);
assert.equal(accepted.forwardedHex.slice(-16), "ffffffffffffffff");
assert.equal(accepted.cycles.total, 50);
assert.equal(accepted.state.rate_count, 1);
assert.equal(accepted.state.used_ids, 1);
assert.equal((await engine.newOrder({ ...baseline, sequence: 5, orderId: 1 })).reason, "RATE");
assert.equal(engine.windowTick().rate_count, 0);
assert.equal((await engine.newOrder({ ...baseline, sequence: 6, orderId: 1 })).reason, "CAPACITY");
assert.equal((await engine.cancel({ ...baseline, sequence: 7 })).forwarded, true);
assert.equal((await engine.heartbeat({ ...baseline, sequence: 8 })).forwarded, false);
assert.equal(engine.kill().killed, true);
assert.equal((await engine.newOrder({ ...baseline, sequence: 9 })).reason, "KILLED");

const tuned = {
  ...custom, min_price: "9007199254740993", max_price: "9007199254740995",
  max_notional: "9007199254740994",
};
assert.deepEqual(engine.applyPolicy(tuned), empty);
await engine.setup({ epoch: baseline.epoch });
assert.equal((await engine.newOrder({ ...baseline, sequence: 1, price: "9007199254740992" })).reason, "PRICE");
assert.equal((await engine.newOrder({ ...baseline, sequence: 2, price: "9007199254740995" })).reason, "NOTIONAL");
assert.equal((await engine.newOrder({ ...baseline, sequence: 3, price: "9007199254740994" })).forwarded, true);
await assert.rejects(engine.processHex("00z"), /hexadecimal/);
assert.equal((await engine.processHex("00 ".repeat(65))).reason, "FRAME_LENGTH");
assert.equal(engine.getState().expected, 4);

const fullAllowlist = [10, 20, 30, 40, 50, 60, 70, 65535];
engine.applyPolicy({ ...defaultPolicy, allowed_instruments: fullAllowlist });
await engine.setup({ epoch: 1 });
for (const [i, instrument] of fullAllowlist.entries()) {
  engine.windowTick();
  const result = await engine.newOrder({ ...baseline, epoch: 1, sequence: i + 1,
    orderId: i + 1, instrument, price: defaultPolicy.min_price });
  assert.equal(result.forwarded, true, `allowlist slot ${i + 1}`);
}

console.log(`RTL-derived WebAssembly matched ${frames} generated frames across ${cases.length} scenarios and passed configurable-policy checks.`);
