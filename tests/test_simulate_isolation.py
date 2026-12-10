"""Regression checks for isolated simulation artifacts and overlapping invocations."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import simulate


# Pause each real RTL invocation after its trace has been written. Both traces
# must exist before either vvp reads one, making a shared trace path fail reliably.
LAUNCHER = r'''
import json
from pathlib import Path
import subprocess
import sys
import time
import simulate

seed, groups, rendezvous, participants = sys.argv[1:]
rendezvous = Path(rendezvous)
original_run = subprocess.run
artifacts = []
def synchronized_run(command, **kwargs):
    command = [str(arg) for arg in command]
    if command[0] in ("c++", "iverilog"):
        artifacts.append(command[command.index("-o") + 1])
    if command[0] == "vvp":
        trace = command[2].removeprefix("+TRACE=")
        assert len(trace.encode()) < 128, trace
        artifacts.append(str(simulate.ROOT / trace))
        (rendezvous / (seed + ".json")).write_text(json.dumps(artifacts))
        deadline = time.monotonic() + 30
        while len(list(rendezvous.glob("*.json"))) < int(participants):
            if time.monotonic() > deadline:
                raise TimeoutError("other RTL invocation did not reach the barrier")
            time.sleep(0.01)
    return original_run(command, **kwargs)
simulate.subprocess.run = synchronized_run
sys.argv = ["simulate.py", "--seed", seed, "--groups", groups]
simulate.main()
'''


class SimulationIsolationTests(unittest.TestCase):
    @unittest.skipUnless(all(shutil.which(tool) for tool in ("c++", "iverilog", "vvp")),
                         "requires the C++ and Icarus Verilog toolchain")
    def test_overlapping_runs_match_serial_results(self):
        configurations = ((17, 2), (23, 7))

        def launch(configuration, rendezvous, participants):
            seed, groups = configuration
            result = subprocess.run(
                [sys.executable, "-c", LAUNCHER, str(seed), str(groups),
                 str(rendezvous), str(participants)], cwd=simulate.ROOT,
                text=True, capture_output=True, timeout=90)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("PASS:", result.stdout)
            return result.stdout

        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            serial = []
            for seed, groups in configurations:
                rendezvous = parent / str(seed)
                rendezvous.mkdir()
                serial.append(launch((seed, groups), rendezvous, 1))
            overlap = parent / "overlap"
            overlap.mkdir()
            with ThreadPoolExecutor(max_workers=2) as executor:
                futures = [executor.submit(launch, config, overlap, 2)
                           for config in configurations]
                concurrent = [future.result() for future in futures]
            self.assertEqual(concurrent, serial)
            self.assertNotEqual(serial[0], serial[1])
            artifacts = [Path(path) for record in parent.rglob("*.json")
                         for path in json.loads(record.read_text())]
            self.assertEqual(len(artifacts), 12)
            self.assertEqual(len(set(artifacts)), len(artifacts))
            for artifact in artifacts:
                self.assertFalse(artifact.exists(), str(artifact))
                self.assertFalse(artifact.parent.exists(), str(artifact.parent))

    def test_artifacts_are_cleaned_after_build_or_comparison_failure(self):
        for failure in ("c++", "iverilog", "compare"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as directory:
                build_root = Path(directory)

                def build(command, **kwargs):
                    if command[0] in ("c++", "iverilog"):
                        output = Path(command[command.index("-o") + 1])
                        output.write_text("partial binary")
                        if command[0] == failure:
                            raise subprocess.CalledProcessError(1, command)

                def compare(events, profile, build):
                    (build / "trace.txt").write_text("partial trace")
                    raise RuntimeError("comparison failed")

                with mock.patch.object(simulate, "BUILD", build_root), \
                     mock.patch.object(simulate, "run", side_effect=build), \
                     mock.patch.object(simulate, "compare", side_effect=compare), \
                     mock.patch.object(sys, "argv", ["simulate.py", "--groups", "0"]):
                    with self.assertRaises((subprocess.CalledProcessError, RuntimeError)):
                        simulate.main()
                self.assertEqual(list(build_root.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
