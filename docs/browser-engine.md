# Browser RTL engine

The workbench runs `rtl/boundary_gate.sv`. Yosys lowers the SystemVerilog to CXXRTL, and Emscripten compiles that generated model and a small clock and I/O bridge to WebAssembly. JavaScript encodes messages, verifies Setup HMAC-SHA-256 with Web Crypto, and copies the verified result to the gate on the exact frame's last beat. Use HTTPS or localhost for browser Web Crypto. The key in the generated profile is synthetic.

On Linux with Yosys, the CXXRTL development headers, Emscripten, and Node.js installed, build and replay the generated examples from the repository root.

```sh
bash website/build-engine.sh build/website
node tests/browser_engine.mjs build/website
```

Deploy `gate.mjs` and `gate.wasm` beside `engine.mjs`. The build script takes an output directory and accepts `YOSYS`, `CXXRTL_INCLUDE_DIR`, and `EMXX` overrides for nonstandard installations. The parity test checks decisions, state, packet bytes, and observed cycle counts for the generated scenarios and exercises changed policies with exact 64-bit values.

## Configurable policy

The browser build defines `BOUNDARY_GATE_RUNTIME_POLICY` when reading the same RTL. In that mode the gate reads the six numeric limits and the packed allowlist from its policy inputs. The compiled CXXRTL model has eight 16-bit allowlist slots and 16 remembered-ID slots. The workbench zero-fills unused allowlist slots. The editable limits accept unsigned nonzero values at their native widths, with a maximum of 16 remembered IDs. Applying a validated policy changes all inputs together and hard-resets the gate.

A transaction drives one input byte on each ready/valid clock edge, waits for the decision signal, then observes any requested output stall and the output packet transfer. Cycle counts are observed RTL clock edges. They do not include host-side cryptography or wall-clock time.

## Reuse a browser policy in the native flow

Download the policy JSON and generate into a separate directory to keep the checked-in contract available. The JSON stores 64-bit values as exact unquoted decimal integers.

```sh
cargo run -- generate --policy path/to/policy.json --out-dir build/custom-profile
cargo run -- simulate --policy path/to/policy.json --out-dir build/custom-profile
```

Use `build/custom-profile` as the RTL include directory when synthesizing the gate with its normal hardware interface. That build uses the policy constants and allowlist from the generated `profile.svh` and sizes remembered-ID storage to the generated capacity. Hardware integration supplies a trusted exact-frame Setup authentication sideband and the clocked transport, window, and kill inputs.
