"""Check real worker and publication limits using small, compressed Parquet files."""

from collections import Counter
import json
from multiprocessing import Process
from pathlib import Path
import runpy
import sys
import tempfile

# The Linux wait4 harness accounts for the CLI and the worker it reaps.
measure = runpy.run_path(str(Path(__file__).resolve().parents[1] / "benchmarks/weather.py"))["measure"]
LIMIT = 4 << 20
ROWS = 256
FIELD = "reading_" + "x" * 64
MARKER = "synthetic_private_value"
MANIFEST = """[project]
name = "limits"
language = "0.1"
[datasets.samples]
path = "{name}.parquet"
format = "parquet"
[datasets.samples.schema]
{field} = "String"
[policy]
read_roots = ["."]
write_roots = ["out"]
network = false
max_input_bytes = {size}
max_output_rows = {rows}
timeout_ms = 15000
"""


def values(extra):
    # A compact JSON array contains a leading bracket and one record plus
    # one delimiter per row. Only the first row changes at the boundary.
    overhead = len(json.dumps({FIELD: ""}, separators=(",", ":"))) + 1
    width = LIMIT // ROWS - overhead
    value = MARKER.ljust(width, "a")
    return [MARKER.ljust(width - 1 + extra, "a")] + [value] * (ROWS - 1)


def generate(project):
    import pyarrow as pa
    import pyarrow.parquet as pq

    for name, extra in [("fit", 0), ("over", 1), ("reply", 32768)]:
        path = project / f"{name}.parquet"
        table = pa.table({FIELD: values(extra)})
        pq.write_table(table, path, compression="zstd", use_dictionary=False, row_group_size=64)
        if path.stat().st_size >= LIMIT // 10:
            raise ValueError("expected compressed input")


def check(cli, project):
    # Keep the Arrow runtime and its allocations outside the measured jobs.
    writer = Process(target=generate, args=(project,))
    writer.start()
    writer.join()
    if writer.exitcode:
        raise RuntimeError("fixture generation failed")
    (project / "main.geox").write_text("from samples\n")
    out = project / "out"
    out.mkdir()

    def invoke(name, command, *, row_limit=ROWS, prefix=ROWS, error=None):
        size = (project / f"{name}.parquet").stat().st_size
        (project / "geox.toml").write_text(MANIFEST.format(
            name=name, field=FIELD, size=size, rows=row_limit))
        args = ["--limit", str(prefix)] if command == "preview" else ["--output", "out/result.json"]
        sample = dict(case=name, command=command, input_bytes=size, row_limit=row_limit)
        raw = measure([cli, command, "main.geox", *args, "--json"], project, sample,
                      {"GEOX_WORKER": str(cli.with_name("geox-worker"))})
        report = json.loads(raw)
        if sample["exit_code"] != (6 if error else 0) or report["ok"] is not (error is None):
            raise ValueError(f"unexpected outcome for {sample}")
        if (error or command == "preview") and list(out.iterdir()):
            raise ValueError("unexpected publication")
        if error:
            code, expected = error
            diagnostics = [(d["code"], d.get("expected")) for d in report["diagnostics"]]
            if diagnostics != [(code, expected)]:
                raise ValueError(f"wrong limit diagnostic for {sample}")
            if MARKER.encode() in raw or {"counts", "rows", "run", "preview"} & report.keys():
                raise ValueError("failed job disclosed results")
        else:
            result = report[command]
            policy = result["policy"]
            if (policy["max_input_bytes"] != size or policy["max_output_rows"] != row_limit
                    or policy["network"] is not False):
                raise ValueError("effective policy mismatch")
            if report["diagnostics"] or result["counts"] != dict(
                    input=ROWS, filtered=0, invalid=0, processed=ROWS, groups=ROWS, output=ROWS):
                raise ValueError("full-result counts mismatch")
            if command == "preview":
                records = result["rows"]
                if result["returned"] != ROWS or result["partial"] is not False:
                    raise ValueError("expected complete preview")
            else:
                output = out / "result.json"
                records = json.loads(output.read_bytes())
                output.unlink()
            extra = int(name == "over")
            if Counter(row[FIELD] for row in records) != Counter(values(extra)):
                raise ValueError("records mismatch")
            if len(json.dumps(records, separators=(",", ":"))) != LIMIT + extra:
                raise ValueError("wrong compact record size")
        print(json.dumps(sample, sort_keys=True))

    invoke("fit", "preview")
    invoke("over", "preview", error=("GX-RUN-004", {"max_preview_bytes": LIMIT}))
    invoke("reply", "preview", error=("GX-RUN-004", {"max_reply_bytes": LIMIT}))
    for command in ("run", "preview"):
        invoke("over", command, row_limit=ROWS - 1, prefix=1,
               error=("GX-RUN-003", {"max_output_rows": ROWS - 1}))
    invoke("over", "run")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(sys.argv[1]).resolve(strict=True), Path(directory))
