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


ROOT = Path(__file__).resolve().parent
BUILD = ROOT / "build"
KEY = b"fpga-sim-test-key"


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


def packet(template, epoch, sequence, fields=b""):
    body = struct.pack("<II", epoch, sequence) + fields
    return struct.pack(">IH", 14 + len(body), 0xEB50) + struct.pack(
        "<4H", len(body), template, 1, 1) + body


def setup(epoch):
    prefix = packet(1, epoch, 0, bytes(32))[:22]
    return prefix + hmac.digest(KEY, prefix, hashlib.sha256)


def order(epoch, seq, order_id, instrument=1, side=1, qty=10, price=100):
    return packet(2, epoch, seq, struct.pack("<IHBIQ", order_id, instrument, side, qty, price))


def authentication(frame):
    return (len(frame) == 54 and frame[8:10] == b"\x01\x00" and
            hmac.compare_digest(frame[22:], hmac.digest(KEY, frame[:22], hashlib.sha256)))


def corpus(seed, groups):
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
    for group in range(groups):
        name = f"random-{seed}-{group}"
        epoch = group + 1
        events.extend([Event(name, "reset"), Event(name, "frame", setup(epoch))])
        for seq in range(1, 26):
            fields = (rng.randrange(1, 12), rng.choice([1, 2, 7]),
                      rng.choice([1, 2, 1, 3]), rng.choice([0, 1, 4, 250, 1000, 1001]),
                      rng.choice([9, 10, 100, 100_000, 100_001, 2**63]))
            frame = order(epoch, seq, *fields)
            if rng.randrange(4) == 0:
                # Exercise structural errors without consuming the valid sequence.
                mutated = bytearray(frame)
                index = rng.choice([0, 4, 6, 8, 10, 12])
                mutated[index] ^= rng.randrange(1, 256)
                events.append(Event(name, "frame", bytes(mutated)))
            kind = rng.randrange(7)
            if kind == 0:
                frame = packet(4, epoch, seq)
            elif kind == 1:
                frame = packet(3, epoch, seq, struct.pack("<I", fields[0]))
            elif kind == 2:
                frame = order(epoch, seq, seq)
            if rng.randrange(6) == 0:
                events.append(Event(name, "window_tick"))
            events.append(Event(name, "frame", frame, stall=rng.randrange(6), bubbles=bool(seq % 2)))
            if rng.randrange(8) == 0:
                events.append(Event(name, "frame", frame))
        events.append(Event(name, "frame", rng.randbytes(rng.randrange(1, 150))))

    for mode in (1, 2, 3):
        name = f"atomic-{mode}"
        events.extend([Event(name, "reset"), Event(name, "frame", setup(1)),
                       Event(name, "frame", order(1, 1, 5), mode=mode, stall=8),
                       Event(name, "frame", order(1, 2, 6))])
    events.extend([Event("latency", "reset"), Event("latency", "frame", setup(1))])
    for seq in (1, 2, 3):
        events.append(Event("latency", "frame", order(1, seq, seq), reasons["OK"], True))
    return events


def run(args, **kw):
    return subprocess.run(args, check=True, cwd=ROOT, **kw)


def compare(events):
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
                trace.append(f"3 {len(frame)} {int(authentication(frame))} {event.stall} "
                             f"{int(event.bubbles)} {event.mode} " + frame.hex(" "))
        else:
            op, code = {"reset": ("RESET", 0), "kill": ("KILL", 1),
                        "window_tick": ("WINDOW", 2)}[event.op]
            commands.append(op)
            trace.append(str(code))
        indexes.append(len(commands) - 1)
    model = run([BUILD / "gate_reference"], input="\n".join(commands) + "\n",
                text=True, stdout=subprocess.PIPE).stdout.splitlines()
    if len(model) != len(commands):
        raise ValueError("missing reference decisions")
    trace_path = BUILD / "trace.txt"
    trace_path.write_text("\n".join(trace) + "\n")
    result = subprocess.run(["vvp", BUILD / "stream.vvp", "+TRACE=build/trace.txt"],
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
    if len(timings) != 3:
        raise ValueError("missing benchmark transfers")
    latency = [end - start for start, end in timings]
    intervals = [b[1] - a[1] for a, b in zip(timings, timings[1:])]
    print(f"PASS: {len(trace)} stream events, {frames_checked} frames, {delivered} packets delivered.")
    print(f"41-byte new orders, no stalls: first input to output handshake {latency} cycles; "
          f"successive output handshakes {intervals} cycles apart.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=20261128)
    parser.add_argument("--groups", type=int, default=40, help="number of randomized sessions")
    args = parser.parse_args()
    if args.groups < 0:
        parser.error("groups must be nonnegative")
    BUILD.mkdir(exist_ok=True)
    run([sys.executable, "tools/generate_profile.py", "--check"])
    run(["c++", "-std=c++17", "-O2", "-Wall", "-Wextra", "-Wpedantic", "-Werror",
         "-Igenerated", "model/main.cpp", "model/gate.cpp", "model/auth.cpp",
         "-lcrypto", "-o", BUILD / "gate_reference"])
    run(["iverilog", "-g2012", "-Igenerated", "-s", "stream_tb", "-o", BUILD / "stream.vvp",
         "rtl/boundary_gate.sv", "tests/stream_tb.sv"])
    compare(corpus(args.seed, args.groups))


if __name__ == "__main__":
    main()
