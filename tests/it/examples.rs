//! Every program in spec/examples and fixtures/first-run against the spans in
//! spec/examples/README.md.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use geox::diagnostics::Code;
use geox::syntax::parser::parse;

/// The spans of each table row that names a program. A program that parses has
/// a row without a span.
fn expected_spans() -> BTreeMap<String, Vec<(usize, usize)>> {
    let rows = include_str!("../../spec/examples/README.md")
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split_once(".geox` |"));
    let mut expected = BTreeMap::new();
    for (name, rest) in rows {
        // A span is written `[start, end)`.
        let spans = rest.split('[').skip(1).map(|text| {
            let (span, _) = text.split_once(')').unwrap();
            let (start, end) = span.split_once(", ").unwrap();
            (start.parse().unwrap(), end.parse().unwrap())
        });
        let previous = expected.insert(name.to_owned(), spans.collect());
        assert_eq!(previous, None, "{name} has two rows");
    }
    expected
}

/// The error spans of each program in `directory`.
fn actual_spans(directory: &str) -> BTreeMap<String, Vec<(usize, usize)>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths = fs::read_dir(root.join(directory))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "geox"));
    paths
        .map(|path| {
            let source = fs::read_to_string(&path).unwrap();
            let file = path.to_str().unwrap();
            let diagnostics = parse(&source, file).err();
            assert!(diagnostics.as_ref().is_none_or(|d| !d.is_empty()), "{file}");
            let spans = diagnostics.unwrap_or_default().into_iter().map(|d| {
                assert_eq!(d.code, Code::ParseSyntax, "{file}");
                let location = d.span.unwrap();
                assert_eq!(location.file, file);
                (location.span.start(), location.span.end())
            });
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            (name, spans.collect())
        })
        .collect()
}

#[test]
fn valid_examples_parse() {
    let actual = actual_spans("spec/examples/valid");
    assert!(!actual.is_empty());
    for (name, spans) in actual {
        assert_eq!(spans, [], "{name}");
    }
}

#[test]
fn invalid_examples_fail() {
    let actual = actual_spans("spec/examples/invalid");
    assert!(!actual.is_empty());
    for (name, spans) in actual {
        assert_ne!(spans, [], "{name}");
    }
}

#[test]
fn every_program_has_the_documented_spans() {
    let mut actual = actual_spans("spec/examples/valid");
    actual.extend(actual_spans("spec/examples/invalid"));
    actual.extend(actual_spans("fixtures/first-run"));
    assert_eq!(actual, expected_spans());
}
