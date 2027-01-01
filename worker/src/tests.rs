//! Tests on the real DuckDB library.

mod distance;
mod float_comparison;
mod geoparquet;
mod hierarchy;
mod lockdown;
mod ordering;
mod probe;
mod staging;

use std::fs;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use geox::job::{
    Column, ColumnType, Failure, Input, InputFormat, Job, OutputColumn, Query, Reply, JOB_VERSION,
};
use serde_json::{json, Value};

use crate::engine::Engine;
use crate::fault::{Fault, Outcome};
use crate::functions::{cell, degrees};
use crate::{read_job, run};

const MEMORY: u64 = 1 << 30;

/// A folder that is removed at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "geox-worker-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let root = fs::canonicalize(std::env::temp_dir()).unwrap();
        let path = root.join(name);
        fs::create_dir(&path).unwrap();
        Folder(path)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) -> String {
        let path = self.path(name);
        fs::write(&path, content).unwrap();
        path
    }

    /// Lets an unlocked DuckDB write the rows of `select` as Parquet.
    fn parquet(&self, name: &str, select: &str) -> String {
        let path = self.path(name);
        let engine = Engine::open(MEMORY).unwrap();
        engine
            .execute(&format!("COPY ({select}) TO '{path}' (FORMAT parquet)"))
            .unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/first-run")
        .join(name);
    let path = fs::canonicalize(path).unwrap();
    path.to_str().unwrap().to_owned()
}

fn columns(columns: &[(&str, ColumnType)]) -> Vec<Column> {
    columns
        .iter()
        .map(|(name, ty)| Column {
            name: (*name).to_owned(),
            ty: *ty,
        })
        .collect()
}

fn job(path: String, declared: &[(&str, ColumnType)], sql: &str, output: &[&str]) -> Job {
    let format = if path.ends_with(".parquet") {
        InputFormat::Parquet
    } else {
        InputFormat::Csv
    };
    Job {
        version: JOB_VERSION,
        zone_scan_for: None,
        input: Input {
            path,
            format,
            inherited_fd: None,
            snapshot_fd: None,
        },
        query: Query {
            parameters: Vec::new(),
            join: None,
            input_columns: columns(declared),
            sql: sql.to_owned(),
            processed_sql: "SELECT count(*) FROM input".to_owned(),
            groups_sql: None,
            output: output
                .iter()
                .map(|name| OutputColumn {
                    name: (*name).to_owned(),
                    json: false,
                    storage: None,
                    nullable: false,
                })
                .collect(),
        },
        max_input_bytes: u64::MAX,
        max_rows: 100_000,
        preview_limit: None,
        memory_limit_bytes: MEMORY,
    }
}

/// The program of `fixtures/first-run/main.geox`.
fn first_run(input: &str) -> Job {
    const GROUPS: &str =
        "SELECT geox_h3(geox_degrees(lat, 90), geox_degrees(lon, 180), 2) AS cell, \
         count(*) AS events FROM input AS t(lon, lat) \
         WHERE lon IS NOT NULL AND lat IS NOT NULL GROUP BY cell";
    let mut job = job(
        fixture(input),
        &[("lon", ColumnType::Float64), ("lat", ColumnType::Float64)],
        &format!("SELECT printf('%x', cell), events FROM ({GROUPS}) ORDER BY cell"),
        &["cell", "events"],
    );
    job.query.processed_sql =
        "SELECT count(*) FROM input WHERE c1 IS NOT NULL AND c2 IS NOT NULL".to_owned();
    job.query.groups_sql = Some(format!("SELECT count(*) FROM ({GROUPS})"));
    job
}

fn compile_pings(source: &str) -> Job {
    let mut job = first_run("pings.csv");
    job.query = compile_query(Path::new(&fixture("geox.toml")), source);
    job
}

fn compile_query(path: &Path, source: &str) -> Query {
    let manifest = geox::manifest::load(path).unwrap();
    let program = geox::syntax::parser::parse(source, "main.geox").unwrap();
    let program = geox::semantics::check(&program, &manifest, "main.geox").unwrap();
    let ir = geox::ir::lower(&program, &manifest, "main.geox").unwrap();
    geox::sql::compile(&ir).unwrap()
}

/// Model the descriptor handoff for these in-process tests. The worker still
/// validates and reopens the descriptor, exactly as it does after exec.
fn run_fixture(job: &Job) -> Outcome<Reply> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(&job.input.path)
        .map_err(|error| Fault::engine(error.to_string()))?;
    let mut request = read_job(serde_json::to_vec(job).unwrap().as_slice())?;
    request.input.inherited_fd = Some(file.as_raw_fd());
    request.input.path = format!("/proc/self/fd/{}", file.as_raw_fd());
    let _snapshot = snapshot(&mut request);
    run::run(&request)
}

fn snapshot(job: &mut Job) -> fs::File {
    let flags = libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING | libc::MFD_NOEXEC_SEAL;
    // SAFETY: a valid name and flags yield a fresh descriptor on success.
    let fd = unsafe { libc::memfd_create(c"geox-test".as_ptr(), flags) };
    assert!(fd >= 3);
    job.input.snapshot_fd = Some(fd);
    // SAFETY: ownership of the newly created fd is transferred once.
    unsafe { fs::File::from_raw_fd(fd) }
}

fn rows(job: &Job) -> Outcome<Value> {
    match run_fixture(job)? {
        Reply::Done { rows, .. } => Ok(json!(rows)),
        Reply::Zones { .. } => panic!("unexpected zone input"),
        Reply::Failed { failure, message } => Err(Fault { failure, message }),
    }
}

fn failure(job: &Job) -> (Failure, String) {
    match rows(job) {
        Ok(rows) => panic!("the job succeeded with {rows}"),
        Err(fault) => (fault.failure, fault.message),
    }
}

/// Reads one declared column and returns its values.
fn read(path: String, name: &str, ty: ColumnType) -> Outcome<Value> {
    let rows = rows(&job(
        path,
        &[(name, ty)],
        "SELECT c1 FROM input",
        &["value"],
    ))?;
    let values = rows.as_array().unwrap().iter().map(|row| row[0].clone());
    Ok(values.collect())
}

fn read_csv_value(ty: ColumnType, field: &str) -> Outcome<Value> {
    let folder = Folder::new();
    // The second column keeps a line with an empty field from being blank.
    let path = folder.write("input.csv", format!("a,other\n{field},1\n"));
    read(path, "a", ty).map(|values| values[0].clone())
}

#[test]
fn fixtures_give_the_expected_rows_and_counts() {
    for (input, expected, counts) in [
        ("pings.csv", "expected.json", (3, 2, Some(1))),
        ("reordered.csv", "expected.json", (3, 2, Some(1))),
        ("pings.parquet", "expected.json", (3, 2, Some(1))),
        (
            "multi-cell.csv",
            "multi-cell.expected.json",
            (4, 3, Some(2)),
        ),
    ] {
        let expected: Value =
            serde_json::from_str(&fs::read_to_string(fixture(expected)).unwrap()).unwrap();
        let Reply::Done {
            provenance,
            rows,
            output_rows,
            input_rows,
            processed_rows,
            groups,
            join: _,
        } = run_fixture(&first_run(input)).unwrap()
        else {
            panic!("{input} failed")
        };
        let records: Value = rows
            .iter()
            .map(|row| json!({"cell": row[0], "events": row[1]}))
            .collect();
        assert_eq!(records, expected, "{input}");
        assert_eq!(rows.len() as u64, output_rows);
        assert_eq!((input_rows, processed_rows, groups), counts, "{input}");
        let bytes = fs::read(fixture(input)).unwrap();
        assert_eq!(provenance.input_bytes, bytes.len() as u64);
        assert_eq!(provenance.input_hash, geox::digest::bytes(&bytes));
        assert_eq!(provenance.worker, env!("CARGO_PKG_VERSION"));
        assert_eq!(provenance.duckdb, "v2.0.1");
        let pin = format!("h3o = {{ version = \"={}\"", provenance.h3o);
        assert!(include_str!("../Cargo.toml").contains(&pin));
    }
}

#[test]
fn a_latitude_of_91_is_a_coordinate_failure() {
    let (kind, message) = failure(&first_run("invalid-coordinate.csv"));
    assert_eq!(kind, Failure::Coordinate);
    assert_eq!(message, "the coordinate 91 is outside -90 to 90 degrees");
}

#[test]
fn duplicate_headers_are_refused() {
    let (kind, message) = failure(&first_run("duplicate-header.csv"));
    assert_eq!(kind, Failure::DuplicateHeader);
    assert!(message.contains("\"lon\""), "{message}");

    let folder = Folder::new();
    for header in ["a,b,b", "\"a\",a", "\u{feff}a,a"] {
        let path = folder.write("input.csv", format!("{header}\n"));
        let fault = read(path, "a", ColumnType::String).unwrap_err();
        assert_eq!(fault.failure, Failure::DuplicateHeader, "{header}");
    }

    // DuckDB cannot write such a Parquet file, so one of two names is patched.
    let path = folder.parquet("input.parquet", "SELECT 1::DOUBLE AS lon, 2::DOUBLE AS lox");
    let mut bytes = fs::read(&path).unwrap();
    for start in 0..bytes.len() - 2 {
        if &bytes[start..start + 3] == b"lox" {
            bytes[start + 2] = b'n';
        }
    }
    fs::write(&path, bytes).unwrap();
    let fault = read(path, "lon", ColumnType::Float64).unwrap_err();
    assert_eq!(fault.failure, Failure::DuplicateHeader);
}

#[test]
fn a_declared_column_must_exist_under_its_exact_name() {
    let folder = Folder::new();
    let csv = folder.write("input.csv", "LON,\"q\"\"x, y\"\n1,2\n");
    let nested = folder.parquet(
        "input.parquet",
        "SELECT {'lon': 1.0::DOUBLE} AS s, 2 AS LON",
    );
    for path in [&csv, &nested] {
        let fault = read(path.clone(), "lon", ColumnType::Float64).unwrap_err();
        assert_eq!(fault.failure, Failure::Schema);
        assert_eq!(fault.message, "the input has no column named \"lon\"");
        let found = read(path.clone(), "LON", ColumnType::Int64).unwrap();
        assert_eq!(found[0], if *path == csv { json!(1) } else { json!(2) });
    }
    let quoted = read(csv, "q\"x, y", ColumnType::Int64);
    assert_eq!(quoted.unwrap(), json!([2]));

    let empty = folder.write("empty.csv", "");
    let fault = read(empty, "lon", ColumnType::Float64).unwrap_err();
    assert_eq!(fault.failure, Failure::Schema);
}

#[test]
fn columns_that_differ_only_in_case_stay_apart() {
    let folder = Folder::new();
    let csv = folder.write("input.csv", "lon,LON\n1,2\n");
    let parquet = folder.parquet("input.parquet", "SELECT 1 AS lon, 2 AS lox");
    let mut bytes = fs::read(&parquet).unwrap();
    for start in 0..bytes.len() - 2 {
        if &bytes[start..start + 3] == b"lox" {
            bytes[start..start + 3].copy_from_slice(b"LON");
        }
    }
    fs::write(&parquet, bytes).unwrap();
    for path in [csv, parquet] {
        assert_eq!(
            read(path.clone(), "lon", ColumnType::Int64).unwrap(),
            json!([1])
        );
        assert_eq!(
            read(path.clone(), "LON", ColumnType::Int64).unwrap(),
            json!([2])
        );
        let both = [("LON", ColumnType::Int64), ("lon", ColumnType::Int64)];
        let found = rows(&job(
            path,
            &both,
            "SELECT c1, c2 FROM input",
            &["LON", "lon"],
        ));
        assert_eq!(found.unwrap(), json!([[2, 1]]));
    }
}

#[test]
fn csv_values_convert_only_when_they_fit() {
    use ColumnType::{Bool, Float64, Int64, String};
    for (ty, field, expected) in [
        (Int64, "-7", json!(-7)),
        (Int64, "+7", json!(7)),
        (Int64, "007", json!(7)),
        (Int64, "9223372036854775807", json!(i64::MAX)),
        (Int64, "-9223372036854775808", json!(i64::MIN)),
        (Int64, "\"7\"", json!(7)),
        (Int64, "", Value::Null),
        (Int64, "\"\"", Value::Null),
        (Float64, "40", json!(40.0)),
        (Float64, "-.5", json!(-0.5)),
        (Float64, "5.", json!(5.0)),
        (Float64, "1e3", json!(1000.0)),
        (Float64, "0.1", json!(0.1)),
        (Float64, "", Value::Null),
        (Bool, "true", json!(true)),
        (Bool, "False", json!(false)),
        (Bool, "", Value::Null),
        (String, " a ", json!(" a ")),
        (String, "é", json!("é")),
        (String, "\"a \"\"b\"\",\r\nc\"", json!("a \"b\",\r\nc")),
        (String, "NULL", json!("NULL")),
        (String, "", Value::Null),
        (String, "\"\"", json!("")),
    ] {
        let found = read_csv_value(ty, field).unwrap_or_else(|fault| panic!("{field}: {fault:?}"));
        assert_eq!(found, expected, "{ty:?} {field}");
    }
    for (ty, field) in [
        (Int64, "1.5"),
        (Int64, "1.0"),
        (Int64, "1e3"),
        (Int64, " 7"),
        (Int64, "0x1F"),
        (Int64, "1_000"),
        (Int64, "9223372036854775808"),
        (Int64, "true"),
        (Float64, "abc"),
        (Float64, " 1"),
        (Float64, "1_000"),
        (Float64, "1e999"),
        (Float64, "\"1,5\""),
        (Float64, "NA"),
        (Bool, "yes"),
        (Bool, "1"),
        (Bool, "t"),
    ] {
        let fault = read_csv_value(ty, field).unwrap_err();
        assert_eq!(fault.failure, Failure::Schema, "{ty:?} {field}");
        assert!(fault.message.contains("\"a\""), "{}", fault.message);
    }
}

#[test]
fn malformed_csv_is_an_engine_failure() {
    let folder = Folder::new();
    for content in [
        &b"a,b\n1\n"[..],
        b"a,b\n1,2,3\n",
        b"a,b\n1,\"open\n",
        b"a,b\n1,\xff\n",
        b"a,b\r1,2\r",
        b"a,\xff\n1,2\n",
        b"\"a,b\n1,2\n",
        b"\"a\"x,b\n1,2\n",
    ] {
        let path = folder.write("input.csv", content);
        let declared = [("a", ColumnType::Int64), ("b", ColumnType::String)];
        let (kind, message) = failure(&job(path, &declared, "SELECT c1 FROM input", &["a"]));
        assert_eq!(kind, Failure::Engine, "{content:?}: {message}");
        assert!(!message.contains("Possible"), "{message}");
    }
}

#[test]
fn parquet_types_widen_but_never_lose_a_value() {
    use ColumnType::{Bool, Float64, Int64, String};
    let folder = Folder::new();
    let read = |value: &str, ty| {
        let path = folder.parquet("input.parquet", &format!("SELECT {value} AS a"));
        read(path, "a", ty)
    };
    for (value, ty, expected) in [
        ("0.5::FLOAT", Float64, json!([0.5])),
        ("7::INTEGER", Float64, json!([7.0])),
        ("4294967295::UINTEGER", Int64, json!([4_294_967_295_u32])),
        ("NULL::DOUBLE", Float64, json!([null])),
        ("true", Bool, json!([true])),
        ("''", String, json!([""])),
    ] {
        assert_eq!(read(value, ty).unwrap(), expected, "{value}");
    }
    for (value, ty) in [
        ("1.0::DOUBLE", Int64),
        ("1::BIGINT", Float64),
        ("1::UBIGINT", Int64),
        ("1.5::DECIMAL(5,2)", Float64),
        ("1", Bool),
        ("'1'", Int64),
        ("1", String),
        ("'a'::BLOB", String),
        ("DATE '2027-01-01'", String),
        ("[1]", Int64),
    ] {
        let fault = read(value, ty).unwrap_err();
        assert_eq!(fault.failure, Failure::Schema, "{value}: {}", fault.message);
    }
    let path = folder.write("input.parquet", "not a parquet file");
    let fault = super::tests::read(path, "a", Int64).unwrap_err();
    assert_eq!(fault.failure, Failure::Engine);
}

#[test]
fn the_input_path_is_one_literal_file() {
    let folder = Folder::new();
    folder.write("ab.csv", "a\n1\n");
    let fault = read(folder.path("*.csv"), "a", ColumnType::Int64).unwrap_err();
    assert_eq!(fault.failure, Failure::Engine);
    for name in ["*.csv", "[a]b's.csv", "x.csv.gz", "a b.csv"] {
        let path = folder.write(name, "a\n2\n");
        assert_eq!(
            read(path, "a", ColumnType::Int64).unwrap(),
            json!([2]),
            "{name}"
        );
    }
    std::os::unix::fs::symlink(folder.path("ab.csv"), folder.path("link.csv")).unwrap();
    for path in [
        folder.path("link.csv"),
        folder.path(""),
        folder.path("none.csv"),
    ] {
        let fault = read(path.clone(), "a", ColumnType::Int64).unwrap_err();
        assert_eq!(fault.failure, Failure::Engine, "{path}");
    }
}

#[test]
fn the_lockdown_refuses_files_extensions_and_settings() {
    let folder = Folder::new();
    let input = folder.write("input.csv", "a\n1\n");
    let output = folder.path("output.csv");
    let read = format!("SELECT content FROM read_text('{input}')");
    let write = format!("COPY (SELECT 1) TO '{output}' (USE_TMP_FILE false)");

    // Both work before the lockdown, so their refusal below means something.
    let engine = Engine::open(MEMORY).unwrap();
    engine.execute(&read).unwrap();
    engine.execute(&write).unwrap();
    fs::remove_file(&output).unwrap();

    engine.lock_down().unwrap();
    for sql in [
        read,
        write,
        format!("COPY (SELECT 1) TO '{input}' (USE_TMP_FILE false)"),
        format!("SELECT * FROM '{input}'"),
        format!("SELECT * FROM read_csv('{input}')"),
        format!("SELECT * FROM glob('{}')", folder.path("*")),
        format!("ATTACH '{}'", folder.path("new.db")),
        format!("LOAD '{}'", folder.path("some.duckdb_extension")),
        "SET memory_limit = '4GB'".to_owned(),
        "SET default_collation = 'nocase'".to_owned(),
        "RESET default_collation".to_owned(),
        "SET enable_external_access = true".to_owned(),
        "RESET disabled_filesystems".to_owned(),
        "SET lock_configuration = false".to_owned(),
    ] {
        assert!(engine.execute(&sql).is_err(), "{sql}");
    }
    assert_eq!(fs::read_to_string(&input).unwrap(), "a\n1\n");
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    engine.execute("SELECT 1").unwrap();
}

#[test]
fn a_job_runs_locked_and_only_select_statements() {
    let mut job = first_run("pings.csv");
    let path = job.input.path.clone();
    for sql in [
        format!("SELECT content, 1::BIGINT FROM read_text('{path}')"),
        "SELECT 'a', 1::BIGINT; SELECT 'a', 2::BIGINT".to_owned(),
        "DROP TABLE input".to_owned(),
        "SELECT 'a\0', 1::BIGINT".to_owned(),
        String::new(),
    ] {
        job.query.sql = sql;
        assert_eq!(failure(&job).0, Failure::Engine, "{}", job.query.sql);
    }
}

#[test]
fn the_worker_never_accepts_an_input_filename_instead_of_a_descriptor() {
    let mut job = first_run("pings.csv");
    for fd in [None, Some(-1), Some(0), Some(1), Some(2), Some(3)] {
        job.input.inherited_fd = fd;
        assert_eq!(run::run(&job).unwrap_err().failure, Failure::Engine);
    }
}

#[test]
fn a_pinned_input_survives_replacement_of_its_path() {
    use std::os::unix::fs::FileExt;

    let folder = Folder::new();
    let path = folder.write("pings.csv", "lon,lat\n40,45\n");
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(&path)
        .unwrap();
    let mut job = first_run("pings.csv");
    job.input.inherited_fd = Some(file.as_raw_fd());
    job.input.path = format!("/proc/self/fd/{}", file.as_raw_fd());
    let copy = snapshot(&mut job);
    fs::rename(folder.write("replacement", "lon,lat\n40,91\n"), &path).unwrap();
    let Reply::Done {
        rows, provenance, ..
    } = run::run(&job).unwrap()
    else {
        panic!("expected the originally pinned input");
    };
    assert_eq!(json!(rows), json!([["822d57fffffffff", 1]]));
    let original = b"lon,lat\n40,45\n";
    assert_eq!(provenance.input_hash, geox::digest::bytes(original));
    let mut bytes = [0; 14];
    copy.read_exact_at(&mut bytes, 0).unwrap();
    assert_eq!(&bytes, original);
    for result in [
        copy.write_at(b"X", 0).map(|_| ()),
        copy.set_len(0),
        copy.set_len(100),
    ] {
        assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::EPERM));
    }
}

#[test]
fn the_worker_requires_a_fresh_snapshot_and_checks_the_input_bound_first() {
    use std::io::Write;

    let mut job = first_run("pings.csv");
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(&job.input.path)
        .unwrap();
    job.input.inherited_fd = Some(file.as_raw_fd());
    job.input.path = format!("/proc/self/fd/{}", file.as_raw_fd());
    for fd in [None, job.input.inherited_fd, Some(1)] {
        job.input.snapshot_fd = fd;
        assert_eq!(run::run(&job).unwrap_err().failure, Failure::Engine);
    }
    let mut copy = snapshot(&mut job);
    job.max_input_bytes = 1;
    assert!(matches!(
        run::run(&job).unwrap_err().failure,
        Failure::InputSize { .. }
    ));
    assert_eq!(copy.metadata().unwrap().len(), 0);
    job.max_input_bytes = 1024;
    copy.write_all(b"old").unwrap();
    assert_eq!(run::run(&job).unwrap_err().failure, Failure::Engine);
    assert_eq!(copy.metadata().unwrap().len(), 3);
}

#[test]
fn the_input_size_limit_applies_to_the_opened_file_before_reading_it() {
    for name in ["pings.csv", "pings.parquet"] {
        let mut job = first_run(name);
        let bytes = fs::metadata(&job.input.path).unwrap().len();
        job.max_input_bytes = bytes;
        assert_eq!(rows(&job).unwrap(), json!([["822d57fffffffff", 2]]));
        job.max_input_bytes = bytes - 1;
        assert_eq!(failure(&job).0, Failure::InputSize { bytes });
    }

    // Replace a file that fit when the parent prepared the job. Even a bad
    // header or Parquet footer must go unread if the new file is too large.
    let folder = Folder::new();
    for name in ["input.csv", "input.parquet"] {
        let path = folder.write(name, "x");
        let mut job = job(
            path,
            &[("x", ColumnType::Int64)],
            "SELECT c1 FROM input",
            &["x"],
        );
        job.max_input_bytes = 1;
        fs::rename(folder.write("replacement", "x,x\n"), &job.input.path).unwrap();
        assert_eq!(failure(&job).0, Failure::InputSize { bytes: 4 });
    }
}

#[test]
fn the_row_limit_is_exact() {
    let mut job = first_run("multi-cell.csv");
    job.max_rows = 2;
    assert!(rows(&job).is_ok());
    job.max_rows = 1;
    assert_eq!(failure(&job).0, Failure::RowLimit);

    // A result that would never end is stopped early.
    job.query.sql = "SELECT 'a', i FROM range(1000000000000) t(i)".to_owned();
    job.max_rows = 5000;
    assert_eq!(failure(&job).0, Failure::RowLimit);
}

#[test]
fn the_memory_limit_covers_the_engine_and_the_result() {
    let mut job = first_run("pings.csv");
    job.max_rows = u64::MAX;
    job.memory_limit_bytes = 64 << 20;
    job.query.sql = "SELECT 'a', len(list(i)) FROM range(1000000000) t(i)".to_owned();
    let (kind, message) = failure(&job);
    assert_eq!(kind, Failure::Memory, "{message}");
    job.query.sql = "SELECT 'a', i FROM range(1000000000) t(i)".to_owned();
    let (kind, message) = failure(&job);
    assert_eq!(kind, Failure::Memory, "{message}");
    job.memory_limit_bytes = 0;
    assert_eq!(failure(&job).0, Failure::Engine);
}

#[test]
fn results_keep_their_types_and_order() {
    let mut job = job(
        fixture("pings.csv"),
        &[("lat", ColumnType::Float64)],
        "SELECT i, i / 2, i % 2 = 0, CASE WHEN i % 3 > 0 THEN repeat('é', i::INTEGER % 20) END, \
         '{\"at\": [' || i || ', null]}' FROM range(5000) t(i) ORDER BY i DESC",
        &["int", "float", "bool", "text", "json"],
    );
    job.query.output[4].json = true;
    let rows = rows(&job).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 5000);
    for (row, i) in rows.as_array().unwrap().iter().zip((0..5000_usize).rev()) {
        let text = (i % 3 > 0).then(|| "é".repeat(i % 20));
        let expected = json!([i, i as f64 / 2.0, i % 2 == 0, text, {"at": [i, null]}]);
        assert_eq!(*row, expected);
    }
}

#[test]
fn doubles_stay_exact_from_the_input_to_the_reply() {
    let folder = Folder::new();
    // Neighbors of common values, extremes and a value that a fast parser misses.
    let mut numbers = vec![
        0.1,
        139.691_706_f64.next_up(),
        f64::MAX,
        f64::MIN_POSITIVE,
        5e-324,
        -0.0,
        1.0 / 3.0,
        122.416_294_033_786_58,
    ];
    let mut bits = 1_u64;
    while numbers.len() < 2000 {
        // Knuth's MMIX generator gives arbitrary bit patterns.
        bits = bits
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        numbers.extend(Some(f64::from_bits(bits)).filter(|number| number.is_finite()));
    }
    let lines: String = numbers
        .iter()
        .map(|number| format!("{number:e}\n"))
        .collect();
    let mut job = job(
        folder.write("input.csv", format!("a\n{lines}")),
        &[("a", ColumnType::Float64)],
        "SELECT c1, '[' || c1::VARCHAR || ']' FROM input",
        &["plain", "json"],
    );
    job.query.output[1].json = true;
    let reply = serde_json::to_string(&run_fixture(&job).unwrap()).unwrap();
    let Reply::Done { rows, .. } = serde_json::from_str(&reply).unwrap() else {
        panic!("the job failed")
    };
    assert_eq!(rows.len(), numbers.len());
    for (row, number) in rows.iter().zip(&numbers) {
        for value in [&row[0], &row[1][0]] {
            assert_eq!(
                value.as_f64().unwrap().to_bits(),
                number.to_bits(),
                "{number:e}"
            );
        }
    }
}

#[test]
fn a_result_that_json_or_the_job_cannot_hold_is_an_engine_failure() {
    let mut job = job(
        fixture("pings.csv"),
        &[("lat", ColumnType::Float64)],
        "",
        &["x"],
    );
    for sql in [
        "SELECT 'nan'::DOUBLE",
        "SELECT '-inf'::DOUBLE",
        "SELECT 1::DOUBLE / 0",
        "SELECT 1::INTEGER",
        "SELECT 1::BIGINT, 2::BIGINT",
        "SELECT 9223372036854775807 + c1::BIGINT FROM input",
    ] {
        job.query.sql = sql.to_owned();
        let (kind, message) = failure(&job);
        assert_eq!(kind, Failure::Engine, "{sql}: {message}");
    }
    job.query.output[0].json = true;
    for sql in ["SELECT '{'", "SELECT 'NaN'", "SELECT 1::BIGINT"] {
        job.query.sql = sql.to_owned();
        assert_eq!(failure(&job).0, Failure::Engine, "{sql}");
    }
}

#[test]
fn the_sql_functions_pass_null_and_refuse_bad_values() {
    let mut job = job(
        fixture("pings.csv"),
        &[("lat", ColumnType::Float64)],
        "",
        &["x"],
    );
    // More rows than one chunk, with nulls between values.
    job.query.sql = "SELECT count(geox_h3(CASE WHEN i % 2 = 0 THEN 1 END, i % 180, 5)) \
         + count(geox_degrees(CASE WHEN i % 2 = 0 THEN 1 END, 90)) \
         FROM range(10000) t(i)"
        .to_owned();
    assert_eq!(rows(&job).unwrap(), json!([[10_000]]));
    for call in [
        "geox_degrees('nan'::DOUBLE, 90)",
        "geox_degrees(-90.5 - i, 90)",
        "geox_h3(0, 181, 2)",
        "geox_h3(0, 0, 16 + i::INTEGER)",
        "geox_h3(0, 0, -1)",
    ] {
        job.query.sql = format!("SELECT count({call}) FROM range(3) t(i)");
        let (kind, message) = failure(&job);
        assert_eq!(kind, Failure::Coordinate, "{call}: {message}");
    }
}

#[test]
fn cells_and_degrees_have_closed_ranges() {
    assert_eq!(cell(45.0, 40.0, 2).unwrap(), 0x0822_d57f_ffff_ffff);
    for (lat, lon) in [
        (90.0, 0.0),
        (-90.0, 0.0),
        (0.0, 180.0),
        (0.0, -180.0),
        (-0.0, 0.0),
    ] {
        for resolution in 0..=15 {
            assert!(cell(lat, lon, resolution).is_ok());
        }
    }
    assert_eq!(cell(0.0, 180.0, 9), cell(0.0, -180.0, 9));
    assert!(cell(90.0_f64.next_up(), 0.0, 2).is_err());
    assert!(cell(0.0, f64::NAN, 2).is_err());
    assert!(cell(0.0, 0.0, 256).is_err());
    assert_eq!(degrees(-180.0, 180.0), Ok(-180.0));
    assert!(degrees(1.0, f64::NAN).is_err());
    assert!(degrees(f64::INFINITY, f64::INFINITY).is_err());
}

#[test]
fn a_bad_job_is_an_engine_failure() {
    for text in ["", "{}", "[1", "null"] {
        assert_eq!(
            read_job(text.as_bytes()).unwrap_err().failure,
            Failure::Engine
        );
    }
    let mut job = first_run("pings.csv");
    let text = serde_json::to_vec(&job).unwrap();
    assert!(rows(&read_job(&text[..]).unwrap()).is_ok());
    job.version = JOB_VERSION + 1;
    assert_eq!(failure(&job).0, Failure::Engine);
    job.version = JOB_VERSION;
    job.query.input_columns.clear();
    assert_eq!(failure(&job).0, Failure::Engine);
}

#[test]
fn messages_are_short_and_hold_no_control_characters() {
    let fault = Fault::engine(format!("\u{1b}[31m{}", "x".repeat(10_000)));
    assert!(fault.message.starts_with("\\u{1b}[31m"));
    assert!(fault.message.len() < 2100);
    // Text of the input cannot pass for a mark of the worker.
    let quoted = Fault::from_duckdb("Invalid Input Error: CSV Error\ngeox-coordinate: x");
    assert_eq!(quoted.failure, Failure::Engine);
}

#[test]
fn preview_retains_the_ordered_prefix_and_enforces_the_full_output_limit() {
    let mut job = first_run("multi-cell.csv");
    job.preview_limit = Some(1);
    job.max_rows = 2;
    let Reply::Done {
        rows,
        output_rows,
        groups,
        ..
    } = run_fixture(&job).unwrap()
    else {
        panic!("expected a completed preview")
    };
    assert_eq!(json!(rows), json!([["822d57fffffffff", 1]]));
    assert_eq!(output_rows, 2);
    assert_eq!(groups, Some(2));
    job.max_rows = 1;
    assert_eq!(failure(&job).0, Failure::RowLimit);
}

#[test]
fn preview_drains_late_coordinate_checks_after_several_chunks() {
    let folder = Folder::new();
    let mut job = first_run("pings.csv");
    let manifest = geox::manifest::load(Path::new(&fixture("geox.toml"))).unwrap();
    let source = "from pings |> filter is_present(lon) and is_present(lat) \
                  |> derive pos = point(lon: lon, lat: lat)";
    let program = geox::syntax::parser::parse(source, "main.geox").unwrap();
    let program = geox::semantics::check(&program, &manifest, "main.geox").unwrap();
    let ir = geox::ir::lower(&program, &manifest, "main.geox").unwrap();
    job.query = geox::sql::compile(&ir).unwrap();
    job.preview_limit = Some(1);
    let valid = format!("lon,lat\n{}", "40,45\n".repeat(5000));
    job.input.path = folder.write("pings.csv", &valid);
    let Reply::Done {
        rows, output_rows, ..
    } = run_fixture(&job).unwrap()
    else {
        panic!("expected a completed preview")
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(output_rows, 5000);
    folder.write("pings.csv", format!("{valid}40,91\n"));
    assert_eq!(failure(&job).0, Failure::Coordinate);
}

#[test]
fn bound_parameters_round_trip_through_the_job_and_duckdb() {
    use geox::job::Parameter::*;
    let mut job = job(
        fixture("pings.csv"),
        &[("lat", ColumnType::Float64)],
        "SELECT $2, $1, $1, $3, $4, $5, $6, $7, $8, $9",
        &[
            "max",
            "s",
            "again",
            "min",
            "negative_zero",
            "tiny",
            "big",
            "bool",
            "empty",
            "precise",
        ],
    );
    let text = "before\0after '\" $2 ? é";
    let precise = 122.416_294_033_786_58_f64;
    job.query.parameters = vec![
        String(text.into()),
        Int64(i64::MAX),
        Int64(i64::MIN),
        Float64(-0.0),
        Float64(f64::from_bits(1)),
        Float64(f64::MAX),
        Bool(false),
        String("".into()),
        Float64(precise),
    ];
    let bytes = serde_json::to_vec(&job).unwrap();
    let decoded = read_job(bytes.as_slice()).unwrap();
    let result = rows(&decoded).unwrap();
    let row = &result[0];
    assert_eq!(row[0], i64::MAX);
    assert_eq!(row[1], text);
    assert_eq!(row[2], text);
    assert_eq!(row[3], i64::MIN);
    for (index, number) in [
        (4, -0.0),
        (5, f64::from_bits(1)),
        (6, f64::MAX),
        (9, precise),
    ] {
        assert_eq!(row[index].as_f64().unwrap().to_bits(), number.to_bits());
    }
    assert_eq!(row[7], false);
    assert_eq!(row[8], "");
}

#[test]
fn a_missing_or_extra_parameter_fails_without_echoing_its_value() {
    use geox::job::Parameter;
    let mut job = job(
        fixture("pings.csv"),
        &[("lat", ColumnType::Float64)],
        "SELECT $1, $2",
        &["a", "b"],
    );
    for count in [1, 3] {
        job.query.parameters = (0..count)
            .map(|_| Parameter::String("sensitive".into()))
            .collect();
        let (kind, reason) = failure(&job);
        assert_eq!(kind, Failure::Engine);
        assert!(reason.contains("parameter count") && !reason.contains("sensitive"));
    }
    job.query.parameters = vec![Parameter::Int64(1), Parameter::Bool(true)];
    job.query.processed_sql = "SELECT count(*) FROM input WHERE $1 = $2 AND $3".into();
    assert_eq!(failure(&job).0, Failure::Engine);
}

#[test]
fn utc_input_stages_exact_milliseconds_from_csv_and_parquet_text() {
    let folder = Folder::new();
    let csv = folder.write(
        "utc.csv",
        "t,id\n1970-01-01T00:00:00Z,0\n1970-01-01T00:00:00.001Z,1\n\
         2000-02-29T00:00:00.1Z,2\n9999-12-31T23:59:59.999Z,3\n,4\n",
    );
    assert_eq!(
        read(csv, "t", ColumnType::Timestamp).unwrap(),
        json!([0, 1, 951_782_400_100_i64, 253_402_300_799_999_i64, null])
    );
    let parquet = folder.parquet(
        "utc.parquet",
        "SELECT '1970-01-01T00:00:00.12Z' AS t UNION ALL SELECT NULL",
    );
    assert_eq!(
        read(parquet, "t", ColumnType::Timestamp).unwrap(),
        json!([120, null])
    );
    for bad in [
        "0",
        "''",
        "'2100-02-29T00:00:00Z'",
        "TIMESTAMP '2024-01-01'",
    ] {
        let path = folder.parquet("bad.parquet", &format!("SELECT {bad} AS t"));
        let error = read(path, "t", ColumnType::Timestamp).unwrap_err();
        assert_eq!(error.failure, Failure::Schema, "{bad}");
    }
}
