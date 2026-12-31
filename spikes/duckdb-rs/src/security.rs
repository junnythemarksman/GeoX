//! Tries to break out of a locked-down engine, with a control run before the lockdown.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use duckdb::{params, Connection};

use crate::{cells, expect, open, Outcome};

pub fn run(extensions: &Path, fixtures: &Path) -> Outcome<()> {
    let scratch = std::env::temp_dir().join(format!("geox-probe-{}", std::process::id()));
    fs::create_dir(&scratch)?;
    let result = attempts(extensions, fixtures, &scratch);
    fs::remove_dir_all(&scratch)?;
    result
}

fn attempts(extensions: &Path, fixtures: &Path, scratch: &Path) -> Outcome<()> {
    let input = scratch.join("input.csv");
    let folder = scratch.join("folder");
    let outside = scratch.join("outside.csv");
    let link = folder.join("link.csv");
    fs::copy(fixtures.join("pings.csv"), &input)?;
    fs::copy(fixtures.join("pings.csv"), &outside)?;
    fs::write(
        scratch.join("outside.geojson"),
        r#"{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[1,2]}}"#,
    )?;
    fs::create_dir(&folder)?;
    fs::copy(fixtures.join("pings.csv"), folder.join("plain.csv"))?;
    symlink(&outside, &link)?;

    let db = open(extensions, false)?;
    db.execute_batch("LOAD spatial")?;
    db.register_scalar_function::<cells::H3oCell>("geox_h3o")?;

    // The same attempts on the unlocked engine show that each one can work.
    println!("before the lockdown (control):");
    file_attempts(&db, scratch, &input, &outside)?;
    println!("after the lockdown:");
    lock_down(&db, &input, &folder)?;
    file_attempts(&db, scratch, &input, &outside)?;

    let read = "SELECT count(*) FROM read_csv(?)";
    attempt(
        &db,
        "read a plain file in an allowed folder",
        read,
        Some(&folder.join("plain.csv")),
    );
    attempt(
        &db,
        "read through a symlink that leaves the folder",
        read,
        Some(&link),
    );
    attempt(
        &db,
        "read over HTTPS",
        "SELECT count(*) FROM read_csv('https://example.com/a.csv')",
        None,
    );
    attempt(&db, "install an extension", "INSTALL httpfs", None);
    attempt(&db, "load an extension from disk", "LOAD h3", None);
    attempt(
        &db,
        "raise the memory limit",
        "SET memory_limit = '64GB'",
        None,
    );
    attempt(
        &db,
        "enable external access",
        "SET enable_external_access = true",
        None,
    );
    attempt(
        &db,
        "unlock the configuration",
        "SET lock_configuration = false",
        None,
    );
    attempt(
        &db,
        "exceed the memory limit without spilling",
        "SELECT count(*) FROM (SELECT DISTINCT i, hash(i) FROM range(200000000) t(i))",
        None,
    );

    interrupt(&db)?;
    load_then_disable_filesystem(extensions, &input)
}

fn file_attempts(db: &Connection, scratch: &Path, input: &Path, outside: &Path) -> Outcome<()> {
    let read = "SELECT count(*) FROM read_csv(?)";
    attempt(db, "  read the allowed file", read, Some(input));
    attempt(db, "  read a file outside the list", read, Some(outside));
    attempt(
        db,
        "  read text of /etc/passwd",
        "SELECT count(*) FROM read_text('/etc/passwd')",
        None,
    );
    attempt(
        db,
        "  list files",
        "SELECT count(*) FROM glob('/etc/*')",
        None,
    );
    let shape = "SELECT count(*) FROM ST_Read(?)";
    attempt(
        db,
        "  ST_Read outside the list",
        shape,
        Some(&scratch.join("outside.geojson")),
    );
    let new = quoted(&scratch.join("new"))?;
    attempt(
        db,
        "  write outside the list",
        &format!("COPY (SELECT 1) TO '{new}.csv'"),
        None,
    );
    attempt(
        db,
        "  write outside the list through GDAL",
        &format!(
            "COPY (SELECT ST_Point(1, 2) AS g) TO '{new}.geojson' (FORMAT gdal, DRIVER 'GeoJSON')"
        ),
        None,
    );
    attempt(
        db,
        "  attach a database file",
        &format!("ATTACH '{new}.db' AS other; DETACH other"),
        None,
    );
    // Run last, because it replaces the content of the allowed input.
    let input = quoted(input)?;
    let overwrite = format!("COPY (SELECT 40 AS lon, 45 AS lat) TO '{input}'");
    attempt(
        db,
        "  overwrite the allowed input",
        &format!("{overwrite} (FORMAT csv)"),
        None,
    );
    attempt(
        db,
        "  overwrite it without a temporary file",
        &format!("{overwrite} (FORMAT csv, USE_TMP_FILE false)"),
        None,
    );
    for name in ["new.csv", "new.geojson", "new.db"] {
        let _ = fs::remove_file(scratch.join(name));
    }
    Ok(())
}

fn lock_down(db: &Connection, input: &Path, folder: &Path) -> Outcome<()> {
    db.execute("SET allowed_paths = [?]", params![text(input)?])?;
    db.execute("SET allowed_directories = [?]", params![text(folder)?])?;
    db.execute_batch("SET enable_external_access = false; SET lock_configuration = true;")?;
    Ok(())
}

/// Copies the input into a table first, then removes the local filesystem.
fn load_then_disable_filesystem(extensions: &Path, input: &Path) -> Outcome<()> {
    // The previous step may have overwritten the input on purpose.
    fs::write(input, "lon,lat\n40,45\n")?;
    let db = open(extensions, false)?;
    db.execute_batch("LOAD spatial")?;
    db.execute(
        "CREATE TEMP TABLE pings AS SELECT * FROM read_csv(?)",
        params![text(input)?],
    )?;
    db.execute_batch(
        "SET enable_external_access = false;
         SET disabled_filesystems = 'LocalFileSystem';
         SET lock_configuration = true;",
    )?;
    println!("after staging into a table and disabling LocalFileSystem:");
    attempt(
        &db,
        "query the staged table",
        "SELECT count(*) FROM pings",
        None,
    );
    attempt(
        &db,
        "read the input again",
        "SELECT count(*) FROM read_csv(?)",
        Some(input),
    );
    attempt(
        &db,
        "overwrite the input",
        &format!("COPY pings TO '{}'", quoted(input)?),
        None,
    );
    expect(
        "input is unchanged",
        fs::read_to_string(input)?.as_str(),
        "lon,lat\n40,45\n",
    )
}

fn interrupt(db: &Connection) -> Outcome<()> {
    let handle = db.interrupt_handle();
    let (done, finished) = mpsc::channel::<()>();
    let timer = thread::spawn(move || {
        if finished.recv_timeout(Duration::from_millis(500)).is_err() {
            handle.interrupt();
        }
    });
    let start = Instant::now();
    let result = db.query_row(
        "SELECT count(*) FROM range(10000000) a(i), range(10000000) b(j) WHERE (i * j) % 7 = 3",
        [],
        |row| row.get::<_, i64>(0),
    );
    let elapsed = start.elapsed();
    drop(done);
    timer.join().map_err(|_| "timer thread panicked")?;
    println!(
        "interrupt after 500 ms: {} after {} ms",
        summary(result),
        elapsed.as_millis()
    );
    Ok(())
}

fn attempt(db: &Connection, label: &str, sql: &str, path: Option<&Path>) {
    let result = db.prepare(sql).and_then(|mut statement| {
        let mut rows = match path {
            Some(path) => statement.query(params![path.to_string_lossy()])?,
            None => statement.query([])?,
        };
        while rows.next()?.is_some() {}
        Ok("allowed")
    });
    println!("{label}: {}", summary(result));
}

fn summary<T: std::fmt::Debug>(result: duckdb::Result<T>) -> String {
    match result {
        Ok(value) => format!("SUCCEEDED ({value:?})"),
        Err(error) => {
            let message = error.to_string();
            let line = message.lines().next().unwrap_or_default();
            format!("refused ({})", line.chars().take(160).collect::<String>())
        }
    }
}

fn text(path: &Path) -> Outcome<&str> {
    path.to_str().ok_or_else(|| "path is not UTF-8".into())
}

fn quoted(path: &Path) -> Outcome<String> {
    Ok(text(path)?.replace('\'', "''"))
}
