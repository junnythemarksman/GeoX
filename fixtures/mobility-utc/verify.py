"""Check proposed synthetic UTC windows; this does not execute GeoX time code."""

import csv
from datetime import datetime, timezone
import json
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parent
TIME = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?Z$")


def parse(text):
    if not TIME.fullmatch(text):
        raise ValueError("unsupported timestamp syntax")
    value = datetime.fromisoformat(text[:-1] + "+00:00")
    if value.year < 1970:
        raise ValueError("outside proposed year range")
    return value


def main():
    counts = {}
    with (ROOT / "events.csv").open(newline="", encoding="utf-8") as source:
        for row in csv.DictReader(source):
            assert (float(row["lon"]), float(row["lat"])) == (40.0, 45.0)
            instant = parse(row["timestamp"])
            window = instant.replace(minute=0, second=0, microsecond=0, tzinfo=timezone.utc)
            label = window.isoformat(timespec="milliseconds").replace("+00:00", "Z")
            counts[label] = counts.get(label, 0) + 1
    expected = [{"window": window, "cell": "822d57fffffffff", "events": count}
                for window, count in sorted(counts.items())]
    assert expected == json.loads((ROOT / "expected.json").read_text(encoding="utf-8"))
    with (ROOT / "invalid.csv").open(newline="", encoding="utf-8") as source:
        for row in csv.DictReader(source):
            try:
                parse(row["timestamp"])
            except ValueError:
                continue
            raise AssertionError(f"accepted invalid case: {row['reason']}")
    print("Proposed UTC reference fixture checks passed; GeoX time is not implemented.")


if __name__ == "__main__":
    main()
