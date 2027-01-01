//! Compare incremental results against an independent clean pipeline and CLI.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use geox::incremental::{Check, Session, Status::*};
use geox::manifest::load;
use geox::semantics::check;
use geox::syntax::{lexer::decode, parser::parse};
use serde_json::{json, Value};

use crate::cli::project_without_data;

const MAIN: &[u8] = include_bytes!("../../fixtures/first-run/main.geox");
const MANIFEST: &str = include_str!("../../fixtures/first-run/geox.toml");

#[track_caller]
fn parity(session: &mut Session, dir: &Path, file: &str, source: &[u8]) -> Check {
    let path = dir.join("geox.toml");
    let clean = decode(source, file)
        .map_err(|error| vec![error])
        .and_then(|text| parse(text, file))
        .and_then(|tree| check(&tree, &load(&path)?, file));
    let report = session.check(file, source);
    assert_eq!(
        report.result.as_deref().map_err(Arc::as_ref),
        clean.as_ref().map_err(Vec::as_slice)
    );
    let disabled = Session::uncached(&path).check(file, source);
    assert_eq!(disabled.syntax, Disabled);
    assert!(matches!(disabled.types, Disabled | Skipped));
    assert_eq!(disabled.result, report.result);
    report
}

#[test]
fn whole_fixture_rechecks_match_cli_including_negative_cases_and_spans() {
    let dir = project_without_data("incremental-fixture");
    let mut session = Session::new(dir.join("geox.toml"));
    let files = [
        "main.geox",
        "invalid-resolution.geox",
        "nullable-input.geox",
        "invalid-syntax.geox",
        "unknown-field.geox",
    ];
    for round in 0..3 {
        // Change just one buffer to a different valid resolution.
        if round == 2 {
            let edited = std::str::from_utf8(MAIN)
                .unwrap()
                .replace("resolution: 2", "resolution: 3");
            assert_eq!(edited.len(), MAIN.len());
            fs::write(dir.join("main.geox"), edited).unwrap();
        }
        for file in files {
            let source = fs::read(dir.join(file)).unwrap();
            let report = parity(&mut session, &dir, file, &source);
            let expected = match (round, file) {
                (0, _) => Cold,
                (2, "main.geox") => SourceChanged,
                _ => Hit,
            };
            assert_eq!(report.syntax, expected);
            assert_eq!(
                report.types,
                if file == "invalid-syntax.geox" {
                    Skipped
                } else {
                    expected
                }
            );
            let output = Command::new(env!("CARGO_BIN_EXE_geox"))
                .args(["check", file, "--json"])
                .current_dir(&dir)
                .output()
                .unwrap();
            let cli: Value = serde_json::from_slice(&output.stdout).unwrap();
            match report.result {
                Ok(program) => {
                    assert!(output.status.success());
                    let fields: Vec<_> = program.output.iter().map(|field| {
                        json!({"name":program.field(field.field).name, "type":field.ty.to_string()})
                    }).collect();
                    assert_eq!(
                        cli["check"],
                        json!({"file":file, "dataset":program.dataset, "output":fields})
                    );
                }
                Err(errors) => {
                    assert_eq!(output.status.code(), Some(2));
                    assert_eq!(cli["diagnostics"], json!(&*errors));
                }
            }
        }
    }
}

#[test]
fn filenames_and_every_byte_affect_diagnostic_identity() {
    let dir = project_without_data("incremental-names");
    let mut session = Session::new(dir.join("geox.toml"));
    for file in ["a.geox", "b.geox", "./a.geox"] {
        for (index, source) in [
            &b"from pings |> select aa, bb"[..],
            b" from pings |>select aa, bb",
            b"from pings # \xff",
            b"from pings # \xfe",
        ]
        .into_iter()
        .enumerate()
        {
            let first = parity(&mut session, &dir, file, source);
            assert_eq!(first.syntax, if index == 0 { Cold } else { SourceChanged });
            let next = parity(&mut session, &dir, file, source);
            assert_eq!(next.syntax, Hit);
            assert!(Arc::ptr_eq(
                &first.result.unwrap_err(),
                &next.result.unwrap_err()
            ));
        }
    }
}

#[test]
fn schema_policy_comments_and_manifest_errors_are_observed() {
    let dir = project_without_data("incremental-schema");
    let path = dir.join("geox.toml");
    let mut session = Session::new(&path);
    let mut run = |source: &[u8]| parity(&mut session, &dir, "t.geox", source);
    let first = run(MAIN).result.unwrap();
    assert!(Arc::ptr_eq(&first, &run(MAIN).result.unwrap()));
    let policy = MANIFEST.replace("10000", "20000");
    let schema = policy.replace("lon =", "lng =");
    for text in [&policy, &format!("{policy}# comment"), &schema] {
        let mtime = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
        let report = run(MAIN);
        assert_eq!((report.syntax, report.types), (Hit, ManifestChanged));
        assert_eq!(report.result.is_err(), text == &schema);
        assert_eq!(run(MAIN).types, Hit);
    }
    // An invalid or absent manifest must mask the old binding error.
    for invalid in [Some("!"), Some("    !"), None] {
        match invalid {
            Some(text) => fs::write(&path, text).unwrap(),
            None => fs::remove_file(&path).unwrap(),
        }
        let report = run(MAIN);
        assert_eq!((report.syntax, report.types), (Hit, Skipped));
        assert!(report.result.unwrap_err()[0]
            .code
            .as_str()
            .starts_with("GX-MANIFEST-"));
    }
    fs::write(&path, &schema).unwrap();
    assert_eq!(run(MAIN).types, Cold);
    fs::remove_file(&path).unwrap();
    assert_eq!(
        run(b"!").result.unwrap_err()[0].code.as_str(),
        "GX-PARSE-001"
    );
}

#[cfg(unix)]
#[test]
fn unchanged_toml_revalidates_links_and_containment_on_every_hit() {
    use std::os::unix::fs::symlink;

    let base = project_without_data("incremental-links");
    let dir = base.join("project");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("geox.toml"), MANIFEST).unwrap();
    let path = dir.join("geox.toml");
    let data = dir.join("pings.csv");
    let mut session = Session::new(&path);
    let mut run = || parity(&mut session, &dir, "t.geox", MAIN);
    assert_eq!(run().types, Cold);
    symlink("other.csv", &data).unwrap();
    assert_eq!(run().types, ManifestChanged);
    assert_eq!(run().types, Hit);
    fs::remove_file(&data).unwrap();
    symlink("../outside.csv", &data).unwrap();
    assert_eq!(
        run().result.unwrap_err()[0].code.as_str(),
        "GX-MANIFEST-009"
    );
    fs::remove_file(&data).unwrap();
    assert_eq!(run().types, Cold);
    // A policy root can move independently of the dataset.
    let output = dir.join("out");
    symlink("new-output", &output).unwrap();
    assert_eq!(run().types, ManifestChanged);
    assert_eq!(run().types, Hit);
    symlink("out", dir.join("new-output")).unwrap();
    let looped = run();
    assert_eq!((looped.syntax, looped.types), (Hit, Skipped));
    assert_eq!(
        looped.result.unwrap_err()[0].actual.as_ref().unwrap()["problem"],
        "unresolvable"
    );
    fs::remove_file(dir.join("new-output")).unwrap();
    assert_eq!(run().types, Cold);
    fs::remove_file(&path).unwrap();
    symlink("../geox.toml", &path).unwrap();
    assert_eq!(
        run().result.unwrap_err()[0].code.as_str(),
        "GX-MANIFEST-001"
    );
    fs::remove_file(&path).unwrap();
    fs::write(&path, MANIFEST).unwrap();
    assert_eq!(run().types, Cold);
}

#[test]
fn repeated_roots_cannot_pin_large_resolved_paths_in_a_small_manifest() {
    let dir = project_without_data("incremental-paths").join("x".repeat(128));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("geox.toml");
    let mut session = Session::new(&path);
    let mut run = || parity(&mut session, &dir, "t.geox", MAIN);
    fs::write(&path, MANIFEST).unwrap();
    assert_eq!(run().types, Cold);
    let expanded = MANIFEST.replace("[\"out\"]", &format!("[{}]", "\".\",".repeat(2048)));
    assert!(expanded.len() < 32 * 1024);
    fs::write(&path, expanded).unwrap();
    for _ in 0..2 {
        let report = run();
        assert!(report.result.is_ok());
        assert_eq!((report.syntax, report.types), (Hit, TooLarge));
    }
    fs::write(&path, MANIFEST).unwrap();
    assert_eq!(run().types, Cold);
    assert_eq!(run().types, Hit);
}

#[test]
fn bounded_admission_and_lru_eviction_do_not_change_checks() {
    let dir = project_without_data("incremental-limits");
    let path = dir.join("geox.toml");
    let mut session = Session::new(&path);
    for file in 0..8 {
        assert_eq!(session.check(&file.to_string(), MAIN).types, Cold);
    }
    assert_eq!(session.check("0", MAIN).types, Hit);
    assert_eq!(session.check("8", MAIN).types, Cold);
    assert_eq!(session.check("0", MAIN).types, Hit);
    assert_eq!(session.check("1", MAIN).types, Cold);

    let mut source = MAIN.to_vec();
    source.resize(32 * 1024, b' ');
    let mut run = |file: &str, source: &[u8]| parity(&mut session, &dir, file, source);
    assert_eq!(run("0", &source).types, SourceChanged);
    assert_eq!(run("0", &source).types, Hit);
    source.push(b' ');
    assert_eq!(run("0", &source).types, TooLarge);
    assert_eq!(run("0", MAIN).types, Cold);
    assert_eq!(run(&"é".repeat(256), MAIN).syntax, Cold);
    assert_eq!(run(&"é".repeat(256), MAIN).syntax, Hit);
    assert_eq!(run(&"x".repeat(513), MAIN).syntax, TooLarge);
    let mut errors = format!("from pings{}", " |> filter missing".repeat(32));
    assert_eq!(run("bad", errors.as_bytes()).result.unwrap_err().len(), 32);
    assert_eq!(run("bad", errors.as_bytes()).types, Hit);
    errors.push_str(" |> filter missing");
    assert_eq!(run("bad", errors.as_bytes()).result.unwrap_err().len(), 33);
    assert_eq!(run("bad", errors.as_bytes()).syntax, Cold);
    fs::write(&path, format!("{MANIFEST}#{}", "x".repeat(32 * 1024))).unwrap();
    for _ in 0..2 {
        let report = run("0", MAIN);
        assert_eq!((report.syntax, report.types), (Hit, TooLarge));
        let many = run("bad", &b"|> "[..].repeat(64));
        assert!(many.result.unwrap_err().len() > 32);
        assert_eq!(many.syntax, Cold);
    }
}
