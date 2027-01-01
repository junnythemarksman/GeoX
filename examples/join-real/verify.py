"""Check both GeoX outputs against the pinned inputs and OGR reference."""

import csv
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
HASHES = {
    "places.csv": "7836f1bf77593e63653f7511a6273b5c27ee3783a534ab62f4576504e6fba6ab",
    "states.csv": "ea821f65227db5096563864f35ba055f1e0136dcb40777dc0ef55ff01b8c6827",
}


def rows(filename):
    return json.loads((ROOT / filename).read_text(encoding="utf-8"))


def main():
    for filename, digest in HASHES.items():
        if hashlib.sha256((ROOT / filename).read_bytes()).hexdigest() != digest:
            raise ValueError(f"{filename} differs from the bundled extract")

    groups = rows("out/result.json")
    if any(type(row["place_count"]) is not int for row in groups):
        raise ValueError("Expected integer place counts")
    if sorted(groups, key=lambda row: row["state"]) != rows("expected.json"):
        raise ValueError("State totals differ from the OGR reference")

    pairs = rows("out/pairs.json")
    ordered = sorted(pairs, key=lambda row: (row["place"], row["state"]))
    if ordered != rows("expected-pairs.json"):
        raise ValueError("Place and state pairs differ from the OGR reference")

    with (ROOT / "places.csv").open(encoding="utf-8", newline="") as file:
        places = [row["place"] for row in csv.DictReader(file)]
    matched = {row["place"] for row in pairs}
    if len(places) != len(set(places)) or len(matched) != len(pairs):
        raise ValueError("Expected unique place names and at most one match per place")
    unmatched = sorted(set(places) - matched)
    if unmatched != ["Astoria", "Mendocino", "Monterey"]:
        raise ValueError(f"Unexpected unmatched places: {unmatched}")
    print(f"Verified {len(pairs)} pairs in {len(groups)} states. Unmatched: {', '.join(unmatched)}")


if __name__ == "__main__":
    main()
