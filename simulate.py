"""Build the offline reference and RTL and compare their packet traces."""
import argparse
from dataclasses import dataclass
import hashlib
import hmac
import json
from pathlib import Path
import random
import re
import struct
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parent
BUILD = ROOT / "build"


@dataclass
class Event:
    name: str
    op: str
    frame: bytes = b""
    reason: int | None = None
    forward: bool | None = None
    stall: int = 0
    bubbles: bool = False
    mode: int = 0  # 1 kill or 2 reset before output handshake, 3 omit last then reset
    state: dict | None = None


@dataclass
class Profile:
    schema: object
    policy: dict
    encoding: int
    key: bytes

    def __post_init__(self):
        self.templates = {template.name: template for template in self.schema.templates}

    def packet(self, name, epoch, sequence, **fields):
        template = self.templates[name]
        frame = bytearray(template.frame_bytes)
        struct.pack_into(">IH", frame, 0, template.frame_bytes, self.encoding)
        struct.pack_into("<4H", frame, 6, template.block_length, template.id,
                         self.schema.id, self.schema.version)
        for name, value in dict(epoch=epoch, sequence=sequence, **fields).items():
            offset, width = template.fields[name]
            frame[offset:offset + width] = value.to_bytes(width, "little")
        return bytes(frame)

    def setup(self, epoch):
        frame = self.packet("Setup", epoch, 0)
        offset, _ = self.templates["Setup"].fields["mac"]
        return frame[:offset] + hmac.digest(self.key, frame[:offset], hashlib.sha256)

    def order(self, epoch, sequence, order_id, instrument=None, side=1, qty=1, price=None):
        return self.packet("NewOrder", epoch, sequence, orderId=order_id,
                           instrument=self.policy["allowed_instruments"][0]
                           if instrument is None else instrument,
                           side=side, quantity=qty,
                           price=self.policy["min_price"] if price is None else price)

    def authentication(self, frame):
        template = self.templates["Setup"]
        offset, _ = template.fields["mac"]
        return (len(frame) == template.frame_bytes and
                int.from_bytes(frame[8:10], "little") == template.id and
                hmac.compare_digest(frame[offset:],
                                    hmac.digest(self.key, frame[:offset], hashlib.sha256)))

    @property
    def benchmark_count(self):
        # Quantity one at the minimum price is admissible iff any new order is.
        if self.policy["min_price"] > self.policy["max_notional"]:
            return 0
        return min(3, self.policy["order_id_capacity"], self.policy["max_orders_per_window"])


def load_profile(schema_path, policy_path):
    # Reuse the generator's strict supported-subset validation.
    tools_path = str(ROOT / "tools")
    if tools_path not in sys.path:
        sys.path.insert(0, tools_path)
    from generate_profile import ENCODING_TYPE, TEST_KEY, read_policy, read_schema
    return Profile(read_schema(schema_path.read_bytes()), read_policy(policy_path.read_bytes()),
                   ENCODING_TYPE, TEST_KEY)


def corpus(seed, groups, profile):
    examples = json.loads((ROOT / "generated/examples.json").read_text())
    header = (ROOT / "generated/profile.svh").read_text()
    reasons = {name: int(value) for name, value in
               re.findall(r"REASON_(\w+) = 8'd(\d+)", header)}
    events = []
    for case in examples["cases"]:
        name = case["name"]
        events.append(Event(name, "reset"))
        for step in case["steps"]:
            if step["op"] == "frame":
                events.append(Event(name, "frame", bytes.fromhex(step["hex"]),
                                    reasons[step["reason"]], step["forwarded"],
                                    step.get("stall_cycles", 0), state=step.get("expect_state")))
            else:
                events.append(Event(name, step["op"], state=step.get("expect_state")))

    rng = random.Random(seed)
    policy = profile.policy
    instruments = policy["allowed_instruments"]
    allowed = set(instruments)
    denied_instrument = next(value for value in range(65536) if value not in allowed)
    quantities = [0, 1, policy["max_quantity"], min(2**32 - 1, policy["max_quantity"] + 1)]
    prices = [0, policy["min_price"], policy["max_price"],
              min(2**64 - 1, policy["max_price"] + 1), 2**63]
    for group in range(groups):
        name = f"random-{seed}-{group}"
        epoch = group + 1
        events.extend([Event(name, "reset"), Event(name, "frame", profile.setup(epoch))])
        for seq in range(1, 26):
            fields = (rng.randrange(1, 12), rng.choice([rng.choice(instruments), denied_instrument]),
                      rng.choice([1, 2, 1, 3]), rng.choice(quantities), rng.choice(prices))
            frame = profile.order(epoch, seq, *fields)
            if rng.randrange(4) == 0:
                # Exercise structural errors without consuming the valid sequence.
                mutated = bytearray(frame)
                index = rng.choice([0, 4, 6, 8, 10, 12])
                mutated[index] ^= rng.randrange(1, 256)
                events.append(Event(name, "frame", bytes(mutated)))
            kind = rng.randrange(7)
            if kind == 0:
                frame = profile.packet("Heartbeat", epoch, seq)
            elif kind == 1:
                frame = profile.packet("Cancel", epoch, seq, orderId=fields[0])
            elif kind == 2:
                frame = profile.order(epoch, seq, seq)
            if rng.randrange(6) == 0:
                events.append(Event(name, "window_tick"))
            events.append(Event(name, "frame", frame, stall=rng.randrange(6), bubbles=bool(seq % 2)))
            if rng.randrange(8) == 0:
                events.append(Event(name, "frame", frame))
        events.append(Event(name, "frame", rng.randbytes(rng.randrange(1, 150))))

    for mode in (1, 2, 3):
        if mode in (1, 2) and not profile.benchmark_count:
            continue
        name = f"atomic-{mode}"
        events.extend([Event(name, "reset"), Event(name, "frame", profile.setup(1)),
                       Event(name, "frame", profile.order(1, 1, 5), mode=mode, stall=8),
                       Event(name, "frame", profile.order(1, 2, 6))])
    if profile.benchmark_count:
        events.extend([Event("latency", "reset"), Event("latency", "frame", profile.setup(1))])
        for seq in range(1, profile.benchmark_count + 1):
            events.append(Event("latency", "frame", profile.order(1, seq, seq), reasons["OK"], True))
    return events


def run(args, **kw):
    return subprocess.run(args, check=True, cwd=ROOT, **kw)


def compare(events, profile, build):
    commands, trace, indexes = [], [], []
    for event in events:
        if event.op == "frame":
            frame = event.frame
            if event.mode != 3:
                commands.append("FRAME " + (frame.hex() or "-"))
            if event.mode:
                commands.append("KILL" if event.mode == 1 else "RESET")
            # A byte stream has no zero-byte transfer. Empty datagrams are software-only.
            if frame:
                trace.append(f"3 {len(frame)} {int(profile.authentication(frame))} {event.stall} "
                             f"{int(event.bubbles)} {event.mode} " + frame.hex(" "))
        else:
            op, code = {"reset": ("RESET", 0), "kill": ("KILL", 1),
                        "window_tick": ("WINDOW", 2)}[event.op]
            commands.append(op)
            trace.append(str(code))
        indexes.append(len(commands) - 1)
    model = run([build / "gate_reference"], input="\n".join(commands) + "\n",
                text=True, stdout=subprocess.PIPE).stdout.splitlines()
    if len(model) != len(commands):
        raise ValueError("missing reference decisions")
    trace_path = build / "trace.txt"
    trace_path.write_text("\n".join(trace) + "\n")
    # Keep the plusarg relative: stream_tb stores the trace path in 128 bytes.
    trace_arg = trace_path.relative_to(ROOT).as_posix()
    result = subprocess.run(["vvp", build / "stream.vvp", f"+TRACE={trace_arg}"],
                            cwd=ROOT, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        raise RuntimeError("\n".join(result.stdout.splitlines()[-4:]))
    rows = [s[4:].split() for s in result.stdout.splitlines() if s.startswith("ROW ")]
    if len(rows) != len(trace):
        raise ValueError(f"expected {len(trace)} RTL rows, saw {len(rows)}")
    rows = iter(rows)
    timings, frames_checked, delivered = [], 0, 0
    for event, index in zip(events, indexes):
        expect = model[index].split()
        if event.mode in (1, 2):
            if model[index - 1].split()[-1] != event.frame.hex():
                raise ValueError(f"{event.name} needs an admitted order")
            expect[0] = model[index - 1].split()[0]
        label = f"{event.name}, command {index + 1} ({event.op})"
        state = dict(zip(("armed", "killed", "epoch", "expected", "used_ids", "rate_count"),
                         map(int, expect[1:7])))
        for key, value in (event.state or {}).items():
            if state[key] != value:
                raise ValueError(f"{label}: {key} is {state[key]}, expected {value}")
        if event.reason is not None and int(expect[0]) != event.reason:
            raise ValueError(f"{label}: reference reason {expect[0]}, expected {event.reason}")
        if event.forward is not None and expect[7] != (event.frame.hex() if event.forward else "-"):
            raise ValueError(f"{label}: unexpected reference output {expect[7]}")
        if event.op == "frame" and not event.frame:
            continue
        actual = next(rows)
        if actual[:8] != expect:
            raise ValueError(f"{label}\nreference {expect}\nRTL       {actual[:8]}")
        frames_checked += int(event.op == "frame")
        delivered += int(actual[7] != "-")
        if event.name == "latency" and actual[7] != "-":
            timings.append(tuple(map(int, actual[8:])))
    if len(timings) != profile.benchmark_count:
        raise ValueError("missing benchmark transfers")
    latency = [end - start for start, end in timings]
    intervals = [b[1] - a[1] for a, b in zip(timings, timings[1:])]
    print(f"PASS: {len(trace)} stream events, {frames_checked} frames, {delivered} packets delivered.")
    if timings:
        print(f"{profile.templates['NewOrder'].frame_bytes}-byte new orders, no stalls: "
              f"first input to output handshake {latency} cycles.")
        if intervals:
            print(f"Successive output handshakes {intervals} cycles apart.")
        else:
            print("Throughput interval unavailable: policy permits only one consecutive admission.")
    else:
        print("Admission-dependent revocation and timing probes skipped: "
              "the policy permits no new orders (minimum price exceeds maximum notional).")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=20261128)
    parser.add_argument("--groups", type=int, default=40, help="number of randomized sessions")
    parser.add_argument("--schema", type=Path, default=ROOT / "schema/order-entry.xml")
    parser.add_argument("--policy", type=Path, default=ROOT / "policy/default.json")
    args = parser.parse_args()
    if args.groups < 0:
        parser.error("groups must be nonnegative")
    args.schema = args.schema.resolve()
    args.policy = args.policy.resolve()
    BUILD.mkdir(exist_ok=True)
    run([sys.executable, "tools/generate_profile.py", "--check", "--schema", args.schema,
         "--policy", args.policy])
    profile = load_profile(args.schema, args.policy)
    # Every invocation owns its binaries and trace; cleanup also runs on failure.
    with tempfile.TemporaryDirectory(prefix="run-", dir=BUILD) as directory:
        build = Path(directory)
        run(["c++", "-std=c++17", "-O2", "-Wall", "-Wextra", "-Wpedantic", "-Werror",
             "-Igenerated", "model/main.cpp", "model/gate.cpp", "model/auth.cpp",
             "-lcrypto", "-o", build / "gate_reference"])
        run(["iverilog", "-g2012", "-Igenerated", "-s", "stream_tb", "-o", build / "stream.vvp",
             "rtl/boundary_gate.sv", "tests/stream_tb.sv"])
        compare(corpus(args.seed, args.groups, profile), profile, build)


if __name__ == "__main__":
    main()
