"""Check real worker and publication limits using small, compressed Parquet files."""

from collections import Counter
import hashlib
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
# 3,602 divides 64 MiB minus the array overhead and newline. Identical
# records make the expected bytes independent of the worker's row order.
FILE_LIMIT = 64 << 20
FILE_ROWS = 3602
FILE_VALUE = MARKER + '東京\n"'


def record(field, value):
    return json.dumps({field: value}, separators=(",", ":"), ensure_ascii=False).encode()


FILE_FIELD = "x" * ((FILE_LIMIT - 2) // FILE_ROWS - len(record("", FILE_VALUE)) - 1)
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
    overhead = len(record(FIELD, "")) + 1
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
    for name, extra in [("file_fit", ""), ("file_over", "a")]:
        rows = [FILE_VALUE + extra] + [FILE_VALUE] * (FILE_ROWS - 1)
        table = pa.table({FILE_FIELD: rows})
        pq.write_table(table, project / f"{name}.parquet", compression="zstd")


def check_file_boundary(output, metadata):
    # Check every encoded byte without loading another 64 MiB file in Python.
    row = record(FILE_FIELD, FILE_VALUE)
    digest = hashlib.sha256()
    with output.open("rb") as stream:
        for index in range(FILE_ROWS):
            expected = (b"[" if not index else b",") + row
            if stream.read(len(expected)) != expected:
                raise ValueError("wrong encoded record")
            digest.update(expected)
        if stream.read(3) != b"]\n" or stream.tell() != FILE_LIMIT:
            raise ValueError("wrong publication boundary")
        digest.update(b"]\n")
    if metadata["bytes"] != FILE_LIMIT or metadata["hash"] != "sha256:" + digest.hexdigest():
        raise ValueError("wrong publication metadata")


def check_records(records, name):
    extra = int(name == "over")
    if Counter(row[FIELD] for row in records) != Counter(values(extra)):
        raise ValueError("records mismatch")
    if len(json.dumps(records, separators=(",", ":"))) != LIMIT + extra:
        raise ValueError("wrong compact record size")


def rss_counters():
    return dict(rss_samples=0, with_child=0, sampled_rss_sum_kib=None,
                pss_samples=0, pss_with_child=0, sampled_pss_sum_kib=None)


def resident_pages(process):
    fields = (process / "statm").read_bytes().split()
    if len(fields) < 2 or not all(field.isdigit() for field in fields[:2]):
        raise ValueError("invalid resident page count")
    return int(fields[1])


def pss_kib(process):
    lines = (process / "smaps_rollup").read_bytes().splitlines()
    entries = [line.split() for line in lines if line.startswith(b"Pss:")]
    if len(entries) != 1:
        raise ValueError("expected one proportional set size")
    label, value, unit = entries[0]
    if label != b"Pss:" or not value.isdigit() or unit != b"kB":
        raise ValueError("invalid proportional set size")
    return int(value)


def observe_rss(pid, sample, proc=Path("/proc")):
    # The CLI's main thread spawns the only child. Sum resident pages
    # from the same polling interval, counting shared mappings twice.
    parent = proc / str(pid)
    try:
        children = (parent / "task" / str(pid) / "children").read_text(encoding="ascii").split()
        if (str(pid) in children or len(set(children)) != len(children)
                or any(not child.isdecimal() or child.startswith("0") for child in children)):
            return
        processes = [parent, *(proc / child for child in children)]
        pages = sum(resident_pages(p) for p in processes)
    except (OSError, ValueError):
        # Skip incomplete samples if procfs entries are unavailable or a
        # process exits between reads. Keep any earlier observations.
        return
    sample["rss_samples"] += 1
    sample["with_child"] += int(bool(children))
    sample["sampled_rss_sum_kib"] = max(sample["sampled_rss_sum_kib"] or 0, pages * PAGE_KIB)
    # PSS apportions shared pages among mappings. Rollup may be unavailable
    # even when statm works. Keep the RSS sample if any rollup read fails.
    try:
        pss = sum(pss_kib(p) for p in processes)
    except (OSError, ValueError):
        return
    sample["pss_samples"] += 1
    sample["pss_with_child"] += int(bool(children))
    sample["sampled_pss_sum_kib"] = max(sample["sampled_pss_sum_kib"] or 0, pss)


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
        boundary = name in ("file_fit", "file_over")
        field = FILE_FIELD if boundary else FIELD
        count = FILE_ROWS if boundary else ROWS
        (project / "geox.toml").write_text(MANIFEST.format(
            name=name, field=field, size=size, rows=row_limit))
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
            # GX-RUN-006 also covers unrelated failures such as a full disk.
            if name == "file_over" and "64 MiB" not in report["diagnostics"][0]["message"]:
                raise ValueError("expected the encoded file size diagnostic")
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
                    input=count, filtered=0, invalid=0, processed=count, groups=count, output=count):
                raise ValueError("full-result counts mismatch")
            if command == "preview":
                check_records(result.pop("rows"), name)
                if result["returned"] != ROWS or result["partial"] is not False:
                    raise ValueError("expected complete preview")
            else:
                output = out / "result.json"
                if output.stat().st_mode & 0o077:
                    raise ValueError("group or other access to result")
                if boundary:
                    check_file_boundary(output, result["output"])
                else:
                    data = output.read_bytes()
                    if file_limit is not None and len(data) != file_limit:
                        raise ValueError("did not exercise the exact publication limit")
                    check_records(json.loads(data), name)
                output.unlink()
        # Only a successful preview may include values, in the rows removed above.
        if MARKER in json.dumps(report):
            raise ValueError("record disclosed in execution metadata")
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
    # Short positional replies expand when the CLI repeats the property name.
    invoke("file_fit", "run", row_limit=FILE_ROWS)
    invoke("file_over", "run", row_limit=FILE_ROWS, error=(5, "GX-RUN-006", None))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(sys.argv[1]).resolve(strict=True), Path(directory))
