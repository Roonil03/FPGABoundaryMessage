"""Reference CLI intake regressions; run with python3 -m unittest discover -s tests."""
from dataclasses import replace
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import simulate


class ReferenceCliTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.build = tempfile.TemporaryDirectory(prefix="gate-cli-")
        cls.addClassCleanup(cls.build.cleanup)
        cls.binary = Path(cls.build.name) / "gate_reference"
        profile = simulate.load_profile(simulate.ROOT / "schema/order-entry.xml",
                                        simulate.ROOT / "policy/default.json")
        # These intake regressions require an admitted predecessor even when the
        # active policy admits no orders. Keep that fixture private to this build.
        policy = dict(profile.policy, max_notional=profile.policy["min_price"])
        cls.profile = replace(profile, policy=policy)
        from generate_profile import REASONS, constants, format_cpp

        header = format_cpp(cls.profile.schema, cls.profile.policy,
                            constants(cls.profile.schema, cls.profile.policy))
        (Path(cls.build.name) / "profile.hpp").write_text(header)
        cls.reasons = {name: value for value, name in enumerate(REASONS)}
        command = ["c++", "-std=c++17", "-O2", "-Wall", "-Wextra", "-Wpedantic", "-Werror",
                   "-I", cls.build.name, "model/main.cpp", "model/gate.cpp", "model/auth.cpp",
                   "-lcrypto", "-o", str(cls.binary)]
        subprocess.run(command, cwd=simulate.ROOT, check=True)

    def command(self, frame):
        return b"FRAME " + frame.hex().encode() + b"\n"

    def run_cli(self, *chunks, memory_limit=False):
        # Generate large records on disk without allocating them in the test runner.
        with tempfile.TemporaryFile() as source:
            for chunk in chunks:
                if isinstance(chunk, tuple):
                    value, repeats = chunk
                    for _ in range(repeats):
                        source.write(value)
                else:
                    source.write(chunk)
            source.seek(0)
            options = {}
            if memory_limit:
                import resource

                def constrain_memory():
                    limit = 32 * 1024 * 1024
                    resource.setrlimit(resource.RLIMIT_AS, (limit, limit))

                options["preexec_fn"] = constrain_memory
            result = subprocess.run([self.binary], stdin=source, stdout=subprocess.PIPE,
                                    stderr=subprocess.PIPE, timeout=60, **options)
        rows = [line.split() for line in result.stdout.decode().splitlines()]
        return result, rows

    def row(self, reason, *, expected=2, used_ids=1, rate_count=1, forwarded=b"-", killed=0):
        return [str(self.reasons[reason]), "1", str(killed), "7", str(expected),
                str(used_ids), str(rate_count), forwarded.decode()]

    def authenticated_prefix(self):
        return self.command(self.profile.setup(7)) + self.command(self.profile.order(7, 1, 19))

    def test_oversized_records_preserve_authenticated_state_and_next_frame(self):
        following = self.profile.packet("Cancel", 7, 2, orderId=19)
        for payload in (b"00" * 65, b"AB" * (1024 * 1024)):
            for ending in (b"\n", b"\r\n"):
                with self.subTest(size=len(payload), ending=ending):
                    result, rows = self.run_cli(self.authenticated_prefix(), b"FRAME ", payload,
                                                ending, self.command(following))
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stderr, b"")
                    self.assertEqual(len(rows), 4)
                    self.assertEqual(rows[0], self.row("SETUP_ACCEPTED", expected=1,
                                                      used_ids=0, rate_count=0))
                    self.assertEqual(rows[1], self.row("OK", forwarded=
                                                      self.profile.order(7, 1, 19).hex().encode()))
                    self.assertEqual(rows[2], self.row("FRAME_LENGTH"))
                    self.assertEqual(rows[3], self.row("OK", expected=3,
                                                      forwarded=following.hex().encode()))

    @unittest.skipUnless(os.name == "posix", "requires POSIX address-space resource limits")
    def test_large_hex_and_whitespace_records_fit_fixed_memory_budget(self):
        # The record alone is twice the child's address-space budget. A getline or
        # unbounded token string cannot pass, even if the decoded frame is bounded.
        megabyte = 1024 * 1024
        following = self.profile.packet("Cancel", 7, 2, orderId=19)
        result, rows = self.run_cli(
            self.authenticated_prefix(), b"FRAME ", (b"aB" * (megabyte // 2), 64), b"\n",
            (b" " * megabyte, 64), b"WINDOW", (b"\t" * megabyte, 64), b"\n",
            self.command(following), memory_limit=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(rows), 5)
        self.assertEqual(rows[2], self.row("FRAME_LENGTH"))
        self.assertEqual(rows[3], self.row("OK", rate_count=0))
        self.assertEqual(rows[4], self.row("OK", expected=3, rate_count=0,
                                          forwarded=following.hex().encode()))

    @unittest.skipUnless(os.name == "posix", "requires POSIX address-space resource limits")
    def test_long_malformed_tokens_fit_fixed_memory_budget(self):
        huge = (b"0" * (1024 * 1024), 64)
        for chunks in ((b"UNKNOWN", huge),
                       (b"FRAME 00 ", huge),
                       (b"FRAME ", huge, b"g0")):
            with self.subTest(prefix=chunks[0]):
                result, rows = self.run_cli(self.authenticated_prefix(), *chunks,
                                            b"\nRESET\n", memory_limit=True)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(result.stderr, b"Invalid command on line 3\n")
                self.assertEqual(len(rows), 2)

    def test_malformed_records_remain_command_errors_after_long_prefixes(self):
        long_hex = b"00" * (1024 * 1024)
        for record in (b"FRAME " + long_hex + b"g0",  # invalid hex after storage fills
                       b"FRAME " + long_hex + b"0",   # odd hex length after storage fills
                       b"FRAME " + long_hex + b" extra",  # extra token
                       b"FRAME " + long_hex + b" \t-",    # extra empty-frame token
                       b"FRAME -" + long_hex,
                       b"FRAME \t", b"FRAME", b"FRAME - -", b"FRAME -0",
                       b"FRAME 00\x00", b"", b"UNKNOWN" + long_hex,
                       b"RESET " + long_hex, b"KILL extra", b"WINDOW extra"):
            with self.subTest(length=len(record), suffix=record[-20:]):
                result, rows = self.run_cli(self.authenticated_prefix(), record, b"\nRESET\n")
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertEqual(result.stderr, b"Invalid command on line 3\n")
                self.assertEqual(len(rows), 2)  # no decision or state mutation for malformed input
                self.assertEqual(rows[-1], self.row("OK", forwarded=
                                                    self.profile.order(7, 1, 19).hex().encode()))

    def test_empty_frame_whitespace_and_eof_without_newline(self):
        heartbeat = self.profile.packet("Heartbeat", 7, 2)
        result, rows = self.run_cli(self.authenticated_prefix(), b" \tFRAME\v-\f\r\n",
                                    b"FRAME " + heartbeat.hex().upper().encode())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(rows[2], self.row("FRAME_LENGTH"))
        self.assertEqual(rows[3], self.row("OK", expected=3))
        result, rows = self.run_cli(b"RESET\nKILL\nWINDOW")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([row[2] for row in rows], ["0", "1", "1"])
        result, rows = self.run_cli()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(rows, [])
        for malformed in (b"FRAME 0", b"FRAME - extra", b" \t"):
            result, rows = self.run_cli(malformed)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertEqual(result.stderr, b"Invalid command on line 1\n")
            self.assertEqual(rows, [])


if __name__ == "__main__":
    unittest.main()
