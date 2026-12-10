"""Directed RTL rate_tick edges; run with unittest or an explicit schema/policy."""
import argparse
from dataclasses import replace
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

# Also support `python3 tests/test_rate_tick.py --policy ...` from the repo root.
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import simulate


def check_rate_ticks(profile):
    """Use isolated generated constants, executable and trace for this profile."""
    if not profile.benchmark_count:
        return "SKIP: rate-tick admission probes need a policy that permits new orders"
    from generate_profile import constants, format_sv

    frames = []
    if profile.policy["order_id_capacity"] > profile.policy["max_orders_per_window"]:
        frames.append(profile.setup(1))
        frames.extend(profile.order(1, seq, seq)
                      for seq in range(1, profile.policy["max_orders_per_window"] + 2))
    frames.extend([profile.setup(1), profile.order(1, 1, 1)])
    with tempfile.TemporaryDirectory(prefix="rate-tick-") as directory:
        directory = Path(directory)
        (directory / "profile.svh").write_text(
            format_sv(profile.policy, constants(profile.schema, profile.policy)))
        trace = directory / "frames.txt"
        trace.write_text("\n".join(f"{len(frame)} {int(profile.authentication(frame))} " +
                                   frame.hex(" ") for frame in frames) + "\n")
        executable = directory / "rate_tick.vvp"
        subprocess.run(["iverilog", "-g2012", f"-I{directory}", "-s", "rate_tick_tb",
                        "-o", executable, ROOT / "rtl/boundary_gate.sv",
                        ROOT / "tests/rate_tick_tb.sv"], check=True, timeout=120)
        result = subprocess.run(["vvp", executable, "+TRACE=frames.txt"], check=False,
                                cwd=directory, text=True, stdout=subprocess.PIPE, timeout=120)
    if result.returncode or "PASS: stalled-output tick" not in result.stdout:
        raise AssertionError(result.stdout)
    if (profile.policy["order_id_capacity"] > profile.policy["max_orders_per_window"] and
            "PASS: tick on validation" not in result.stdout):
        raise AssertionError(result.stdout)
    return result.stdout.strip()


class RateTickTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.default = simulate.load_profile(ROOT / "schema/order-entry.xml", ROOT / "policy/default.json")

    def test_current_policy(self):
        output = check_rate_ticks(self.default)
        if not self.default.benchmark_count:
            self.assertIn("SKIP: rate-tick admission probes", output)
            return
        self.assertIn("PASS: stalled-output tick", output)
        self.assertIn("PASS: tick on validation" if self.default.policy["order_id_capacity"] >
                      self.default.policy["max_orders_per_window"] else
                      "SKIP: full-window validation tick", output)

    def test_custom_profiles(self):
        schema = replace(self.default.schema, id=42, version=9,
                         templates=tuple(replace(template, id=71 + index)
                                         for index, template in enumerate(self.default.schema.templates)))
        for rate, capacity in ((1, 2), (1, 1), (4, 1), (4, 4)):
            with self.subTest(rate=rate, capacity=capacity):
                policy = dict(self.default.policy, allowed_instruments=[37], max_quantity=1,
                              min_price=500, max_price=800, max_notional=500,
                              max_orders_per_window=rate, order_id_capacity=capacity)
                profile = simulate.Profile(schema, policy, self.default.encoding, self.default.key)
                output = check_rate_ticks(profile)
                self.assertIn("PASS: stalled-output tick", output)
                self.assertIn("PASS: tick on validation" if capacity > rate else
                              "SKIP: full-window validation tick", output)

    def test_long_temporary_root(self):
        policy = dict(self.default.policy, max_notional=max(self.default.policy["max_notional"],
                                                           self.default.policy["min_price"]))
        profile = simulate.Profile(self.default.schema, policy, self.default.encoding, self.default.key)
        with tempfile.TemporaryDirectory(prefix="rate-tick-root-") as directory:
            long_root = Path(directory) / ("long-temporary-root-" + "x" * 140)
            long_root.mkdir()
            self.assertGreater(len(str(long_root.resolve()).encode()), 128)
            with patch.object(tempfile, "tempdir", str(long_root)):
                output = check_rate_ticks(profile)
            self.assertIn("PASS: stalled-output tick", output)

    def test_policy_with_no_admissible_orders(self):
        policy = dict(self.default.policy, max_notional=self.default.policy["min_price"] - 1)
        profile = simulate.Profile(self.default.schema, policy, self.default.encoding, self.default.key)
        self.assertIn("SKIP: rate-tick admission probes", check_rate_ticks(profile))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--schema", type=Path, default=ROOT / "schema/order-entry.xml")
    parser.add_argument("--policy", type=Path, default=ROOT / "policy/default.json")
    args = parser.parse_args()
    print(check_rate_ticks(simulate.load_profile(args.schema, args.policy)))
