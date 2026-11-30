#===----------------------------------------------------------------------===#
# Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
# SPDX-License-Identifier: MIT
#===----------------------------------------------------------------------===#

"""Reads the Assumed provider through the extension, so every CI runner can run it."""

import timeit
import unittest

import basistime

ASSUMED = "assumed,max_offset_us=5000"


class BasistimeTest(unittest.TestCase):
    def test_assumed_interval_spans_twice_the_offset(self):
        interval = basistime.open(ASSUMED).now()
        self.assertEqual(interval.provider, "assumed")
        self.assertGreaterEqual(interval.half_width_ns, 5_000_000)
        self.assertLessEqual(interval.half_width_ns, 5_001_000)

    def test_bad_configuration_raises_config_error(self):
        with self.assertRaises(basistime.ConfigError):
            basistime.open("sundial")
        self.assertTrue(issubclass(basistime.Unsynchronized, basistime.TimeError))

    def test_per_call_cost(self):
        clock = basistime.open(ASSUMED)
        calls = 200_000
        seconds = timeit.timeit(clock.now, number=calls)
        print(f"python: {seconds / calls * 1e9:.0f} ns per now()")


if __name__ == "__main__":
    unittest.main()
