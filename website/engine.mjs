export const POLICY_BOUNDS = Object.freeze({
  maxInstruments: 8,
  maxInstrumentId: 65535,
  maxQuantity: 4294967295,
  maxPrice: "18446744073709551615",
  maxNotional: "18446744073709551615",
  maxOrdersPerWindow: 65535,
  maxOrderIdCapacity: 16,
  maxRawFrameBytes: 65536,
  maxStallCycles: 10000,
});

const policyKeys = [
  "allowed_instruments", "max_quantity", "min_price", "max_price",
  "max_notional", "max_orders_per_window", "order_id_capacity",
];

function unsigned(value, name, max, min = 0) {
  if (typeof value !== "bigint" &&
      !(typeof value === "number" && Number.isSafeInteger(value)) &&
      !(typeof value === "string" && /^[0-9]+$/.test(value))) {
    throw new TypeError(`${name} must be an exact unsigned decimal integer`);
  }
  const integer = BigInt(value);
  if (integer < BigInt(min) || integer > BigInt(max)) {
    throw new RangeError(`${name} must be within ${min}–${max}`);
  }
  return integer;
}

export function normalizePolicy(policy) {
  if (!policy || typeof policy !== "object" ||
      Object.keys(policy).length !== policyKeys.length ||
      policyKeys.some((key) => !Object.hasOwn(policy, key))) {
    throw new TypeError("A policy must contain exactly the seven supported fields");
  }
  const bounds = POLICY_BOUNDS;
  const list = policy.allowed_instruments;
  if (!Array.isArray(list) || list.length < 1 || list.length > bounds.maxInstruments) {
    throw new RangeError(`allowed_instruments must contain 1–${bounds.maxInstruments} IDs`);
  }
  const instruments = Array.from(list, (value) =>
    Number(unsigned(value, "Instrument ID", bounds.maxInstrumentId, 1)));
  if (new Set(instruments).size !== instruments.length) {
    throw new RangeError("allowed_instruments must contain unique IDs");
  }
  const min = unsigned(policy.min_price, "min_price", bounds.maxPrice, 1);
  const max = unsigned(policy.max_price, "max_price", bounds.maxPrice, 1);
  if (min > max) throw new RangeError("min_price cannot exceed max_price");

  return {
    allowed_instruments: instruments,
    max_quantity: Number(unsigned(policy.max_quantity, "max_quantity", bounds.maxQuantity, 1)),
    min_price: String(min),
    max_price: String(max),
    max_notional: String(unsigned(policy.max_notional, "max_notional", bounds.maxNotional, 1)),
    max_orders_per_window: Number(unsigned(
      policy.max_orders_per_window, "max_orders_per_window", bounds.maxOrdersPerWindow, 1)),
    order_id_capacity: Number(unsigned(
      policy.order_id_capacity, "order_id_capacity", bounds.maxOrderIdCapacity, 1)),
  };
}

export function serializePolicy(policy) {
  const normalized = normalizePolicy(policy);
  const lines = policyKeys.map((key) => {
    const value = normalized[key];
    return `  "${key}": ${Array.isArray(value) ? `[${value.join(", ")}]` : value}`;
  });
  return `{\n${lines.join(",\n")}\n}\n`;
}

function parseHex(hex) {
  if (typeof hex !== "string") throw new TypeError("Enter frame bytes as hexadecimal text");
  const compact = hex.replace(/\s/g, "");
  if (!compact || compact.length % 2 || /[^a-fA-F0-9]/.test(compact)) {
    throw new TypeError("Enter a nonempty frame as two hexadecimal digits per byte");
  }
  if (compact.length / 2 > POLICY_BOUNDS.maxRawFrameBytes) {
    throw new RangeError(`Raw frames are limited to ${POLICY_BOUNDS.maxRawFrameBytes} input bytes`);
  }
  const bytes = new Uint8Array(compact.length / 2);
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] = Number.parseInt(compact.slice(2 * i, 2 * i + 2), 16);
  }
  return bytes;
}

function toHex(bytes) {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function formatFrame(wire, layout, epoch, sequence) {
  const bytes = new Uint8Array(layout.bytes);
  const view = new DataView(bytes.buffer);
  view.setUint32(wire.lengthOffset, layout.bytes);
  view.setUint16(wire.encodingOffset, wire.encoding);
  view.setUint16(wire.blockLengthOffset, layout.blockLength, true);
  view.setUint16(wire.templateIdOffset, layout.id, true);
  view.setUint16(wire.schemaIdOffset, wire.schemaId, true);
  view.setUint16(wire.versionOffset, wire.version, true);
  view.setUint32(layout.epochOffset, Number(unsigned(epoch, "Epoch", 0xffffffff)), true);
  view.setUint32(layout.sequenceOffset, Number(unsigned(sequence, "Sequence", 0xffffffff)), true);
  return { bytes, view };
}

export async function createEngine({
  policy,
  manifest,
  moduleUrl = new URL(typeof BOUNDARY_GATE_MODULE === "undefined" ? "./gate.mjs" : BOUNDARY_GATE_MODULE, import.meta.url),
  wasmBinary,
  crypto = globalThis.crypto,
} = {}) {
  if (!crypto?.subtle) throw new Error("Web Crypto requires HTTPS or a localhost server");
  const { default: createModule } = await import(moduleUrl);
  const wasm = await createModule({ wasmBinary, locateFile: (file) => {
    const url = new URL(file, moduleUrl);
    url.search = new URL(moduleUrl).search;
    return url.href;
  } });
  const describe = JSON.parse(wasm.UTF8ToString(wasm._gate_describe()));
  const { wire, bounds } = describe;
  if (Object.entries(bounds).some(([name, value]) => POLICY_BOUNDS[name] !== value)) {
    throw new Error("The RTL engine bounds do not match this workbench build");
  }
  if (manifest && (wire.schemaId !== manifest.schema_id || wire.version !== manifest.schema_version)) {
    throw new Error("The RTL engine schema does not match the generated manifest");
  }
  const hmacKey = await crypto.subtle.importKey(
    "raw", Uint8Array.from(wire.testKey), { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]);
  let activePolicy;
  let processing = false;

  function requireIdle() {
    if (processing) throw new Error("The RTL engine is processing a frame");
  }

  function getState() {
    const offset = wasm._gate_state() >>> 2;
    const [armed, epoch, expected, killed, rate_count, used_ids] =
      wasm.HEAPU32.subarray(offset, offset + 6);
    return { armed: Boolean(armed), epoch, expected, killed: Boolean(killed), rate_count, used_ids };
  }

  function applyPolicy(next) {
    requireIdle();
    const validated = normalizePolicy(next);
    const offset = wasm._gate_policy_instruments() >>> 1;
    wasm.HEAPU16.fill(0, offset, offset + bounds.maxInstruments);
    wasm.HEAPU16.set(validated.allowed_instruments, offset);
    wasm._gate_apply_policy(
      validated.max_quantity, BigInt(validated.min_price), BigInt(validated.max_price),
      BigInt(validated.max_notional), validated.max_orders_per_window, validated.order_id_capacity);
    activePolicy = validated;
    return getState();
  }

  function control(operation) {
    requireIdle();
    operation();
    return getState();
  }

  async function runFrame(build, { stallCycles = 0 } = {}) {
    requireIdle();
    const requestedStall = Number(unsigned(stallCycles, "Output stall cycles", bounds.maxStallCycles));
    processing = true;
    try {
      const bytes = await build();
      const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const setupCandidate = bytes.length === wire.setup.bytes &&
        view.getUint16(wire.templateIdOffset, true) === wire.setup.id;
      const authOk = setupCandidate && await crypto.subtle.verify(
        "HMAC", hmacKey, bytes.subarray(wire.setup.macOffset), bytes.subarray(0, wire.setup.macOffset));
      wasm.HEAPU8.set(bytes, wasm._gate_input());
      const result = wasm._gate_process(bytes.length, Number(authOk), requestedStall);
      if (!result) throw new Error("The RTL engine did not complete the frame handshake");
      const offset = result >>> 2;
      const [reasonCode, length, input, decision, stall, output, total] =
        wasm.HEAPU32.subarray(offset, offset + 7);
      const packetStart = wasm._gate_output();
      return {
        reason: wasm.UTF8ToString(wasm._gate_reason_name(reasonCode)),
        reasonCode,
        forwarded: length > 0,
        inputHex: toHex(bytes),
        forwardedHex: length ? toHex(wasm.HEAPU8.subarray(packetStart, packetStart + length)) : null,
        state: getState(),
        cycles: { input, decision, stall, output, total },
      };
    } finally {
      processing = false;
    }
  }

  applyPolicy(policy ?? describe.policy);
  return {
    getPolicy: () => ({ ...activePolicy, allowed_instruments: [...activePolicy.allowed_instruments] }),
    getState,
    applyPolicy,
    reset: () => control(wasm._gate_reset),
    kill: () => control(wasm._gate_kill),
    windowTick: () => control(wasm._gate_window_tick),
    processHex: (hex, options) => runFrame(() => parseHex(hex), options),
    setup: ({ epoch, validMac = true }, options) => runFrame(async () => {
      if (typeof validMac !== "boolean") throw new TypeError("validMac must be a boolean");
      const { bytes } = formatFrame(wire, wire.setup, epoch, 0);
      const tag = await crypto.subtle.sign("HMAC", hmacKey, bytes.subarray(0, wire.setup.macOffset));
      bytes.set(new Uint8Array(tag), wire.setup.macOffset);
      if (!validMac) bytes[wire.setup.macOffset] ^= 1;
      return bytes;
    }, options),
    newOrder: ({ epoch, sequence, orderId, instrument, side, quantity, price }, options) =>
      runFrame(() => {
        const layout = wire.newOrder;
        const { bytes, view } = formatFrame(wire, layout, epoch, sequence);
        const sideCode = side === "buy" ? wire.buy : side === "sell" ? wire.sell : side;
        view.setUint32(layout.orderIdOffset, Number(unsigned(orderId, "Order ID", 0xffffffff)), true);
        view.setUint16(layout.instrumentOffset, Number(unsigned(instrument, "Instrument", 0xffff)), true);
        view.setUint8(layout.sideOffset, Number(unsigned(sideCode, "Side", 0xff)));
        view.setUint32(layout.quantityOffset, Number(unsigned(quantity, "Quantity", 0xffffffff)), true);
        view.setBigUint64(layout.priceOffset, unsigned(price, "Price", POLICY_BOUNDS.maxPrice), true);
        return bytes;
      }, options),
    cancel: ({ epoch, sequence, orderId }, options) => runFrame(() => {
      const layout = wire.cancel;
      const { bytes, view } = formatFrame(wire, layout, epoch, sequence);
      view.setUint32(layout.orderIdOffset, Number(unsigned(orderId, "Order ID", 0xffffffff)), true);
      return bytes;
    }, options),
    heartbeat: ({ epoch, sequence }, options) =>
      runFrame(() => formatFrame(wire, wire.heartbeat, epoch, sequence).bytes, options),
  };
}
