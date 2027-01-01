"""Check real worker and publication limits using small, compressed Parquet files."""

from collections import Counter
import json
from multiprocessing import Process
import os
from pathlib import Path
import runpy
import sys
import tempfile

# The Linux wait4 harness accounts for the CLI and the worker it reaps.
measure = runpy.run_path(str(Path(__file__).resolve().parents[1] / "benchmarks/weather.py"))["measure"]
LIMIT = 4 << 20
PAGE_KIB = os.sysconf("SC_PAGE_SIZE") // 1024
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

    for name, extra in [("fit", 0), ("over", 1), ("reply", 32768), ("late_null", 0)]:
        path = project / f"{name}.parquet"
        records = values(extra)
        if name == "late_null":
            records[-1] = None
        table = pa.table({FIELD: records})
        pq.write_table(table, path, compression="zstd", use_dictionary=False, row_group_size=64)
        if path.stat().st_size >= LIMIT // 10:
            raise ValueError("expected compressed input")


def rss_counters():
    return dict(rss_samples=0, with_child=0, sampled_rss_sum_kib=None)


def observe_rss(pid, sample, proc=Path("/proc")):
    # The CLI's main thread spawns the only child. Sum resident pages
    # from the same polling interval, counting shared mappings twice.
    parent = proc / str(pid)
    try:
        children = (parent / "task" / str(pid) / "children").read_text().split()
        pages = int((parent / "statm").read_text().split()[1])
        for child in children:
            pages += int((proc / child / "statm").read_text().split()[1])
    except (FileNotFoundError, ProcessLookupError, PermissionError):
        # Skip incomplete samples if procfs entries are unavailable or a
        # process exits between reads. Keep any earlier observations.
        return
    sample["rss_samples"] += 1
    sample["with_child"] += int(bool(children))
    sample["sampled_rss_sum_kib"] = max(sample["sampled_rss_sum_kib"] or 0, pages * PAGE_KIB)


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

    def invoke(name, command, *, row_limit=ROWS, prefix=ROWS, error=None, file_limit=None):
        size = (project / f"{name}.parquet").stat().st_size
        (project / "geox.toml").write_text(MANIFEST.format(
            name=name, field=FIELD, size=size, rows=row_limit))
        args = ["--limit", str(prefix)] if command == "preview" else ["--output", "out/result.json"]
        sample = dict(case=name, command=command, input_bytes=size, row_limit=row_limit,
                      **rss_counters())
        argv = [cli, command, "main.geox", *args, "--json"]
        if file_limit is not None:
            sample["rlimit_fsize"] = file_limit
            argv = ["/usr/bin/prlimit", f"--fsize={file_limit}:{file_limit}", "--", *argv]
        with tempfile.TemporaryFile() as stderr:
            raw = measure(argv, project, sample, {"GEOX_WORKER": str(cli.with_name("geox-worker"))},
                          observe=lambda pid: observe_rss(pid, sample), stderr=stderr)
            if stderr.tell():
                raise ValueError(f"unexpected stderr for {sample}")
        report = json.loads(raw)
        expected_exit = error[0] if error else 0
        if sample["exit_code"] != expected_exit or report["ok"] is not (error is None):
            raise ValueError(f"unexpected outcome for {sample}")
        if (error or command == "preview") and list(out.iterdir()):
            raise ValueError("unexpected publication")
        if error:
            _, code, expected = error
            # A crashed worker can also give GX-RUN-001, with an exit status
            # in actual. Require a handled failure without that metadata.
            diagnostics = [(d["code"], d["expected"], d["actual"]) for d in report["diagnostics"]]
            if diagnostics != [(code, expected, None)]:
                raise ValueError(f"wrong limit diagnostic for {sample}")
            sample["diagnostic"] = code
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
                if output.stat().st_mode & 0o077:
                    raise ValueError("group or other access to result")
                data = output.read_bytes()
                if file_limit is not None and len(data) != file_limit:
                    raise ValueError("did not exercise the exact publication limit")
                records = json.loads(data)
                output.unlink()
            extra = int(name == "over")
            if Counter(row[FIELD] for row in records) != Counter(values(extra)):
                raise ValueError("records mismatch")
            if len(json.dumps(records, separators=(",", ":"))) != LIMIT + extra:
                raise ValueError("wrong compact record size")
        print(json.dumps(sample, sort_keys=True))

    invoke("fit", "preview")
    invoke("over", "preview", error=(6, "GX-RUN-004", {"max_preview_bytes": LIMIT}))
    invoke("reply", "preview", error=(6, "GX-RUN-004", {"max_reply_bytes": LIMIT}))
    for command in ("run", "preview"):
        invoke("over", command, row_limit=ROWS - 1, prefix=1,
               error=(6, "GX-RUN-003", {"max_output_rows": ROWS - 1}))
        invoke("late_null", command, prefix=1, error=(
            5, "GX-SCHEMA-002", {"columns": [{"name": FIELD, "type": "String"}]}))
    invoke("over", "run")
    # Inherited operator limits can cut a snapshot or the final staged
    # file short, independently of the manifest limits. Include the newline.
    for command in ("run", "preview"):
        invoke("fit", command, file_limit=(project / "fit.parquet").stat().st_size - 1,
               error=(5, "GX-RUN-001", None))
    invoke("fit", "run", file_limit=LIMIT, error=(5, "GX-RUN-006", None))
    invoke("fit", "run", file_limit=LIMIT + 1)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(sys.argv[1]).resolve(strict=True), Path(directory))
