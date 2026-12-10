# Integrate the gate

`gate-filter` takes records from a file, FIFO or another process on standard input. Each record begins with a four-byte **big-endian unsigned length**, followed by exactly that many bytes of the original SOFH frame. The outer length comes from the adapter that owns packet boundaries. It must be independent of the sender's SOFH length. A zero-length record is rejected. An oversized envelope or a partial record at EOF ends the process with status 2 because the next boundary is uncertain.

Standard output carries only the original accepted SOFH frames, without the outer length. The filter buffers at most one frame and flushes each accepted frame so a downstream reader can consume it before EOF. Read each complete frame at the receiver before acting on it. `--audit` reports the record number, reason and number of bytes forwarded on standard error. Without it the filter reports rejections and I/O errors. If writing or flushing stdout fails, including when a downstream pipe closes on Unix, the filter reports the failure on stderr and exits with status 1. A failed write can leave a partial frame at the receiver. A framing or policy rejection inside a complete bounded record allows later records to be processed.

The rate window uses the host monotonic clock and defaults to 1000 ms from process startup. Set its duration with `--window-ms N`. On Unix send `SIGUSR1` to latch kill. The gate samples this flag before validating each complete record. Earlier admissions can already have reached stdout. Restarting the process starts a fresh unauthenticated session and clears all volatile state.

## Use a different policy

Export a policy or edit a copy of `policy/default.json`. Generate a separate set of headers and build the filter against that directory. Use the same policy when generating samples.

```sh
cargo run --locked -- generate --policy my-policy.json --out-dir build/custom-profile
cmake -S model -B build/custom -DGATE_PROFILE_DIR="$PWD/build/custom-profile" -DCMAKE_BUILD_TYPE=Release
cmake --build build/custom --target gate-filter
cargo run --quiet --locked -- sample --policy my-policy.json | build/custom/gate-filter --audit > accepted.sofh
```

The same generated directory contains `profile.svh` for a synthesis or RTL verification build. See the [public contract](../text-context.md) for constructing independent ready/valid cases.

## Embed the C++ library

Use `add_subdirectory(model)` and link your CMake target to `boundary_gate`. Give each session its own `reference::Gate`. Pass each complete record to `process(data, size)` and forward those bytes only if the returned decision has `forward == true`. Serialize calls on a given instance. Your trusted adapter drives `advance_window()`, `kill()` and `reset()`. Treat a reset as losing the epoch high-water mark. See the [protocol](protocol.md) for exact state transitions and the [threat model](threat-model.md) for the test key and replay assumptions.
