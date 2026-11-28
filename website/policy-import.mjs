import { normalizePolicy } from "./engine.mjs";

export const MAX_POLICY_FILE_BYTES = 16 * 1024;

function requireSize(bytes) {
  if (!Number.isSafeInteger(bytes) || bytes < 1 || bytes > MAX_POLICY_FILE_BYTES) {
    throw new RangeError("Policy JSON must contain 1 to 16,384 bytes");
  }
}

export function parsePolicy(text) {
  if (typeof text !== "string") throw new TypeError("Policy JSON must be text");
  // Check code units first so encoding an oversized string cannot allocate without a bound.
  requireSize(text.length);
  requireSize(new TextEncoder().encode(text).byteLength);
  let position = 0;
  const policy = Object.create(null);

  function whitespace() {
    while (/[ \t\r\n]/.test(text[position] ?? "!")) position++;
  }

  function expect(character) {
    whitespace();
    if (text[position] !== character) {
      throw new SyntaxError(`Policy JSON expected '${character}' at character ${position + 1}`);
    }
    position++;
  }

  function integer() {
    whitespace();
    const match = /^(?:0|[1-9][0-9]*)/.exec(text.slice(position));
    if (!match) throw new SyntaxError("Policy values must be unsigned JSON integers");
    position += match[0].length;
    // Keep the original decimal digits. JSON.parse would round integers above 2^53.
    return match[0];
  }

  function instruments() {
    expect("[");
    const values = [];
    whitespace();
    if (text[position] !== "]") {
      while (true) {
        values.push(integer());
        whitespace();
        if (text[position] !== ",") break;
        position++;
      }
    }
    expect("]");
    return values;
  }

  expect("{");
  whitespace();
  if (text[position] !== "}") {
    while (true) {
      whitespace();
      const match = /^"(?:[^"\\\u0000-\u001f]|\\(?:["\\/bfnrt]|u[0-9a-fA-F]{4}))*"/.exec(text.slice(position));
      if (!match) throw new SyntaxError("Policy JSON requires a quoted field name");
      // Only field-name strings use JSON.parse. Numeric tokens never pass through Number.
      const key = JSON.parse(match[0]);
      position += match[0].length;
      if (Object.hasOwn(policy, key)) throw new TypeError(`Duplicate policy field: ${key}`);
      expect(":");
      whitespace();
      policy[key] = text[position] === "[" ? instruments() : integer();
      whitespace();
      if (text[position] !== ",") break;
      position++;
    }
  }
  expect("}");
  whitespace();
  if (position !== text.length) throw new SyntaxError("Unexpected data after the policy JSON object");
  return normalizePolicy(policy);
}

export async function readPolicyFile(file) {
  if (!file || typeof file.arrayBuffer !== "function") {
    throw new TypeError("Choose a policy JSON file");
  }
  requireSize(file.size);
  const bytes = await file.arrayBuffer();
  requireSize(bytes.byteLength);
  if (bytes.byteLength !== file.size) throw new Error("The policy file size changed while reading");
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  return parsePolicy(text);
}
