//! Copies the declared columns of the input file into the table `input`.
//!
//! The table names them `c1`, `c2` and so on in the declared order, because
//! DuckDB compares names without case and GeoX allows both `lon` and `Lon`.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;

use geox::job::{Column, ColumnType, Failure, Input, InputFormat, Parameter, SCHEMA_MARK};

use crate::engine::Engine;
use crate::fault::{Fault, Outcome};

mod geoparquet;
mod snapshot;

/// Bounds the memory that a hostile header can take.
const MAX_HEADER_BYTES: u64 = 1 << 20;

pub fn load(
    engine: &Engine,
    input: &Input,
    columns: &[Column],
    max_input_bytes: u64,
) -> Outcome<(u64, String)> {
    // DuckDB has no table without columns.
    if columns.is_empty() {
        return Err(Fault::engine("the job declares no input column"));
    }
    let (source, initial) = open(input, max_input_bytes.min(geox::job::MAX_SNAPSHOT_BYTES))?;
    let mut file = snapshot::copy(input, source, &initial)?;
    // The CSV header, DuckDB and the digest all see the same sealed bytes.
    let path = format!("/proc/self/fd/{}", file.as_raw_fd());
    let mut parameters = Vec::new();
    let select = match input.format {
        InputFormat::Csv => csv_select(&file, &path, columns, &mut parameters)?,
        InputFormat::Parquet => parquet_select(engine, &path, columns)?,
    };
    engine.execute_bound(&format!("CREATE TABLE input AS {select}"), &parameters)?;
    // CSV header parsing advances the descriptor. DuckDB opens it separately.
    let failed = |error| Fault::engine(format!("cannot fingerprint the input: {error}"));
    file.rewind().map_err(failed)?;
    let hash = geox::digest::read(&mut file, initial.len()).map_err(failed)?;
    Ok((initial.len(), hash))
}

fn open(input: &Input, max_input_bytes: u64) -> Outcome<(File, fs::Metadata)> {
    let Some(fd) = input.inherited_fd.filter(|fd| *fd >= 3) else {
        return Err(Fault::engine("the job has no input descriptor"));
    };
    let path = format!("/proc/self/fd/{fd}");
    if input.path != path {
        return Err(Fault::engine(
            "the input does not name the inherited descriptor",
        ));
    }
    let failed = |error| Fault::engine(format!("cannot open the input: {error}"));
    // Follow the descriptor, never its host pathname. Check for a pipe
    // before reopening the parent's O_PATH handle for reading.
    let pinned = fs::metadata(&path).map_err(failed)?;
    if !pinned.is_file() {
        return Err(Fault::engine("the input is not a regular file"));
    }
    let file = File::open(path).map_err(failed)?;
    let metadata = file.metadata().map_err(failed)?;
    if !metadata.is_file() || metadata.dev() != pinned.dev() || metadata.ino() != pinned.ino() {
        return Err(Fault::engine(
            "the opened input differs from the inherited descriptor",
        ));
    }
    // The pinned file can grow after the parent checks it.
    let bytes = metadata.len();
    if bytes > max_input_bytes {
        return Err(Fault::new(
            Failure::InputSize { bytes },
            "the input exceeds its size limit",
        ));
    }
    Ok((file, metadata))
}

/// Returns the position in the file of each declared column.
fn locate(header: &[String], columns: &[Column]) -> Outcome<Vec<usize>> {
    if let Some(name) = first_repeated(header) {
        return Err(Fault::new(
            Failure::DuplicateHeader,
            format!("the input names the column {name:?} more than once"),
        ));
    }
    columns
        .iter()
        .map(|column| {
            header
                .iter()
                .position(|name| *name == column.name)
                .ok_or_else(|| {
                    Fault::schema(format!("the input has no column named {:?}", column.name))
                })
        })
        .collect()
}

fn first_repeated(names: &[String]) -> Option<&String> {
    let mut seen = std::collections::HashSet::new();
    names.iter().find(|name| !seen.insert(*name))
}

/// Every option is explicit, so DuckDB guesses nothing about the file. It reads
/// all fields as text under generated names, and `csv_value` converts them.
fn csv_select(
    file: &File,
    path: &str,
    columns: &[Column],
    parameters: &mut Vec<Parameter>,
) -> Outcome<String> {
    if columns.iter().any(geoparquet::is_geometry) {
        return Err(Fault::schema("CSV cannot declare point columns"));
    }
    let header = csv_header(file)?;
    let positions = locate(&header, columns)?;
    let values: Vec<_> = (1..)
        .zip(positions.iter().zip(columns))
        .map(|(number, (position, column))| {
            let value = csv_value(&format!("field{position}"), column, parameters);
            format!("{value} AS c{number}")
        })
        .collect();
    let types: Vec<_> = (0..header.len())
        .map(|position| format!("'field{position}': 'VARCHAR'"))
        .collect();
    Ok(format!(
        "SELECT {} FROM read_csv('{path}', auto_detect = false, header = true, delim = ',', \
         quote = '\"', escape = '\"', nullstr = '', allow_quoted_nulls = false, \
         strict_mode = true, null_padding = false, compression = 'none', \
         encoding = 'utf-8', columns = {{{}}})",
        values.join(", "),
        types.join(", ")
    ))
}

/// Converts one text field. DuckDB alone would round '1.5' to an integer and
/// take 'yes' and '1' as booleans, so a pattern decides what a value may look
/// like before the cast.
fn csv_value(field: &str, column: &Column, parameters: &mut Vec<Parameter>) -> String {
    let (name, value) = match column.ty {
        ColumnType::Point
        | ColumnType::WebMercator
        | ColumnType::Polygon
        | ColumnType::MultiPolygon
        | ColumnType::WebMercatorPolygon
        | ColumnType::WebMercatorMultiPolygon => unreachable!("checked before CSV parsing"),
        ColumnType::String => return field.to_owned(),
        ColumnType::Timestamp => return utc_millis(&format!("nullif({field}, '')")),
        ColumnType::Bool => (
            "Bool",
            format!("CASE lower({field}) WHEN 'true' THEN true WHEN 'false' THEN false END"),
        ),
        ColumnType::Int64 => (
            "Int64",
            format!(
                "CASE WHEN regexp_full_match({field}, '[+-]?[0-9]+') \
                 THEN TRY_CAST({field} AS BIGINT) END"
            ),
        ),
        // A number too large for Float64 becomes null here instead of infinity.
        ColumnType::Float64 => (
            "Float64",
            format!(
                "CASE WHEN regexp_full_match({field}, \
                 '[+-]?([0-9]+([.][0-9]*)?|[.][0-9]+)([eE][+-]?[0-9]+)?') \
                 THEN CASE WHEN isfinite(TRY_CAST({field} AS DOUBLE)) \
                 THEN TRY_CAST({field} AS DOUBLE) END \
                 WHEN regexp_full_match({field}, '(?i)[+-]?(nan|inf|infinity)') \
                 THEN TRY_CAST({field} AS DOUBLE) END"
            ),
        ),
    };
    // The error message can contain an arbitrary name from the job.
    parameters.push(Parameter::String(format!(
        "{SCHEMA_MARK}the column {:?} is declared as {name} but holds the value ",
        column.name
    )));
    let index = parameters.len();
    // An empty field is null. Quotes do not change that, except for a String.
    format!(
        "CASE WHEN {field} IS NULL OR {field} = '' THEN NULL \
         ELSE coalesce({value}, error(CAST(${index} AS VARCHAR) || left({field}, 100))) END"
    )
}

/// Only the calendar day is delegated to DuckDB. Strip the required Z
/// before conversion to a timezone-free TIMESTAMP, so neither a session
/// timezone nor the host timezone participates in the conversion.
fn utc_millis(field: &str) -> String {
    const UTC: &str = concat!(
        "(19[7-9][0-9]|[2-9][0-9]{3})-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])",
        "T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]([.][0-9]{1,3})?Z"
    );
    format!(
        "CASE WHEN {field} IS NULL THEN NULL ELSE coalesce(\
         CASE WHEN regexp_full_match({field}, '{UTC}') \
         THEN epoch_ms(TRY_CAST(left({field}, -1) AS TIMESTAMP)) END, \
         error('{SCHEMA_MARK}invalid Timestamp<UTC,ms>')) END"
    )
}

/// Reads the column names in the dialect that `csv_select` states.
fn csv_header(input: impl Read) -> Outcome<Vec<String>> {
    let failed = |error| Fault::engine(format!("cannot read the input: {error}"));
    let mut input = BufReader::new(input.take(MAX_HEADER_BYTES));
    let mut line = Vec::new();
    input.read_until(b'\n', &mut line).map_err(failed)?;
    if line.len() as u64 == MAX_HEADER_BYTES {
        return Err(Fault::engine("the CSV header is too long"));
    }
    let line = std::str::from_utf8(&line)
        .map_err(|_| Fault::engine("the CSV header is not valid UTF-8"))?;
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty() {
        return Err(Fault::schema(
            "the input has no CSV header in its first line",
        ));
    }
    if line.contains('\r') {
        return Err(Fault::engine(
            "the CSV header contains a carriage return without a line feed",
        ));
    }

    let mut names = Vec::new();
    let mut rest = line;
    loop {
        let (name, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted_name(quoted)?,
            None => {
                let end = rest.find(',').unwrap_or(rest.len());
                (rest[..end].to_owned(), &rest[end..])
            }
        };
        names.push(name);
        if after.is_empty() {
            return Ok(names);
        }
        rest = after
            .strip_prefix(',')
            .ok_or_else(|| Fault::engine("the CSV header has text after a closing quote"))?;
    }
}

/// Splits `text`, which follows an opening quote, after the closing one.
fn quoted_name(text: &str) -> Outcome<(String, &str)> {
    let mut name = String::new();
    let mut rest = text;
    loop {
        let Some((part, after)) = rest.split_once('"') else {
            return Err(Fault::engine(
                "a quoted name in the CSV header does not end in the first line",
            ));
        };
        name.push_str(part);
        match after.strip_prefix('"') {
            Some(after) => {
                name.push('"');
                rest = after;
            }
            None => return Ok((name, after)),
        }
    }
}

fn parquet_select(engine: &Engine, path: &str, columns: &[Column]) -> Outcome<String> {
    if columns.iter().any(geoparquet::is_geometry) {
        // Validate raw WKB and the original CRS declaration ourselves.
        engine.execute("SET enable_geoparquet_conversion = false")?;
        geoparquet::verify(engine, path, columns)?;
    }
    let (header, binary) = parquet_header(engine, path)?;
    let positions = locate(&header, columns)?;
    let source = format!("read_parquet('{path}', hive_partitioning = false)");
    // DuckDB renames columns that differ only in case but keeps their order.
    let described = texts(
        engine,
        &format!("SELECT column_type FROM (DESCRIBE SELECT * FROM {source})"),
    )?;
    if described.len() != header.len() {
        return Err(Fault::engine(
            "DuckDB reads other columns than the file has",
        ));
    }
    let mut values = Vec::new();
    for (number, (position, column)) in (1..).zip(positions.into_iter().zip(columns)) {
        let [found] = &described[position][..] else {
            return Err(Fault::engine("DuckDB described a column in an unknown way"));
        };
        let (wanted, target) = match column.ty {
            ColumnType::Point
            | ColumnType::WebMercator
            | ColumnType::Polygon
            | ColumnType::MultiPolygon
            | ColumnType::WebMercatorPolygon
            | ColumnType::WebMercatorMultiPolygon => {
                if !binary[position] || found != "BLOB" {
                    return Err(Fault::schema("WKB requires an unannotated BYTE_ARRAY"));
                }
                if column.ty.is_polygon() {
                    let geometry = column.ty.geometry().expect("polygon");
                    let multi = geometry.kind == "MultiPolygon";
                    let geographic = geometry.crs == "OGC:CRS84";
                    values.push(format!(
                        "geox_wkb_polygon(field{position}, {multi}, {geographic}) AS c{number}"
                    ));
                    continue;
                }
                let (x, y) = geoparquet::limits(column.ty);
                values.push(format!(
                    "geox_wkb_axis(field{position}, 0, {x}e0) AS c{number}_x"
                ));
                values.push(format!(
                    "geox_wkb_axis(field{position}, 1, {y}e0) AS c{number}_y"
                ));
                continue;
            }
            ColumnType::Float64 => ("Float64", "DOUBLE"),
            ColumnType::Int64 => ("Int64", "BIGINT"),
            ColumnType::Bool => ("Bool", "BOOLEAN"),
            ColumnType::String => ("String", "VARCHAR"),
            ColumnType::Timestamp => ("Timestamp<UTC,ms>", "VARCHAR"),
        };
        if !fits(found, column.ty) {
            return Err(Fault::schema(format!(
                "the column {:?} is declared as {wanted} but the file stores {found}",
                column.name
            )));
        }
        if column.ty == ColumnType::Timestamp {
            let ms = utc_millis(&format!("field{position}"));
            values.push(format!("{ms} AS c{number}"));
        } else {
            values.push(format!("CAST(field{position} AS {target}) AS c{number}"));
        }
    }
    // Rename every column by position, including undeclared ones. This keeps
    // names returned by the reader out of SQL, even if DuckDB changed them.
    let aliases: Vec<_> = (0..header.len()).map(|i| format!("field{i}")).collect();
    Ok(format!(
        "SELECT {} FROM {source} AS src({})",
        values.join(", "),
        aliases.join(", ")
    ))
}

/// Whether every value of a DuckDB type has an equal value of the declared type.
fn fits(found: &str, declared: ColumnType) -> bool {
    match declared {
        ColumnType::Point
        | ColumnType::WebMercator
        | ColumnType::Polygon
        | ColumnType::MultiPolygon
        | ColumnType::WebMercatorPolygon
        | ColumnType::WebMercatorMultiPolygon => false, // checked separately
        ColumnType::Bool => found == "BOOLEAN",
        ColumnType::String | ColumnType::Timestamp => found == "VARCHAR",
        ColumnType::Int64 => found == "BIGINT" || is_small_integer(found),
        ColumnType::Float64 => matches!(found, "DOUBLE" | "FLOAT") || is_small_integer(found),
    }
}

fn is_small_integer(found: &str) -> bool {
    matches!(
        found,
        "TINYINT" | "SMALLINT" | "INTEGER" | "UTINYINT" | "USMALLINT" | "UINTEGER"
    )
}

/// Returns the names of the top-level columns as the file stores them.
/// `parquet_schema` lists the schema tree in depth-first order.
fn parquet_header(engine: &Engine, path: &str) -> Outcome<(Vec<String>, Vec<bool>)> {
    let elements = texts(
        engine,
        &format!(
            "SELECT name, coalesce(num_children, 0)::VARCHAR,
            (type = 'BYTE_ARRAY' AND logical_type IS NULL AND converted_type IS NULL
            AND repetition_type IN ('REQUIRED', 'OPTIONAL'))::VARCHAR
            FROM parquet_schema('{path}')"
        ),
    )?;
    let mut names = Vec::new();
    let mut binary = Vec::new();
    // The number of elements still to come below the current column.
    let mut nested = 0_u64;
    for element in elements.iter().skip(1) {
        let [name, children, bare_bytes] = &element[..] else {
            return Err(Fault::engine("DuckDB described a column in an unknown way"));
        };
        if nested == 0 {
            names.push(name.clone());
            binary.push(bare_bytes == "true");
        } else {
            nested -= 1;
        }
        let children: u64 = children
            .parse()
            .map_err(|_| Fault::engine("the Parquet schema is not valid"))?;
        nested = nested.saturating_add(children);
    }
    Ok((names, binary))
}

/// Runs a query whose columns are all text. A null becomes an empty string.
fn texts(engine: &Engine, sql: &str) -> Outcome<Vec<Vec<String>>> {
    let mut rows = engine.select(sql)?;
    let mut found = Vec::new();
    while let Some(chunk) = rows.next_chunk()? {
        found.extend(chunk.into_iter().map(|row| {
            row.iter()
                .map(|value| value.as_str().unwrap_or_default().to_owned())
                .collect()
        }));
    }
    Ok(found)
}

#[test]
fn changing_a_csv_name_changes_only_the_bound_message() {
    let compile = |name: &str| {
        let column = Column {
            name: name.into(),
            ty: ColumnType::Int64,
        };
        let mut parameters = Vec::new();
        let sql = csv_value("field0", &column, &mut parameters);
        (sql, parameters)
    };
    let (first, ordinary) = compile("lon");
    let (second, unusual) = compile("quoted ' field $2 \0 変数");
    assert_eq!(first, second);
    assert!(second.contains("CAST($1 AS VARCHAR)"));
    assert_eq!(unusual.len(), 1);
    assert_ne!(ordinary, unusual);
}
