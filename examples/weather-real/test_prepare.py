"""Offline regression checks for the Open-Meteo converter."""

import json
import subprocess
import sys
import unittest
from decimal import Decimal
from pathlib import Path

import prepare


HERE = Path(__file__).resolve().parent


class WeatherConversion(unittest.TestCase):
    def test_snapshot(self):
        csv = subprocess.check_output(
            [sys.executable, HERE / "prepare.py"], input=(HERE / "open-meteo.json").read_bytes()
        )
        self.assertEqual(csv, (HERE / "weather.csv").read_bytes())

    def test_exact_tenths(self):
        for value, expected in [
            ("29.9", 299), ("30", 300), ("30.00", 300), ("30.1", 301),
            ("-922337203685477580.8", -(2**63)), ("922337203685477580.7", 2**63 - 1),
        ]:
            with self.subTest(value=value):
                self.assertEqual(prepare.tenths(Decimal(value)), expected)

    def test_invalid_temperatures(self):
        for value in [
            None, True, False, "30", Decimal("29.99"), Decimal("29." + "9" * 40),
            Decimal("-922337203685477580.9"), Decimal("922337203685477580.8"),
        ]:
            with self.subTest(value=value), self.assertRaises(ValueError):
                prepare.tenths(value)

    def test_hourly_alignment(self):
        for problem in ("offset", "order", "missing", "units"):
            records = json.loads(
                (HERE / "open-meteo.json").read_bytes(), parse_float=Decimal, parse_int=Decimal
            )
            record = records[-1]
            if problem == "offset":
                record["utc_offset_seconds"] = Decimal(3600)
            elif problem == "order":
                record["hourly"]["time"].reverse()
            elif problem == "missing":
                record["hourly"]["temperature_2m"].pop()
            else:
                record["hourly_units"]["time"] = "unixtime"
            with self.subTest(problem=problem), self.assertRaises(ValueError):
                list(prepare.rows(records))


if __name__ == "__main__":
    unittest.main()
