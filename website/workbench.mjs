import { readPolicyFile } from "./policy-import.mjs";

const $ = (id) => document.getElementById(id);
const display = (id, value) => { $(id).textContent = value; };
const numberFormat = new Intl.NumberFormat("en-US");
const formatCount = (n) => numberFormat.format(n);
const MAX_UINT32 = 4294967295;
const HISTORY_LIMIT = 32;
const STREAM_LIMIT = 64;
const NATIVE_FRAME_LIMIT = 64;
const messageForm = $("message-form");
const sessionForm = $("session-form");
const policyForm = $("policy-form");
const engineControls = Array.from(document.querySelectorAll("[data-engine-control]"));
const numericPolicyFields = ["max_quantity", "min_price", "max_price", "max_notional", "max_orders_per_window", "order_id_capacity"];
const typeLabels = { setup: "Setup", newOrder: "New order", cancel: "Cancel", heartbeat: "Heartbeat", raw: "Raw frame" };
const stageNames = ["ingress", "session", "risk", "egress"];
const initialStageDetails = ["SOFH + SBE", "Epoch + sequence", "Pre-trade checks", "Receiver output"];

const reasons = {
  FRAME_LENGTH: [0, "The received length and the SOFH length must match and fit the gate’s frame buffer."],
  ENCODING: [0, "The frame uses an unsupported encoding type."],
  SCHEMA: [0, "The schema ID or version differs from the generated profile."],
  TEMPLATE: [0, "The template ID is outside the generated profile."],
  BLOCK_LENGTH: [0, "The template body has an unexpected length."],
  SETUP_SEQ: [1, "Setup requires sequence 0."],
  EPOCH: [1, "Setup needs a higher epoch. Other frames must match the active epoch."],
  AUTH: [1, "The setup authentication tag failed verification and the gate disarmed."],
  UNARMED: [1, "Open an authenticated session before sending this frame."],
  STALE_SEQ: [1, "The sequence is older than the next expected sequence."],
  DUPLICATE_SEQ: [1, "This sequence was already consumed."],
  GAP: [1, "The frame skipped a sequence and the gate disarmed."],
  SEQ_EXHAUSTED: [1, "The sequence reached its limit and the gate disarmed."],
  KILLED: [2, "The kill latch blocks order and cancel traffic until hard reset."],
  FIELD: [2, "At least one required field has an invalid value."],
  DUPLICATE_ID: [2, "The order ID was already accepted in this epoch."],
  UNKNOWN_ID: [2, "The cancel does not reference an accepted order ID in this epoch."],
  INSTRUMENT: [2, "The instrument is outside the active allowlist."],
  QUANTITY: [2, "The quantity is outside the positive range allowed by the active policy."],
  OVERFLOW: [2, "Quantity × price exceeds the 64-bit notional width."],
  PRICE: [2, "The price is outside the active price band."],
  NOTIONAL: [2, "Quantity × price exceeds the active notional cap."],
  RATE: [2, "The active window has reached its order limit."],
  CAPACITY: [2, "The gate has reached its remembered order ID capacity for this epoch."],
  SETUP_ACCEPTED: [1, "The authenticated setup armed the gate."],
  RECOVERED: [1, "The authenticated higher epoch replaced the previous session."],
};

let engine;
let serializePolicy;
let bounds;
let currentState;
let activePolicy;
let busy = false;
let lastOrderId = null;
let submittedCount = 0;
let stream;

function feedback(id, message = "", kind = "info") {
  const element = $(id);
  if (!message) {
    const field = document.querySelector('[aria-errormessage="' + id + '"]');
    field?.removeAttribute("aria-invalid");
    field?.removeAttribute("aria-errormessage");
  }
  element.textContent = message;
  element.dataset.kind = kind;
  element.hidden = !message;
}

function refreshControls() {
  for (const control of engineControls) control.disabled = !engine || busy;
  $("kill").disabled = !engine || busy || Boolean(currentState?.killed);
  $("download-stream").disabled = busy || !stream?.frames.length;
}

async function act(feedbackId, operation) {
  if (!engine || busy) return;
  const focused = document.activeElement;
  let invalidField;
  busy = true;
  refreshControls();
  feedback(feedbackId);
  try {
    await operation();
  } catch (error) {
    invalidField = error?.field;
    if (invalidField) {
      invalidField.setAttribute("aria-invalid", "true");
      invalidField.setAttribute("aria-errormessage", feedbackId);
    }
    feedback(feedbackId, error instanceof Error ? error.message : String(error), "error");
    renderState(engine.getState());
  } finally {
    busy = false;
    refreshControls();
    if (document.activeElement === document.body || document.activeElement === focused) {
      if (invalidField) {
        const disclosure = invalidField.closest("details");
        if (disclosure) disclosure.open = true;
        invalidField.focus();
      } else if (engineControls.includes(focused) && !focused.disabled) {
        focused.focus({ preventScroll: true });
      }
    }
  }
}

function unsigned(field, label, max = MAX_UINT32) {
  const digits = field.value.trim();
  if (!/^\d+$/.test(digits) || BigInt(digits) > BigInt(max)) {
    const error = new RangeError(`${label} must be a whole number from 0 to ${formatCount(BigInt(max))}.`);
    error.field = field;
    throw error;
  }
  return BigInt(digits);
}

function showNextAction(target, label) {
  $("operator-next").hash = target;
  display("operator-next-label", label);
}

function renderState(state) {
  currentState = state;
  if (state.killed) showNextAction("session", "Reset the gate");
  else if (state.armed) showNextAction("compose", "Compose a frame");
  else showNextAction("session", "Open a session");
  $("continue-compose").hidden = !state.armed || state.killed;
  $("open-session").dataset.priority = state.armed || state.killed ? "low" : "high";
  $("send-frame").dataset.priority = state.armed && !state.killed ? "high" : "low";
  $("reset").dataset.priority = state.killed ? "recovery" : "low";
  $("session-status").dataset.state = state.killed ? "killed" : state.armed ? "armed" : "closed";
  display("session-status", state.killed ? "Killed" : state.armed ? "Armed" : "Closed");
  display("state-epoch", formatCount(state.epoch));
  display("state-sequence", state.expected ? formatCount(state.expected) : "None");
  display("state-rate", `${formatCount(state.rate_count)} / ${formatCount(activePolicy.max_orders_per_window)}`);
  display("state-ids", `${formatCount(state.used_ids)} / ${formatCount(activePolicy.order_id_capacity)}`);
}

function updateMessageFields() {
  const type = $("frame-type").value;
  $("structured-fields").hidden = type === "raw";
  $("raw-fields").hidden = type !== "raw";
  $("order-id-field").hidden = type === "heartbeat";
  for (const field of document.querySelectorAll("[data-new-order]")) field.hidden = type !== "newOrder";
}

function fillNextFields() {
  messageForm.elements.epoch.value = currentState.epoch || 1;
  messageForm.elements.sequence.value = currentState.expected || 1;
  sessionForm.elements.epoch.value = Math.min(currentState.epoch + 1, MAX_UINT32);
  refreshOrderId();
}

function refreshOrderId() {
  messageForm.elements.orderId.value = $("frame-type").value === "cancel" && lastOrderId
    ? lastOrderId
    : currentState.expected || 1;
}

function fillSample() {
  $("frame-type").value = "newOrder";
  updateMessageFields();
  fillNextFields();
  const fields = messageForm.elements;
  const priceMin = BigInt(activePolicy.min_price);
  const priceMax = BigInt(activePolicy.max_price);
  const maxNotional = BigInt(activePolicy.max_notional);
  const price = priceMin <= 100n && priceMax >= 100n && maxNotional >= 100n ? 100n : priceMin;
  fields.instrument.value = activePolicy.allowed_instruments[0];
  fields.side.value = "buy";
  fields.quantity.value = activePolicy.max_quantity >= 10 && price * 10n <= maxNotional ? "10" : "1";
  fields.price.value = price.toString();
}

function isSetup(result) {
  return result.reason === "SETUP_ACCEPTED" || result.reason === "RECOVERED";
}

function classify(result) {
  if (result.forwarded) return { style: "forwarded", label: "Forwarded" };
  if (result.reason === "OK" || isSetup(result)) return { style: "consumed", label: "Consumed" };
  return { style: "rejected", label: "Rejected" };
}

function stage(name, state, detail) {
  $(`path-${name}`).dataset.signal = state;
  display(`detail-${name}`, detail);
}

function resetPath(label, killed = false) {
  display("path-meta", label);
  stageNames.forEach((name, i) => stage(name, "idle", initialStageDetails[i]));
  if (killed) {
    stage("risk", "reject", "Kill asserted");
    stage("egress", "idle", "Output blocked");
  }
}

function renderPath(result, number) {
  resetPath(`Frame ${formatCount(number)} · ${result.reason}`);
  const disposition = classify(result);
  if (disposition.style === "rejected") {
    const [index = 2] = reasons[result.reason] ?? [];
    const passed = ["Frame parsed", "Sequence consumed", "Policy passed"];
    for (let i = 0; i < index; i++) stage(stageNames[i], "pass", passed[i]);
    stage(stageNames[index], "reject", result.reason);
    stage("egress", "idle", "No output");
    return;
  }
  stage("ingress", "pass", "Frame parsed");
  stage("session", "pass", isSetup(result) ? "Setup accepted" : "Sequence consumed");
  if (result.forwarded) {
    stage("risk", "pass", "Policy passed");
    stage("egress", "accept", `${byteCount(result.forwardedHex)} bytes forwarded`);
  } else {
    stage("risk", "idle", "Control message");
    stage("egress", "idle", "Consumed in gate");
  }
}

function compactHex(hex) { return hex.replace(/\s/g, ""); }
function byteCount(hex) { return hex ? compactHex(hex).length / 2 : 0; }
function groupedHex(hex) { return compactHex(hex).match(/../g)?.join(" ").toUpperCase() ?? ""; }

function renderDecision(entry) {
  const { result } = entry;
  const disposition = classify(result);
  const outputLength = byteCount(result.forwardedHex);
  const inputLength = byteCount(result.inputHex);
  const explanation = reasons[result.reason]?.[1] ?? (result.forwarded
    ? "The gate delivered the original frame bytes to the receiver."
    : result.reason === "OK" ? "The heartbeat advanced the session sequence." : "The gate suppressed this frame.");
  $("result-empty").hidden = true;
  $("result-content").hidden = false;
  $("result-decision").dataset.result = disposition.style;
  const scope = entry.number === submittedCount ? "Latest frame" : "Ledger frame";
  display("result-label", `${scope} ${formatCount(entry.number)} · ${entry.type}`);
  display("result-disposition", disposition.label);
  display("result-reason", `${result.reason} (${result.reasonCode})`);
  display("result-explanation", explanation);
  display("result-byte-count", `${formatCount(inputLength)} in / ${formatCount(outputLength)} out`);
  display("result-input-hex", groupedHex(result.inputHex));
  display("result-output-hex", outputLength ? groupedHex(result.forwardedHex) : "No bytes forwarded");
  display("result-input-cycles", formatCount(result.cycles.input));
  display("result-decision-cycles", formatCount(result.cycles.decision));
  display("result-stall-cycles", formatCount(result.cycles.stall));
  display("result-output-cycles", formatCount(result.cycles.output));
  display("result-total-cycles", formatCount(result.cycles.total));
  display("frame-armed", result.state.armed ? "Armed" : "Closed");
  display("frame-killed", result.state.killed ? "Asserted" : "Clear");
  display("frame-epoch", formatCount(result.state.epoch));
  display("frame-sequence", result.state.expected ? formatCount(result.state.expected) : "None");
  display("frame-rate", formatCount(result.state.rate_count));
  display("frame-ids", formatCount(result.state.used_ids));
  for (const row of $("ledger-list").querySelectorAll("button")) {
    row.setAttribute("aria-current", String(Number(row.dataset.number) === entry.number));
  }
}

function ledgerCell(tag, className, content) {
  const element = document.createElement(tag);
  element.className = className;
  element.textContent = content;
  return element;
}

function prependLedgerEntry(entry) {
  const disposition = classify(entry.result);
  const item = document.createElement("li");
  const row = document.createElement("button");
  row.type = "button";
  row.className = "ledger-row";
  row.dataset.result = disposition.style;
  row.dataset.number = entry.number;
  row.setAttribute("aria-controls", "decision");
  row.append(ledgerCell("span", "ordinal", `#${entry.number}`),
    ledgerCell("span", "ledger-type", entry.type),
    ledgerCell("code", "ledger-reason", entry.result.reason),
    ledgerCell("span", "ledger-result", disposition.label));
  row.addEventListener("click", () => {
    renderDecision(entry);
    $("decision").focus({ preventScroll: true });
    $("decision").scrollIntoView({ block: "nearest" });
  });
  item.append(row);
  const list = $("ledger-list");
  list.prepend(item);
  if (list.children.length > HISTORY_LIMIT) list.lastElementChild.remove();
  $("ledger-empty").hidden = true;
  list.hidden = false;
  display("ledger-count", `${formatCount(submittedCount)} ${submittedCount === 1 ? "frame" : "frames"}`);
}

function renderStream(emptyMessage = "Open a session to capture native gate-filter input records.") {
  if (!stream) {
    display("stream-status", emptyMessage);
    return;
  }
  const count = stream.frames.length;
  const span = `${count} ${count === 1 ? "record" : "records"} from epoch ${formatCount(stream.epoch)}.`;
  display("stream-status", `${span} ${stream.stopReason || "Includes the signed setup. Native window timing may differ."}`);
}

function stopCapture(reason) {
  if (stream && !stream.stopReason) stream.stopReason = reason;
  renderStream();
}

function captureFrame(result) {
  const setup = isSetup(result);
  if (setup) stream = { frames: [], epoch: result.state.epoch, stopReason: "" };
  if (!stream || stream.stopReason) return;
  if (byteCount(result.inputHex) > NATIVE_FRAME_LIMIT) {
    stopCapture("Capture stopped at a frame beyond the native 64-byte limit.");
    return;
  }
  stream.frames.push(compactHex(result.inputHex));
  if (setup && result.state.killed) stopCapture("Capture stopped at setup because the kill latch is asserted.");
  if (stream.frames.length === STREAM_LIMIT) stopCapture(`Capture stopped at the first ${STREAM_LIMIT} records.`);
  renderStream();
}

function record(type, result, submittedOrderId) {
  if (isSetup(result)) lastOrderId = null;
  if (type === "newOrder" && result.forwarded) lastOrderId = submittedOrderId;
  renderState(result.state);
  fillNextFields();
  const entry = { number: ++submittedCount, type: typeLabels[type], result };
  renderPath(result, entry.number);
  prependLedgerEntry(entry);
  renderDecision(entry);
  captureFrame(result);
  return `${entry.type}. ${classify(result).label}. ${result.reason}.`;
}

function fillPolicyDraft(policy) {
  policyForm.elements.allowed_instruments.value = policy.allowed_instruments.join(", ");
  for (const name of numericPolicyFields) policyForm.elements[name].value = policy[name];
}

function setPolicy(policy) {
  activePolicy = policy;
  fillPolicyDraft(policy);
}

function readPolicy() {
  const fields = policyForm.elements;
  const values = { allowed_instruments: fields.allowed_instruments.value.split(",").map((id) => id.trim()) };
  for (const name of numericPolicyFields) values[name] = fields[name].value.trim();
  return values;
}

function download(contents, type, filename) {
  const url = URL.createObjectURL(new Blob([contents], { type }));
  const anchor = Object.assign(document.createElement("a"), { href: url, download: filename });
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function resetCapture(label) {
  stream = null;
  lastOrderId = null;
  renderStream(label);
}

messageForm.addEventListener("submit", (event) => {
  event.preventDefault();
  void act("message-feedback", async () => {
    const fields = messageForm.elements;
    const type = fields.type.value;
    const stallCycles = Number(unsigned(fields.stallCycles, "Receiver stall cycles", bounds.maxStallCycles));
    const options = { stallCycles };
    let result;
    let orderId;
    if (type === "raw") {
      try {
        result = await engine.processHex(fields.hex.value.trim(), options);
      } catch (error) {
        if (error instanceof TypeError || error instanceof RangeError) error.field = fields.hex;
        throw error;
      }
    } else {
      const message = {
        epoch: Number(unsigned(fields.epoch, "Epoch")),
        sequence: Number(unsigned(fields.sequence, "Sequence")),
      };
      if (type === "newOrder" || type === "cancel") {
        orderId = Number(unsigned(fields.orderId, "Order ID"));
        message.orderId = orderId;
      }
      if (type === "newOrder") {
        message.instrument = Number(unsigned(fields.instrument, "Instrument", 65535));
        message.side = fields.side.value;
        message.quantity = Number(unsigned(fields.quantity, "Quantity"));
        message.price = unsigned(fields.price, "Price", bounds.maxPrice).toString();
      }
      result = await engine[type](message, options);
    }
    feedback("message-feedback", record(type, result, orderId), classify(result).style);
  });
});

sessionForm.addEventListener("submit", (event) => {
  event.preventDefault();
  void act("control-feedback", async () => {
    const fields = sessionForm.elements;
    const epoch = Number(unsigned(fields.epoch, "Setup epoch"));
    const result = await engine.setup({ epoch, validMac: !fields.invalidMac.checked });
    feedback("control-feedback", record("setup", result), classify(result).style);
  });
});

$("frame-type").addEventListener("change", () => {
  updateMessageFields();
  refreshOrderId();
  feedback("message-feedback");
});
$("sample").addEventListener("click", () => {
  fillSample();
  feedback("message-feedback", currentState.armed ? "Sample order loaded." : "Sample order loaded. Open a session to submit it.");
});
$("advance-window").addEventListener("click", () => void act("control-feedback", () => {
  renderState(engine.windowTick());
  resetPath("Window advanced", currentState.killed);
  stopCapture("Capture stopped at a manual window tick.");
  feedback("control-feedback", "Opened a new rate window.");
}));
$("kill").addEventListener("click", () => void act("control-feedback", () => {
  renderState(engine.kill());
  resetPath("Kill asserted", true);
  stopCapture("Capture stopped when the kill latch was asserted.");
  feedback("control-feedback", "Kill asserted. Hard reset clears the latch.");
}));
$("reset").addEventListener("click", () => void act("control-feedback", () => {
  renderState(engine.reset());
  resetCapture("Hard reset cleared the capture. Open a session to start again.");
  fillNextFields();
  resetPath("Gate reset");
  feedback("control-feedback", "Hard reset complete. Open a new session to accept orders.");
}));

policyForm.addEventListener("submit", (event) => {
  event.preventDefault();
  void act("policy-feedback", () => {
    let state;
    try {
      state = engine.applyPolicy(readPolicy());
    } catch (error) {
      if (error instanceof RangeError || error instanceof TypeError) {
        const name = error.message.startsWith("Instrument ID") ? "allowed_instruments" : error.message.split(" ")[0];
        error.field = policyForm.elements.namedItem(name);
      }
      throw error;
    }
    setPolicy(engine.getPolicy());
    renderState(state);
    resetCapture("Applying a policy cleared the capture. Open a session to start again.");
    fillSample();
    resetPath("Policy applied");
    feedback("policy-feedback", "Policy applied. The gate has reset and requires setup.");
  });
});

$("download-policy").addEventListener("click", () => {
  download(serializePolicy(activePolicy), "application/json", "boundary-policy.json");
  feedback("policy-feedback", "Downloaded the active policy.");
});

$("import-policy").addEventListener("click", () => $("policy-file").click());
$("policy-file").addEventListener("change", (event) => {
  const file = event.target.files?.[0];
  event.target.value = "";
  if (!file) return;
  void act("policy-feedback", async () => {
    const draft = await readPolicyFile(file);
    fillPolicyDraft(draft);
    feedback("policy-feedback", "Imported into the draft. Apply policy to reset the gate and use these limits.");
  });
});

$("download-stream").addEventListener("click", () => {
  const length = stream.frames.reduce((total, frame) => total + 4 + frame.length / 2, 0);
  const bytes = new Uint8Array(length);
  const view = new DataView(bytes.buffer);
  let offset = 0;
  for (const frame of stream.frames) {
    view.setUint32(offset, frame.length / 2, false);
    offset += 4;
    for (let i = 0; i < frame.length; i += 2) bytes[offset++] = Number.parseInt(frame.slice(i, i + 2), 16);
  }
  download(bytes, "application/octet-stream", `boundary-epoch-${stream.epoch}.bin`);
});

async function initialize() {
  const gateState = $("gate-state");
  gateState.setAttribute("aria-busy", "true");
  try {
    const module = await import("./engine.mjs");
    bounds = module.POLICY_BOUNDS;
    serializePolicy = module.serializePolicy;
    const instance = await module.createEngine();
    engine = instance;
    setPolicy(instance.getPolicy());
    renderState(instance.getState());
    fillSample();
    display("max-stall", formatCount(bounds.maxStallCycles));
    display("instrument-limit", formatCount(bounds.maxInstruments));
    display("id-limit", formatCount(bounds.maxOrderIdCapacity));
    $("engine-status").dataset.state = "ready";
    display("engine-status", "Gate ready");
    refreshControls();
  } catch (error) {
    showNextAction("startup-error", "See startup error");
    $("engine-status").dataset.state = "error";
    display("engine-status", "Gate unavailable");
    $("session-status").dataset.state = "error";
    display("session-status", "Unavailable");
    for (const readout of gateState.querySelectorAll("dd")) readout.textContent = "Unavailable";
    feedback("startup-error", `Unable to load the WebAssembly gate. Reload the page to try again. ${error.message}`, "error");
  } finally {
    gateState.removeAttribute("aria-busy");
  }
}


for (const form of [sessionForm, messageForm, policyForm]) {
  form.addEventListener("input", (event) => {
    const feedbackId = event.target.getAttribute("aria-errormessage");
    if (feedbackId) feedback(feedbackId);
  });
}

void initialize();
