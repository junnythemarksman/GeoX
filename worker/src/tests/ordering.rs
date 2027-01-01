//! Compare executable GeoX order with Rust byte slices and booleans.
use super::{compile_query, job, rows, run_fixture, Engine, Folder, Job, Reply, MEMORY};
use serde_json::json;
use std::fmt::Write;
use std::path::Path;

fn compile(folder: &Folder, name: &str, stages: &str) -> Job {
    let format = name.split_once('.').unwrap().1;
    let manifest = include_str!("../../../fixtures/first-run/geox.toml")
        .replace("pings.csv", name)
        .replace("\"csv\"", &format!("\"{format}\""))
        .replace("lon = \"Float64?\"", "s = \"String\"")
        .replace("lat = \"Float64?\"", "b = \"Bool\"");
    let path = folder.write("geox.toml", manifest);
    let mut request = job(folder.path(name), &[], "", &[]);
    request.query = compile_query(Path::new(&path), &format!("from pings |> {stages}"));
    request
}

#[test]
fn binary_collation_is_explicit() {
    let engine = Engine::open(MEMORY).unwrap();
    engine.lock_down().unwrap();
    let mut result = engine
        .select("SELECT current_setting('default_collation')")
        .unwrap();
    assert_eq!(
        json!(result.next_chunk().unwrap().unwrap()),
        json!([["binary"]])
    );
}

#[test]
fn raw_and_grouped_orders_agree_with_bytes_and_booleans() {
    let folder = Folder::new();
    let mut strings = [
        "é",
        "e\u{301}",
        "Z",
        "a",
        "A",
        "aa",
        "a\0",
        "a\0b",
        "a\u{1}",
        "a\t",
        "東京",
        "😀",
        "\u{10ffff}",
        "",
        "0123456789abcdef",
        "0123456789abcdeF",
    ];
    let mut csv = String::from("s,b\n");
    let mut tuples = Vec::new();
    for s in strings {
        for b in [true, false, false] {
            writeln!(csv, "\"{s}\",{b}").unwrap();
            let value = s.replace('\0', "' || chr(0) || '");
            tuples.push(format!("('{value}', {b})"));
        }
    }
    folder.write("values.csv", csv);
    tuples.reverse();
    folder.parquet(
        "values.parquet",
        &format!("SELECT * FROM (VALUES {}) t(s, b)", tuples.join(", ")),
    );

    strings.sort_by_key(|s| s.as_bytes());
    let raw: Vec<_> = strings
        .iter()
        .flat_map(|s| [json!([s, false]), json!([s, false]), json!([s, true])])
        .collect();
    let grouped: Vec<_> = strings
        .iter()
        .rev()
        .flat_map(|s| [json!([s, true, 1]), json!([s, false, 2])])
        .collect();

    for name in ["values.csv", "values.parquet"] {
        let mut request = compile(&folder, name, "sort s, b");
        assert_eq!(rows(&request).unwrap(), json!(raw), "{name}");
        request.preview_limit = Some(1);
        let Reply::Done {
            rows: prefix,
            output_rows,
            ..
        } = run_fixture(&request).unwrap()
        else {
            panic!("preview failed")
        };
        assert_eq!(json!(prefix), json!(raw[..1]));
        assert_eq!(output_rows, raw.len() as u64);

        let counts = compile(
            &folder,
            name,
            "summarize n = count() by s, b |> sort s desc, b desc",
        );
        assert_eq!(rows(&counts).unwrap(), json!(grouped), "{name}");
        let comparisons = compile(
            &folder,
            name,
            "filter b > false |> derive lt = s < \"é\" |> derive eq = s == \"é\"
             |> derive le = b <= false |> select s, lt, eq, le |> sort s, lt, eq, le",
        );
        let expected: Vec<_> = strings
            .iter()
            .map(|s| json!([s, s.as_bytes() < "é".as_bytes(), *s == "é", false]))
            .collect();
        assert_eq!(rows(&comparisons).unwrap(), json!(expected), "{name}");
    }
}
