"""Compare GeoX Float64 results with Python binary64 on CSV or Parquet inputs."""

import argparse
import csv
import hashlib
import itertools
import json
import math
import operator
from pathlib import Path
import struct
import subprocess
import sys
import tempfile


OPS = {
    "eq": ("==", operator.eq), "ne": ("!=", operator.ne),
    "lt": ("<", operator.lt), "le": ("<=", operator.le),
    "gt": (">", operator.gt), "ge": (">=", operator.ge),
}
PRESENT = "from pairs\n|> filter is_present(a) and is_present(b)\n"
MANIFEST = """[project]
name = "oracle"
language = "0.1"
[datasets.pairs]
path = "pairs.{format}"
format = "{format}"
[datasets.pairs.schema]
idx = "Int64"
a = "Float64?"
b = "Float64?"
[policy]
read_roots = ["."]
write_roots = ["out"]
network = false
max_input_bytes = 1048576
max_output_rows = 10000
timeout_ms = 10000
"""


def bits(x):
    return struct.pack(">d", x).hex()


# Quiet and signaling NaNs of each sign, with distinct payloads on disk.
NANS = {
    "7ff8000000000001": "NaN", "fff8000000000002": "-nan",
    "7ff0000000000003": "+NAN", "fff0000000000004": "-NaN",
}


def values():
    tiny = math.ulp(0.0)
    return [
        None, -math.inf, -sys.float_info.max, -1.0, -sys.float_info.min,
        -tiny, -0.0, 0.0, tiny, sys.float_info.min, 0.1, 1.0,
        math.nextafter(1.0, math.inf), float(2**53), sys.float_info.max, math.inf,
        *(struct.unpack(">d", bytes.fromhex(word))[0] for word in NANS),
    ]


def csv_value(x):
    if isinstance(x, float):
        return NANS.get(bits(x), "+InFiNiTy" if x == math.inf else repr(x))
    return x


def canonical(x):
    """Independent encoding from spec/plan.md, including Float64 literal bits."""
    if isinstance(x, dict):
        keys = sorted(x.keys() - {"id", "input", "root", "span"})
        return "{" + ",".join(canonical(k) + ":" + canonical(x[k]) for k in keys) + "}"
    if isinstance(x, list):
        return "[" + ",".join(map(canonical, x)) + "]"
    if isinstance(x, float):
        return "f" + bits(x)
    return json.dumps(x, ensure_ascii=False)


def equal(got, want, label):
    # Python alone equates true to 1, and -0.0 to 0.0.
    if json.dumps(got, sort_keys=True) != json.dumps(want, sort_keys=True):
        raise ValueError(f"{label} expected {str(want)[:400]}, got {str(got)[:400]}")


class Project:
    def __init__(self, root, cli, fmt):
        self.root, self.cli, self.fmt = root, cli, fmt
        self.output = root / "out/result.json"
        self.output.parent.mkdir()
        (root / "geox.toml").write_text(MANIFEST.format(format=fmt))

    def write(self, pairs):
        self.size = len(pairs)
        path = self.root / f"pairs.{self.fmt}"
        if self.fmt == "csv":
            with path.open("w", newline="") as stream:
                writer = csv.writer(stream)
                writer.writerow(["idx", "a", "b"])
                writer.writerows((i, csv_value(a), csv_value(b)) for i, (a, b) in enumerate(pairs))
            return

        import pyarrow as pa
        import pyarrow.parquet as pq

        a, b = zip(*pairs)
        table = pa.table({"b": b, "idx": range(self.size), "a": a})
        pq.write_table(table, path, use_dictionary=False, row_group_size=128)
        # A reader converting a NaN to null would invalidate the fixture.
        check = pq.read_table(path)
        for name, column in [("a", a), ("b", b)]:
            for i, (actual, x) in enumerate(zip(check[name].to_pylist(), column)):
                equal(None if actual is None else bits(actual), None if x is None else bits(x),
                      f"Parquet {name} row {i}")

    def invoke(self, verb, *args, error=None):
        result = subprocess.run(
            [self.cli, verb, "main.geox", *args, "--json"], cwd=self.root,
            env={"GEOX_WORKER": str(self.cli.with_name("geox-worker"))},
            stdout=subprocess.PIPE, timeout=30,
        )
        report = json.loads(result.stdout)
        equal(result.returncode, 3 if error == "GX-RUN-005" else 5 if error else 0,
              f"{verb} {report['diagnostics']}")
        equal(report["ok"], error is None, verb)
        equal([d["code"] for d in report["diagnostics"]], [error] if error else [], verb)
        if error and {"counts", "rows", "run", "preview"} & report.keys():
            raise ValueError(f"{verb} exposed results after {error}")
        if error or verb != "run":
            equal(list(self.output.parent.iterdir()), [], verb)
        return report

    def test(self, source, expected=None, *, error=None, unspecified=(), ordered=False):
        (self.root / "main.geox").write_text(source + "\n")
        plan = self.invoke("plan")["plan"]
        ir = plan["ir"]
        equal(ir["ir_version"], 5, source)
        equal(plan["semantic_hash"], "sha256:" + hashlib.sha256(canonical(ir).encode()).hexdigest(),
              "IR semantic hash")
        equal([u for n in ir["nodes"] for u in n["unspecified"]], list(unspecified), source)
        limit = 1 if ordered or error else 1000
        preview = self.invoke("preview", "--limit", str(limit), error=error)
        report = self.invoke("run", "--output", "out/result.json", error=error)
        if error:
            return

        run = report["run"]
        equal(run["plan"]["semantic_hash"], plan["semantic_hash"], source)
        equal(run["versions"]["ir"], ir["ir_version"], source)
        equal(run["versions"]["duckdb"], "v2.0.1", source)
        n = len(expected)
        counts = dict(input=self.size, filtered=self.size - n, invalid=0, processed=n,
                      groups=n, output=n)
        preview = preview["preview"]
        for obj in (report, run, preview):
            equal(obj["counts"], counts, source)
        equal(preview["partial"], n > limit, source)
        equal(preview["returned"], min(n, limit), source)
        equal(preview["ordered"], ordered, source)
        for rows, want in [(preview["rows"], expected[:limit]),
                           (json.loads(self.output.read_bytes()), expected)]:
            if not ordered:
                rows.sort(key=operator.itemgetter("idx"))
            equal(len(rows), len(want), source)
            for row, ref in zip(rows, want):
                equal(row, ref, source)
        self.output.unlink()


def matrix(project):
    pairs = list(itertools.product(values(), repeat=2))
    project.write(pairs)
    present = [(i, a, b) for i, (a, b) in enumerate(pairs) if a is not None and b is not None]
    # Literal operands exercise the prepared parameter protocol, including
    # adjacent doubles, the smallest subnormal and exact Int64 promotion.
    expressions = {name: f"a {op} b" for name, (op, _) in OPS.items()}
    expressions.update(neg="not a <= b", reverse="-b > -a", tiny="a == 5e-324",
                       above="1.0000000000000002 == a", zero="a == -0.0",
                       promoted="9007199254740992 == b")
    source = PRESENT + "".join(f"|> derive {k} = {v}\n" for k, v in expressions.items())
    expected = [
        dict(idx=i, neg=not a <= b, reverse=-b > -a, tiny=a == 5e-324,
             above=a == 1.0000000000000002, zero=a == -0.0, promoted=b == 2**53,
             **{name: compare(a, b) for name, (_, compare) in OPS.items()})
        for i, a, b in present
    ]
    project.test(source + "|> select idx, " + ", ".join(expressions), expected)
    project.test(PRESENT + "|> filter -1.7976931348623157e308 <= a and a <= 1.7976931348623157e308 "
                 "|> select idx, a", [dict(idx=i, a=a) for i, a, _ in present if math.isfinite(a)])
    for op, compare in OPS.values():
        project.test(PRESENT + f"|> filter a {op} b |> summarize n = count() by idx |> sort idx",
                     [dict(idx=i, n=1) for i, a, b in present if compare(a, b)], ordered=True)
    for source, reasons in [
        ("from pairs |> filter is_present(a) and a > 0", ["null_operand"]),
        (PRESENT + "|> summarize n = count() by a", ["nan_comparison"]),
        (PRESENT + "|> sort b", ["nan_comparison", "sort_ties"]),
        (PRESENT + "|> filter a / b > 0", ["float_non_finite"]),
    ]:
        project.test(source, error="GX-RUN-005", unspecified=reasons)
    return len(present)


def late_checks(project):
    # Put failures beyond two 2,048-row worker chunks and the preview prefix.
    good = [(-0.0, 0.0)] * 4097
    project.write(good + [(math.nan, 0.0), (math.inf, 0.0), (-math.inf, 0.0)])
    within = "|> filter a >= -180 and a <= 180 "
    point = "|> derive p = point(a, b) "
    project.test(PRESENT + within + point + "|> summarize n = count() by idx |> sort idx",
                 [dict(idx=i, n=1) for i in range(len(good))], ordered=True)
    project.test(PRESENT + point + within + "|> select idx", error="GX-DATA-001")
    project.test(PRESENT + "|> filter a == a |> select a", error="GX-RUN-001")
    project.test(PRESENT + "|> filter a != a |> select a", error="GX-RUN-001")

    # Even rows rejected by the comparison must satisfy the declared schema.
    manifest = MANIFEST.format(format=project.fmt).replace('a = "Float64?"', 'a = "Float64"')
    (project.root / "geox.toml").write_text(manifest)
    project.write(good + [(None, 0.0)])
    project.test("from pairs |> filter a > 0 |> select idx", error="GX-SCHEMA-002")
    if project.fmt == "csv":
        project.write(good + [("1e999", 0.0)])
        project.test("from pairs |> filter a < 0 |> select idx", error="GX-SCHEMA-002")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="GeoX executable beside its matching geox-worker")
    parser.add_argument("--parquet", action="store_true", help="use Parquet inputs (requires PyArrow)")
    args = parser.parse_args()
    fmt = "parquet" if args.parquet else "csv"
    with tempfile.TemporaryDirectory(prefix="geox-float-") as root:
        project = Project(Path(root), args.geox.resolve(strict=True), fmt)
        count = matrix(project)
        late_checks(project)
    print(f"Float64 oracle passed for {fmt}, {count} non-null pairs and all six comparisons.")


if __name__ == "__main__":
    main()
