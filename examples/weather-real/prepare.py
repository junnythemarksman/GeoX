"""Convert the three Open-Meteo records described in README.md to GeoX CSV."""

import csv
import json
import sys
from datetime import datetime, timedelta
from decimal import Decimal


MIN_C = Decimal(-(2**63)) / 10
MAX_C = Decimal(2**63 - 1) / 10


def tenths(value):
    # Check before scaling. Decimal multiplication can round to context precision.
    if (
        not isinstance(value, Decimal)
        or not MIN_C <= value <= MAX_C
        or value != value.quantize(Decimal("0.1"))
    ):
        raise ValueError("Expected a Celsius number exactly representable in Int64 tenths")
    return int(value * 10)


def rows(records):
    locations = [("Tokyo", 139.75, 35.75), ("Nagoya", 137.0, 35.25), ("Osaka", 135.5, 34.75)]
    start = datetime(2024, 7, 1)
    times = [(start + timedelta(hours=i)).isoformat(timespec="minutes") for i in range(168)]
    for (city, lon, lat), record in zip(locations, records, strict=True):
        if (record["longitude"], record["latitude"]) != (lon, lat):
            raise ValueError(f"Unexpected grid center for {city}")
        offset = record["utc_offset_seconds"]
        if not isinstance(offset, Decimal) or offset != 0:
            raise ValueError("Expected a zero UTC offset")
        if record["hourly_units"] != {"time": "iso8601", "temperature_2m": "°C"}:
            raise ValueError("Expected ISO 8601 times and Celsius")
        if record["hourly"]["time"] != times:
            raise ValueError(f"Unexpected timestamps for {city}")
        for time, value in zip(times, record["hourly"]["temperature_2m"], strict=True):
            try:
                temperature = tenths(value)
            except ValueError as error:
                raise ValueError(f"Invalid temperature for {city} at {time}") from error
            yield city, lon, lat, time + ":00Z", temperature


if __name__ == "__main__":
    data = list(rows(json.load(sys.stdin, parse_float=Decimal, parse_int=Decimal)))
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["city", "longitude", "latitude", "time", "temperature_tenths_c"])
    writer.writerows(data)
