"""Compare GeoX order, grouping and preview prefixes with a Python byte-order reference."""

import argparse
from collections import Counter
import csv
from datetime import datetime
import itertools
import json
import operator
from pathlib import Path
import random
import subprocess
import tempfile


STRINGS = [
    "", "\0", "\0\0", "\0\1", "\1", "\t", "\n", "\r\n", " ", '"', ",", "10", "9",
    "A", "a", "a\0", "a\0a", "a\1", "e\u0301", "é", "β", "İ", "ß", "田", "\ue000",
    "😀", "\U0010ffff",
    *("x" * n + end for n in (12, 16, 32, 1024) for end in ("", "\0x", "\1")),
]
TIMES = [
    "1970-01-01T00:00:00Z", "1970-01-01T00:00:00.001Z", "2024-02-29T12:34:56.1Z",
    "2024-02-29T12:34:56.10Z", "2024-02-29T12:34:56.101Z", "9999-12-31T23:59:59.999Z",
]
OPS = {
    "eq": ("==", operator.eq), "ne": ("!=", operator.ne),
    "lt": ("<", operator.lt), "le": ("<=", operator.le),
    "gt": (">", operator.gt), "ge": (">=", operator.ge),
}
MANIFEST = """[project]
name = "ordering"
language = "0.1"
[datasets.rows]
path = "rows.{fmt}"
format = "{fmt}"
[datasets.rows.schema]
s = "String"
t = "String"
b = "Bool"
c = "Bool"
stamp = "Timestamp<UTC,ms>"
optional = "Bool?"
reading = "Float64"
[policy]
read_roots = ["."]
write_roots = ["out"]
network = false
max_input_bytes = 8388608
max_output_rows = 10000
timeout_ms = 10000
"""


def equal(actual, expected, label):
    if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError(f"{label} expected {str(expected)[:500]}, got {str(actual)[:500]}")


def write_rows(root, fmt, rows):
    path = root / f"rows.{fmt}"
    if fmt == "csv":
        with path.open("w", encoding="utf-8", newline="") as stream:
            # Empty quoted strings are present, while a quoted empty Bool is null.
            writer = csv.DictWriter(stream, rows[0], quoting=csv.QUOTE_ALL)
            writer.writeheader()
            writer.writerows(rows)
    else:
        import pyarrow as pa
        import pyarrow.parquet as pq

        table = pa.table({k: [r[k] for r in rows] for k in reversed(rows[0])})
        pq.write_table(table, path, row_group_size=257)


def exercise(cli, root, fmt):
    (root / "geox.toml").write_text(MANIFEST.format(fmt=fmt))
    output = root / "out/result.json"
    output.parent.mkdir()
    pairs = itertools.product(STRINGS, STRINGS, (False, True), (False, True))
    rows = [dict(s=s, t=t, b=b, c=c, stamp=TIMES[i % len(TIMES)],
                 optional=b if c else None, reading=float("nan") if b else 0.0)
            for i, (s, t, b, c) in enumerate(pairs)]
    random.Random(148).shuffle(rows)
    write_rows(root, fmt, rows)

    def invoke(verb, *args, refuse=False):
        proc = subprocess.run([cli, verb, "main.geox", *args, "--json"], cwd=root,
                              env={"GEOX_WORKER": str(cli.with_name("geox-worker"))},
                              stdout=subprocess.PIPE, timeout=30)
        report = json.loads(proc.stdout)
        equal(proc.returncode, 3 if refuse else 0, f"{verb} {report['diagnostics']}")
        equal(report["ok"], not refuse, verb)
        equal([d["code"] for d in report["diagnostics"]], ["GX-RUN-005"] if refuse else [], verb)
        if refuse and {"rows", "preview", "run", "counts"} & report.keys():
            raise ValueError(f"{verb} exposed a result despite ambiguous order")
        if refuse or verb != "run":
            equal(list(output.parent.iterdir()), [], verb)
        return report

    def test(stages, expected=(), *, reasons=(), filtered=0, limit=1):
        (root / "main.geox").write_text(f"from rows |> {stages}\n", encoding="utf-8")
        plan = invoke("plan")["plan"]
        equal(plan["ir"]["ir_version"], 5, stages)
        equal([u for n in plan["ir"]["nodes"] for u in n["unspecified"]], list(reasons), stages)
        preview = invoke("preview", "--limit", str(limit), refuse=bool(reasons))
        report = invoke("run", "--output", "out/result.json", refuse=bool(reasons))
        if reasons:
            return
        preview = preview["preview"]
        equal(preview["ordered"], True, stages)
        equal(preview["returned"], min(limit, len(expected)), stages)
        equal(preview["partial"], limit < len(expected), stages)
        equal(report["run"]["plan"]["semantic_hash"], plan["semantic_hash"], stages)
        counts = dict(input=len(rows), invalid=0, filtered=filtered, processed=len(rows) - filtered,
                      groups=len(expected), output=len(expected))
        for obj in (report, report["run"], preview):
            equal(obj["counts"], counts, stages)
        for got, want in [(preview["rows"], expected[:limit]),
                          (json.loads(output.read_bytes()), expected)]:
            equal(len(got), len(want), stages)
            for i, (actual, ref) in enumerate(zip(got, want)):
                equal(actual, ref, f"{stages} row {i}")
        output.unlink()

    # Every pair of strings and every pair of booleans appears. Keep all
    # comparison outputs in the sort so the full tuple proof must hold.
    derived = []
    expected = []
    for name, (op, _) in OPS.items():
        derived.extend([f"derive s_{name} = s {op} t", f"derive b_{name} = b {op} c"])
    for row in rows:
        s, t, b, c = (row[key] for key in ("s", "t", "b", "c"))
        result = dict(s=s, t=t, b=b, c=c)
        for name, (_, compare) in OPS.items():
            result[f"s_{name}"] = compare(s.encode(), t.encode())
            result[f"b_{name}"] = compare(b, c)
        expected.append(result)
    expected.sort(key=lambda r: (r["s"].encode(), r["t"].encode(), r["b"], r["c"]))
    keys = ", ".join(expected[0])
    test(" |> ".join([*derived, "select " + keys, "sort " + keys]), expected, limit=997)

    # Reversing the input changes both block boundaries and duplicate positions.
    # The output and even a preview ending within identical rows must agree.
    times = {s: datetime.fromisoformat(s[:-1]) for s in TIMES}
    raw = sorted(rows, key=lambda r: (times[r["stamp"]], not r["b"], r["s"].encode()))
    raw = [dict(s=r["s"], b=r["b"], stamp=times[r["stamp"]].isoformat(timespec="milliseconds") + "Z")
           for r in raw]
    grouped = Counter((r["s"], r["b"]) for r in rows)
    groups = [dict(s=s, b=b, n=n) for (s, b), n in grouped.items()]
    groups.sort(key=lambda r: (r["s"].encode(), not r["b"]), reverse=True)
    aggregate = "summarize n = count() by s, b |> "
    for order in [rows, rows[::-1]]:
        write_rows(root, fmt, order)
        test("select s, b, stamp |> sort stamp, b desc, s", raw)
        test(aggregate + "sort s desc, b", groups, limit=1000)
    test(aggregate + "sort b desc, s |> sort s desc, b", groups, limit=1000)
    # Drop a group key, then sort the complete remaining tuple. Reusing
    # the old key's name for a constant cannot distinguish the two counts.
    projected = "filter b or c |> " + aggregate + "select s, n |> "
    test(projected + "sort s desc, n",
         [dict(s=s, n=n) for s in sorted(STRINGS, key=str.encode, reverse=True)
          for n in (len(STRINGS), 2 * len(STRINGS))], filtered=len(STRINGS) ** 2, limit=1000)
    selected = [r for r in rows if r["c"] and r["b"] and r["s"].encode() < "é".encode()]
    test('filter is_present(optional) |> filter optional > false and s < "é" and reading != reading '
         '|> select s |> sort s', [dict(s=s) for s in sorted((r["s"] for r in selected), key=str.encode)],
         filtered=len(rows) - len(selected))
    for stages, reasons in [
        ("select s, b |> sort s", ["sort_ties"]),
        (aggregate + "sort s, n", ["sort_ties"]),
        (projected + "derive b = false |> sort s, b", ["sort_ties"]),
        ("select s, b |> sort s |> sort s, b", ["sort_ties"]),
        ("select s |> sort s |> filter s > \"A\"", ["order_after_sort"]),
        ("select optional |> sort optional", ["null_placement", "sort_ties"]),
        ("filter optional > false", ["null_operand"]),
        ("select reading |> sort reading", ["nan_comparison", "sort_ties"]),
    ]:
        test(stages, reasons=reasons)
    return len(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="GeoX executable beside its matching geox-worker")
    parser.add_argument("--parquet", action="store_true", help="use Parquet inputs (requires PyArrow)")
    args = parser.parse_args()
    fmt = "parquet" if args.parquet else "csv"
    with tempfile.TemporaryDirectory(prefix="geox-order-") as tmp:
        n = exercise(args.geox.resolve(strict=True), Path(tmp), fmt)
    print(f"Ordering oracle passed for {fmt}, {n} combinations of strings and booleans.")


if __name__ == "__main__":
    main()
