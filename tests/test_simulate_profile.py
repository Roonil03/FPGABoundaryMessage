"""Regression checks for corpus construction with nondefault profile inputs."""
from dataclasses import replace
import unittest

import simulate


class ConfigurableCorpusTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.default = simulate.load_profile(simulate.ROOT / "schema/order-entry.xml",
                                            simulate.ROOT / "policy/default.json")

    def profile(self, rate, capacity, *, admissible=True):
        schema = replace(self.default.schema, id=42, version=9,
                         templates=tuple(replace(template, id=71 + index)
                                         for index, template in enumerate(self.default.schema.templates)))
        policy = dict(self.default.policy, allowed_instruments=[37], max_quantity=1,
                      min_price=500, max_price=800, max_notional=500 if admissible else 499,
                      max_orders_per_window=rate, order_id_capacity=capacity)
        return simulate.Profile(schema, policy, self.default.encoding, self.default.key)

    def test_schema_identifiers_and_setup_authentication(self):
        profile = self.profile(4, 4)
        setup = profile.setup(6)
        self.assertEqual(int.from_bytes(setup[8:10], "little"), profile.templates["Setup"].id)
        self.assertEqual(int.from_bytes(setup[10:12], "little"), 42)
        self.assertEqual(int.from_bytes(setup[12:14], "little"), 9)
        self.assertTrue(profile.authentication(setup))
        self.assertFalse(profile.authentication(setup[:-1] + bytes([setup[-1] ^ 1])))
        order = profile.order(6, 1, 8)
        for name, value in {"instrument": 37, "quantity": 1, "price": 500}.items():
            offset, width = profile.templates["NewOrder"].fields[name]
            self.assertEqual(int.from_bytes(order[offset:offset + width], "little"), value)

    def test_probe_count_obeys_rate_capacity_and_notional(self):
        for rate, capacity, admissible, expected in (
                (1, 1, True, 1), (1, 4, True, 1), (4, 1, True, 1),
                (2, 4, True, 2), (4, 2, True, 2), (4, 4, True, 3),
                (4, 4, False, 0)):
            with self.subTest(rate=rate, capacity=capacity, admissible=admissible):
                profile = self.profile(rate, capacity, admissible=admissible)
                events = simulate.corpus(17, 1, profile)
                timing = [event for event in events if event.name == "latency" and event.forward]
                self.assertEqual(len(timing), expected)
                interrupted = {event.mode for event in events if event.mode}
                self.assertEqual(interrupted, {1, 2, 3} if admissible else {3})
                setup = next(event.frame for event in events
                             if event.name.startswith("random-") and event.op == "frame")
                self.assertTrue(profile.authentication(setup))
                for sequence, event in enumerate(timing, start=1):
                    self.assertEqual(event.frame, profile.order(1, sequence, sequence))


if __name__ == "__main__":
    unittest.main()
