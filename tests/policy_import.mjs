import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { normalizePolicy, serializePolicy } from "../website/engine.mjs";
import { MAX_POLICY_FILE_BYTES, parsePolicy, readPolicyFile } from "../website/policy-import.mjs";

const maximum = "18446744073709551615";
const policy = {
  allowed_instruments: [1, 65535],
  max_quantity: 4294967295,
  min_price: "9007199254740993",
  max_price: maximum,
  max_notional: maximum,
  max_orders_per_window: 65535,
  order_id_capacity: 16,
};
const document = serializePolicy(policy);

test("downloaded JSON round-trips exact unsigned 64-bit integers", async () => {
  assert.match(document, /"max_price": 18446744073709551615/);
  assert.match(document, /"min_price": 9007199254740993/);
  assert.deepEqual(parsePolicy(document), normalizePolicy(policy));
  assert.equal(serializePolicy(parsePolicy(document)), document);
  assert.deepEqual(await readPolicyFile(new Blob([document], { type: "application/json" })), policy);
});

test("repository policy imports through the same normalization", async () => {
  const text = await readFile(new URL("../policy/default.json", import.meta.url), "utf8");
  assert.deepEqual(parsePolicy(text), normalizePolicy(JSON.parse(text)));
});

test("JSON whitespace, key order, and escaped field names are accepted", () => {
  const reversed = Object.fromEntries(Object.entries(policy).reverse());
  const text = serializePolicy(reversed).replace('"max_price"', '"max_\\u0070rice"');
  assert.deepEqual(parsePolicy(`\t\r\n ${text} \r\n`), policy);
  const entries = document.trim().slice(1, -1).trim().split(",\n").reverse();
  assert.deepEqual(parsePolicy(`{${entries.join(",\n")}}`), policy);
});

test("duplicate decoded names, unknown names, and missing fields are rejected", () => {
  const prefix = document.slice(0, document.lastIndexOf("}"));
  assert.throws(() => parsePolicy(`${prefix}, "max_quantity": 1}`), /Duplicate policy field/);
  assert.throws(() => parsePolicy(`${prefix}, "max_\\u0071uantity": 1}`), /Duplicate policy field/);
  assert.throws(() => parsePolicy(`${prefix}, "unknown": 1}`), /exactly the seven/);
  assert.throws(() => parsePolicy(`${prefix}, "__proto__": 1}`), /exactly the seven/);
  assert.throws(() => parsePolicy(document.replace('"max_quantity": 4294967295,', "")), /exactly the seven/);
  assert.throws(() => parsePolicy(document.replace('"max_quantity"', '"other_quantity"')), /exactly the seven/);
});

test("the entire document and integer syntax are validated", () => {
  const malformed = ["", "{}", "[]", "null", document + "{}", document + " garbage",
    document.replace(/}\s*$/, ",}"), document.replace("[1, 65535]", "[1,]"),
    document.replace("[1, 65535]", "[1 65535]"), document.replace('"max_quantity"', '"max_\\qquantity"'),
    document.replace('"max_quantity"', '"max_\nquantity"')];
  for (const text of malformed) assert.throws(() => parsePolicy(text), undefined, text);
  for (const value of ["-1", "-0", "+1", "01", "1.0", "1e2", '"1"', "true", "null", "{}"]) {
    assert.throws(() => parsePolicy(document.replace('"max_quantity": 4294967295',
      `"max_quantity": ${value}`)), undefined, value);
  }
});

test("normalized ranges, allowlist rules, and price ordering remain enforced", () => {
  assert.throws(() => parsePolicy(document.replace(`"max_notional": ${maximum}`,
    '"max_notional": 18446744073709551616')), /max_notional/);
  assert.throws(() => parsePolicy(document.replace('"max_quantity": 4294967295',
    '"max_quantity": 4294967296')), /max_quantity/);
  assert.throws(() => parsePolicy(document.replace("[1, 65535]", "[1, 1]")), /unique/);
  assert.throws(() => parsePolicy(document.replace("[1, 65535]", "[0]")), /Instrument ID/);
  assert.throws(() => parsePolicy(document.replace("[1, 65535]", "[]")), /allowed_instruments/);
  assert.throws(() => parsePolicy(document.replace(`"max_price": ${maximum}`,
    '"max_price": 1')), /min_price/);
});

test("file reads and UTF-8 input remain bounded", async () => {
  let read = false;
  await assert.rejects(readPolicyFile({ size: MAX_POLICY_FILE_BYTES + 1, arrayBuffer() { read = true; } }),
    /16,384 bytes/);
  assert.equal(read, false);
  assert.throws(() => parsePolicy(" ".repeat(MAX_POLICY_FILE_BYTES + 1)), /16,384 bytes/);
  assert.throws(() => parsePolicy("é".repeat(MAX_POLICY_FILE_BYTES / 2 + 1)), /16,384 bytes/);
  assert.deepEqual(parsePolicy(document.padEnd(MAX_POLICY_FILE_BYTES, " ")), policy);
  await assert.rejects(readPolicyFile(new Blob([new Uint8Array([0xff])])), TypeError);
  await assert.rejects(readPolicyFile(new Blob([])), /16,384 bytes/);
});
