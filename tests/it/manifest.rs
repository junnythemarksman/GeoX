//! Loading geox.toml: accepted form, rejections with spans, path binding and
//! the intersection with an operator grant.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use geox::diagnostics::{Code, Diagnostic, ExitCode, Report};
use geox::manifest::{
    load, Field, Format, Manifest, OperatorGrant, PolicyTerms, ScalarType, MAX_MANIFEST_BYTES,
};
use serde_json::json;

const FIXTURE: &str = include_str!("../../fixtures/first-run/geox.toml");

/// An empty directory that belongs to one test, with links resolved.
fn directory(test: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("manifest")
        .join(test);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path.canonicalize().unwrap()
}

fn load_in(project: &Path, source: impl AsRef<[u8]>) -> Result<Manifest, Vec<Diagnostic>> {
    fs::write(project.join("geox.toml"), source).unwrap();
    load(&project.join("geox.toml"))
}

/// The fixture with one part replaced.
fn with(from: &str, to: &str) -> String {
    assert_eq!(FIXTURE.matches(from).count(), 1, "{from}");
    FIXTURE.replace(from, to)
}

/// The code and the spanned text of each error. An error without a span has
/// the text `-`.
fn errors(project: &Path, source: &str) -> Vec<(&'static str, String)> {
    let diagnostics = load_in(project, source).unwrap_err();
    let text = |d: &Diagnostic| match &d.span {
        Some(location) => {
            assert!(location.file.ends_with("geox.toml"));
            source[location.span.start()..location.span.end()].to_owned()
        }
        None => "-".to_owned(),
    };
    diagnostics
        .iter()
        .map(|d| (d.code.as_str(), text(d)))
        .collect()
}

#[track_caller]
fn assert_error(project: &Path, source: &str, code: Code, spanned: &str) {
    assert_eq!(
        errors(project, source),
        [(code.as_str(), spanned.to_owned())],
        "{source}"
    );
}

/// The `problem` of the only error, which must be a path error.
#[track_caller]
fn path_problem(project: &Path, source: &str) -> String {
    let diagnostics = load_in(project, source).unwrap_err();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, Code::ManifestPath);
    let actual = diagnostics[0].actual.as_ref().unwrap();
    actual["problem"].as_str().unwrap().to_owned()
}

#[test]
fn loads_the_fixture_without_its_data() {
    let project = directory("fixture");
    let manifest = load_in(&project, FIXTURE).unwrap();
    assert_eq!(manifest.project_name, "first-run");
    let pings = manifest.dataset("pings").unwrap();
    assert_eq!(pings.path, project.join("pings.csv"));
    assert!(!pings.path.exists());
    assert_eq!(pings.format, Format::Csv);
    let field = |name: &str| Field {
        name: name.into(),
        scalar: ScalarType::Float64,
        nullable: true,
    };
    assert_eq!(pings.schema, [field("lon"), field("lat")]);
    assert_eq!(
        manifest.policy.terms(),
        &PolicyTerms {
            read_roots: vec![project.clone()],
            write_roots: vec![project.join("out")],
            network: false,
            max_input_bytes: 10_485_760,
            max_output_rows: 10_000,
            timeout_ms: 10_000,
        }
    );
    assert_eq!(manifest.dataset("Pings"), None);
}

#[test]
fn accepts_every_type_format_and_equivalent_toml() {
    let project = directory("types");
    let schema = "z = 'Bool'\ny = 'Bool?'\nx = 'Int64'\nw = 'Int64?'\nv = 'Float64'\n\
                  u = 'String'\nt = 'String?'";
    let source =
        with("lon = \"Float64?\"\nlat = \"Float64?\"", schema).replace("\"csv\"", "\"parquet\"");
    let manifest = load_in(&project, source).unwrap();
    assert_eq!(manifest.datasets[0].format, Format::Parquet);
    let names: Vec<_> = manifest.datasets[0]
        .schema
        .iter()
        .map(|f| &f.name)
        .collect();
    assert_eq!(names, ["z", "y", "x", "w", "v", "u", "t"]);

    let inline = "policy = { read_roots = ['.'], write_roots = [], network = true, \
                  max_input_bytes = 0x10, max_output_rows = 1_000, timeout_ms = 1 }\r\n\
                  project = { name = 'p', language = '0.1' }\r\n";
    let manifest = load_in(&project, inline).unwrap();
    assert!(manifest.datasets.is_empty());
    assert_eq!(manifest.policy.terms().max_input_bytes, 16);
    assert_eq!(manifest.policy.terms().max_output_rows, 1000);
}

#[test]
fn invalid_toml() {
    let project = directory("syntax");
    for source in [
        "[project",
        "a = 1\na = 2",
        "[policy]\n[policy]",
        "a = \"\n\"",
    ] {
        let found = errors(&project, source);
        assert_eq!(found.len(), 1, "{source}");
        assert_eq!(found[0].0, "GX-MANIFEST-002", "{source}");
    }
    let duplicate = with(
        "lat = \"Float64?\"",
        "lat = \"Float64?\"\nlon = \"Float64\"",
    );
    assert_error(&project, &duplicate, Code::ManifestSyntax, "lon");

    let mut bytes = FIXTURE.as_bytes().to_vec();
    bytes[12] = 0xff;
    let diagnostics = load_in(&project, bytes).unwrap_err();
    assert_eq!(diagnostics[0].code, Code::ManifestSyntax);
    let span = diagnostics[0].span.as_ref().unwrap().span;
    assert_eq!((span.start(), span.end()), (12, 13));
}

#[test]
fn unknown_keys_everywhere() {
    let project = directory("unknown");
    for source in [
        with("[project]", "extra = 1\n[project]"),
        with("[project]", "[project]\nextra = 1"),
        with("[datasets.pings]", "[datasets.pings]\nextra = 1"),
        with("[policy]", "[policy]\nextra = 1"),
    ] {
        assert_error(&project, &source, Code::ManifestUnknownKey, "extra");
    }
    // The value may be a secret, so no part of the report repeats it.
    let secret = with("[project]", "[project]\npassword = \"hunter2\"");
    let report = Report::new(load_in(&project, secret).unwrap_err());
    assert!(!serde_json::to_string(&report).unwrap().contains("hunter2"));
}

#[test]
fn missing_keys() {
    let project = directory("missing");
    let missing = Code::ManifestMissingKey;
    for (removed, section) in [
        ("name = \"first-run\"\n", "project"),
        ("language = \"0.1\"\n", "project"),
        ("path = \"pings.csv\"\n", "pings"),
        ("format = \"csv\"\n", "pings"),
        ("read_roots = [\".\"]\n", "policy"),
        ("write_roots = [\"out\"]\n", "policy"),
        ("network = false\n", "policy"),
        ("max_input_bytes = 10485760\n", "policy"),
        ("max_output_rows = 10000\n", "policy"),
        ("timeout_ms = 10000\n", "policy"),
    ] {
        assert_error(&project, &with(removed, ""), missing, section);
    }
    let no_schema = with(
        "[datasets.pings.schema]\nlon = \"Float64?\"\nlat = \"Float64?\"\n",
        "",
    );
    assert_error(&project, &no_schema, missing, "pings");
    let two = ("GX-MANIFEST-004", "-".to_owned());
    assert_eq!(errors(&project, ""), [two.clone(), two]);
}

#[test]
fn every_dataset_schema_needs_a_field() {
    let project = directory("empty-schema");
    let schema = "[datasets.pings.schema]\nlon = \"Float64?\"\nlat = \"Float64?\"";
    for empty in ["[datasets.pings.schema]", "schema = {}"] {
        let source = with(schema, empty).replace("\"csv\"", "\"parquet\"");
        assert_error(&project, &source, Code::ManifestUnsupportedValue, "schema");
    }
    // A field with an invalid type still counts as a declaration.
    let invalid = with(schema, "schema = { x = 'Bad' }");
    assert_error(&project, &invalid, Code::ManifestUnsupportedValue, "'Bad'");
    load_in(&project, with(schema, "schema = { x = 'Int64' }")).unwrap();
}

#[test]
fn empty_schema_fails_before_worker_discovery() {
    let project = directory("empty-schema-cli");
    let source = with("lon = \"Float64?\"\nlat = \"Float64?\"\n", "");
    fs::write(project.join("geox.toml"), &source).unwrap();
    fs::write(project.join("main.geox"), "from pings\n").unwrap();
    fs::create_dir(project.join("out")).unwrap();
    let prior = project.join("out/prior.json");
    fs::write(&prior, "prior").unwrap();
    let start = source.find("schema").unwrap();
    for args in [
        &["check", "main.geox"][..],
        &["plan", "main.geox"],
        &["preview", "main.geox", "--limit", "1"],
        &["run", "main.geox", "--output", "out/result.json"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_geox"))
            .current_dir(&project)
            .env("GEOX_WORKER", project.join("missing-worker"))
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}: {report}");
        assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "GX-MANIFEST-006");
        assert_eq!(
            error["span"],
            json!({"file": "geox.toml", "start": start, "end": start + "schema".len()})
        );
        assert_eq!(error["expected"], json!({"min_fields": 1}));
        assert_eq!(error["actual"], json!({"fields": 0}));
        assert!(report.get(args[0]).is_none());
    }
    assert_eq!(fs::read_to_string(prior).unwrap(), "prior");
    assert!(!project.join("out/result.json").exists());
}

#[test]
fn wrong_types() {
    let project = directory("wrong-type");
    for (from, to, spanned) in [
        ("\"first-run\"", "7", "7"),
        ("\"0.1\"", "0.1", "0.1"),
        ("\"pings.csv\"", "[\"pings.csv\"]", "[\"pings.csv\"]"),
        ("lon = \"Float64?\"", "lon = true", "true"),
        ("[\".\"]", "\".\"", "\".\""),
        ("[\"out\"]", "[\"out\", 3]", "3"),
        ("false", "\"false\"", "\"false\""),
        ("10485760", "1e3", "1e3"),
        ("timeout_ms = 10000", "timeout_ms = \"10s\"", "\"10s\""),
    ] {
        assert_error(&project, &with(from, to), Code::ManifestWrongType, spanned);
    }
    for source in [
        "project = 1\ndatasets = 1\npolicy = 1",
        "[[project]]\n[[datasets]]\n[[policy]]",
    ] {
        let found = errors(&project, source);
        let codes: Vec<_> = found.iter().map(|(code, _)| *code).collect();
        assert_eq!(codes, ["GX-MANIFEST-005"; 3], "{source}");
    }
}

#[test]
fn unsupported_values() {
    let project = directory("unsupported");
    for (from, to, spanned) in [
        ("\"0.1\"", "\"0.2\"", "\"0.2\""),
        ("\"0.1\"", "\"0.1.0\"", "\"0.1.0\""),
        ("\"csv\"", "\"CSV\"", "\"CSV\""),
        ("\"csv\"", "\"json\"", "\"json\""),
        ("lon = \"Float64?\"", "lon = \"float64\"", "\"float64\""),
        ("lon = \"Float64?\"", "lon = \"Float64??\"", "\"Float64??\""),
        ("lon = \"Float64?\"", "lon = \"Longitude\"", "\"Longitude\""),
        ("lon = \"Float64?\"", "lon = \"\"", "\"\""),
    ] {
        let source = with(from, to);
        assert_error(&project, &source, Code::ManifestUnsupportedValue, spanned);
    }
}

#[test]
fn limits_are_positive_toml_integers() {
    let project = directory("limits");
    for value in ["0", "-1", "9223372036854775808", "0xffffffffffffffffff"] {
        for limit in [
            "max_input_bytes = 10485760",
            "max_output_rows = 10000",
            "timeout_ms = 10000",
        ] {
            let key = limit.split(' ').next().unwrap();
            let source = with(limit, &format!("{key} = {value}"));
            assert_error(&project, &source, Code::ManifestOutOfRange, value);
        }
    }
    let most = with("10485760", "9223372036854775807");
    let manifest = load_in(&project, most).unwrap();
    assert_eq!(manifest.policy.terms().max_input_bytes, i64::MAX as u64);
}

#[test]
fn names_must_be_grammar_identifiers() {
    let project = directory("names");
    for name in [
        "\"\"",
        "\" a\"",
        "\"a \"",
        "\"a#b\"",
        "a-b",
        "1a",
        "\"a.b\"",
        "\"caf\u{e9}\"",
        "from",
        "null",
        "\"a\\u0000\"",
        "\"x\\\"; DROP TABLE t\"",
    ] {
        let field = with("lon =", &format!("{name} ="));
        assert_error(&project, &field, Code::ManifestInvalidName, name);
        let dataset = FIXTURE.replace("datasets.pings", &format!("datasets.{name}"));
        assert_error(&project, &dataset, Code::ManifestInvalidName, name);
    }
    for name in ["_", "From", "count", "a1"] {
        load_in(&project, with("lon =", &format!("{name} ="))).unwrap();
    }
    for name in ["\"\"", "\"-a\"", "\"a b\"", "\"../a\"", "\"a\\n\""] {
        let source = with("\"first-run\"", name);
        assert_error(&project, &source, Code::ManifestInvalidName, name);
    }
}

#[test]
fn reports_all_errors_in_source_order() {
    let project = directory("order");
    let source = with("\"0.1\"", "\"9\"")
        .replace("\"csv\"", "\"x\"")
        .replace("network = false", "network = 0");
    let expected = [
        ("GX-MANIFEST-006", "\"9\"".to_owned()),
        ("GX-MANIFEST-006", "\"x\"".to_owned()),
        ("GX-MANIFEST-005", "0".to_owned()),
    ];
    assert_eq!(errors(&project, &source), expected);
    let report = Report::new(load_in(&project, source).unwrap_err());
    assert_eq!(report.exit_code(), ExitCode::InvalidProgram);
}

#[test]
fn rejects_paths_that_leave_the_project_in_every_path_key() {
    let project = directory("paths");
    for (path, problem) in [
        ("", "empty"),
        ("/etc/passwd", "absolute"),
        ("//etc/passwd", "absolute"),
        ("..", "parent_component"),
        ("../secret.csv", "parent_component"),
        ("data/../../secret.csv", "parent_component"),
        ("./a/..", "parent_component"),
        ("a\\u0000b", "unresolvable"),
    ] {
        for from in ["\"pings.csv\"", "\".\"", "\"out\""] {
            let source = with(from, &format!("\"{path}\""));
            assert_eq!(path_problem(&project, &source), problem, "{from} {path}");
        }
    }
    // The canonical project path itself is absolute, so it is rejected too.
    let source = with("\"pings.csv\"", &format!("'{}/a'", project.display()));
    assert_eq!(path_problem(&project, &source), "absolute");
    let long = with("\"pings.csv\"", &format!("\"{}\"", "a/".repeat(100_000)));
    assert_eq!(path_problem(&project, &long), "unresolvable");
}

#[test]
fn dataset_paths_stay_in_the_read_roots() {
    let project = directory("roots");
    let source = |root: &str, path: &str| {
        with("\".\"", root).replace("\"pings.csv\"", &format!("\"{path}\""))
    };
    for path in ["data/a.csv", "./data//a.csv", "data/b/c.csv"] {
        load_in(&project, source("\"data\"", path)).unwrap();
    }
    for path in ["a.csv", "database/a.csv", "Data/a.csv"] {
        let source = source("\"data\"", path);
        assert_eq!(path_problem(&project, &source), "outside_read_roots");
    }
    let none = with("[\".\"]", "[]");
    assert_eq!(path_problem(&project, &none), "outside_read_roots");
    let diagnostic = &load_in(&project, source("\"data\"", "x\\u001b[2J.csv")).unwrap_err()[0];
    assert!(!diagnostic.to_string().contains('\u{1b}'));
}

#[cfg(unix)]
#[test]
fn symbolic_links_cannot_escape() {
    use std::os::unix::fs::symlink;

    let base = directory("links");
    let project = base.join("project");
    fs::create_dir_all(project.join("data")).unwrap();
    fs::create_dir(base.join("outside")).unwrap();
    fs::write(base.join("outside/secret.csv"), "").unwrap();
    let link = |target: &str, name: &str| symlink(target, project.join(name)).unwrap();
    link("../outside", "directory");
    link("../outside/secret.csv", "file.csv");
    link("../outside/missing.csv", "dangling.csv");
    link("/nonexistent/x.csv", "absolute.csv");
    link("dangling.csv", "chain.csv");
    link("loop.csv", "loop.csv");
    link("data/inside.csv", "inside.csv");

    let dataset = |path: &str| with("\"pings.csv\"", &format!("\"{path}\""));
    for path in [
        "directory/secret.csv",
        "directory/missing.csv",
        "file.csv",
        "dangling.csv",
        "absolute.csv",
        "chain.csv",
    ] {
        assert_eq!(path_problem(&project, &dataset(path)), "outside_project");
    }
    assert_eq!(path_problem(&project, &dataset("loop.csv")), "unresolvable");
    for root in ["\".\"", "\"out\""] {
        let source = with(root, "\"directory\"");
        assert_eq!(path_problem(&project, &source), "outside_project");
    }
    // The report must not say where the link leads.
    let report = Report::new(load_in(&project, dataset("file.csv")).unwrap_err());
    assert!(!serde_json::to_string(&report).unwrap().contains("secret"));

    // A link inside the project resolves, even to a missing file, and the root
    // check applies to its target.
    let manifest = load_in(&project, dataset("inside.csv")).unwrap();
    assert_eq!(manifest.datasets[0].path, project.join("data/inside.csv"));
    link("../pings.csv", "data/up.csv");
    let narrow = dataset("data/up.csv").replace("[\".\"]", "[\"data\"]");
    assert_eq!(path_problem(&project, &narrow), "outside_read_roots");
}

#[cfg(unix)]
#[test]
fn loading_does_not_open_the_dataset() {
    use std::os::unix::fs::PermissionsExt;

    let project = directory("unopened");
    let data = project.join("pings.csv");
    fs::write(&data, "lon,lat\n").unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o000)).unwrap();
    load_in(&project, FIXTURE).unwrap();
}

#[test]
fn unreadable_manifests() {
    let project = directory("unreadable");
    let unreadable = |path: &Path| {
        let diagnostics = load(path).unwrap_err();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, Code::ManifestUnreadable);
        assert_eq!(diagnostics[0].span, None);
    };
    unreadable(&project.join("geox.toml"));
    unreadable(&project);
    #[cfg(unix)]
    unreadable(Path::new("/dev/zero"));

    let limit = usize::try_from(MAX_MANIFEST_BYTES).unwrap();
    let mut source = FIXTURE.to_owned() + "#";
    source.push_str(&"x".repeat(limit - source.len()));
    load_in(&project, &source).unwrap();
    fs::write(project.join("big.toml"), source + "x").unwrap();
    unreadable(&project.join("big.toml"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_manifest_link_accepts_a_regular_target_and_rejects_a_fifo_without_a_writer() {
    use std::os::unix::fs::symlink;
    use std::process::Command;
    use std::sync::mpsc;

    let project = directory("manifest-fifo");
    fs::create_dir(project.join("config")).unwrap();
    let path = project.join("geox.toml");
    let target = project.join("config/current.toml");
    fs::write(&target, FIXTURE).unwrap();
    symlink(&target, &path).unwrap();
    let manifest = load(&path).unwrap();
    assert_eq!(manifest.datasets[0].path, project.join("pings.csv"));

    fs::remove_file(&target).unwrap();
    assert!(Command::new("mkfifo")
        .arg(&target)
        .status()
        .unwrap()
        .success());
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || sender.send(load(&path)).unwrap());
    let result = receiver.recv_timeout(Duration::from_secs(5));
    if result.is_err() {
        // Wake a blocked reader on regression and close both ends.
        drop(
            fs::File::options()
                .read(true)
                .write(true)
                .open(&target)
                .unwrap(),
        );
        panic!("the loader did not reject the FIFO before opening it");
    }
    reader.join().unwrap();
    let errors = result.unwrap().unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code, Code::ManifestUnreadable);
    assert_eq!(errors[0].span, None);
}

fn terms(read: &[&Path], write: &[&Path], network: bool, limit: u64) -> PolicyTerms {
    let owned = |paths: &[&Path]| paths.iter().map(|p| p.to_path_buf()).collect();
    PolicyTerms {
        read_roots: owned(read),
        write_roots: owned(write),
        network,
        max_input_bytes: limit,
        max_output_rows: limit,
        timeout_ms: limit,
    }
}

#[test]
fn a_grant_limits_the_request() {
    let project = directory("grant");
    let request = with("network = false", "network = true")
        .replace("[\".\"]", "[\"a\", \"b/c\", \".\"]")
        .replace("10485760", "9223372036854775807");
    let policy = load_in(&project, request).unwrap().policy;

    // The operator grants part of the project and something never requested.
    let (b, other) = (project.join("b"), project.parent().unwrap().join("other"));
    let grant = OperatorGrant::new(terms(&[&b, &other], &[&other], false, 500)).unwrap();
    let granted = policy.intersect(&grant);
    assert_eq!(
        granted.terms(),
        &terms(&[&b, &b.join("c")], &[], false, 500)
    );

    // A wider grant leaves the request as it is.
    let root = Path::new("/");
    let grant = OperatorGrant::new(terms(&[root], &[root], true, u64::MAX)).unwrap();
    let granted = policy.intersect(&grant);
    let mut requested = policy.terms().clone();
    requested.read_roots.sort();
    assert_eq!(granted.terms(), &requested);

    // Granting nothing leaves nothing.
    let grant = OperatorGrant::new(terms(&[], &[], false, 0)).unwrap();
    assert_eq!(policy.intersect(&grant).terms(), &terms(&[], &[], false, 0));
}

#[test]
fn grant_intersection_uses_path_components_and_independent_limits() {
    let project = directory("grant-boundaries");
    let source = FIXTURE
        .replace("pings.csv", "data/pings.csv")
        .replace("read_roots = [\".\"]", "read_roots = [\"data\"]");
    let request = load_in(&project, source).unwrap().policy;
    let sibling_read = project.join("data-extra");
    let sibling_write = project.join("out-extra");
    let grant = OperatorGrant::new(PolicyTerms {
        read_roots: vec![sibling_read],
        write_roots: vec![sibling_write],
        network: true,
        max_input_bytes: 1,
        max_output_rows: u64::MAX,
        timeout_ms: 2,
    })
    .unwrap();
    let effective = request.intersect(&grant);
    assert!(effective.terms().read_roots.is_empty());
    assert!(effective.terms().write_roots.is_empty());
    assert!(!effective.terms().network);
    assert_eq!(effective.terms().max_input_bytes, 1);
    assert_eq!(effective.terms().max_output_rows, 10_000);
    assert_eq!(effective.terms().timeout_ms, 2);
}

#[cfg(unix)]
#[test]
fn operator_roots_are_absolute_and_resolved() {
    let base = directory("operator");
    fs::create_dir(base.join("real")).unwrap();
    std::os::unix::fs::symlink("real", base.join("alias")).unwrap();
    let relative = terms(&[Path::new("data")], &[], false, 1);
    assert!(OperatorGrant::new(relative).is_err());

    let policy = load_in(&base.join("real"), FIXTURE).unwrap().policy;
    let alias = base.join("real/../alias");
    let grant = OperatorGrant::new(terms(&[&alias], &[], false, 1)).unwrap();
    let granted = policy.intersect(&grant);
    assert_eq!(granted.terms().read_roots, [base.join("real")]);
}

#[cfg(unix)]
#[test]
fn operator_roots_may_be_missing_but_cannot_skip_directory_steps() {
    let base = directory("operator-directory-steps");
    fs::create_dir(base.join("real")).unwrap();
    fs::write(base.join("file"), "").unwrap();
    std::os::unix::fs::symlink("missing/../real", base.join("broken")).unwrap();
    for path in ["broken", "missing/../future", "file/../real", "file/"] {
        let path = base.join(path);
        assert!(OperatorGrant::new(terms(&[&path], &[], false, 1)).is_err());
        assert!(OperatorGrant::new(terms(&[], &[&path], false, 1)).is_err());
    }
    let future = base.join("missing/future");
    OperatorGrant::new(terms(&[&future], &[&future], false, 1)).unwrap();
    let file = base.join("file");
    OperatorGrant::new(terms(&[&file], &[&file], false, 1)).unwrap();
}

#[test]
fn details_are_structured() {
    let project = directory("details");
    let diagnostics = load_in(&project, with("\"csv\"", "\"xls\"")).unwrap_err();
    assert_eq!(
        serde_json::to_value(&diagnostics[0]).unwrap(),
        json!({
            "code": "GX-MANIFEST-006",
            "phase": "manifest",
            "severity": "error",
            "message": "`datasets.pings.format` does not support the value `xls`.",
            "span": {
                "file": project.join("geox.toml").to_str().unwrap(),
                "start": 92,
                "end": 97
            },
            "expected": {"one_of": ["csv", "parquet"]},
            "actual": {"value": "xls"},
            "hint": null,
            "fixes": []
        })
    );
}

/// Damaged manifests never panic, and every span fits the file.
#[test]
fn survives_mutations() {
    let project = directory("mutations");
    let noise = [
        "",
        "\"",
        "'",
        "[",
        "]",
        "{",
        "}",
        "=",
        ".",
        "\n",
        "\r",
        "#",
        "\0",
        "\u{feff}",
        "\u{1f30d}",
        "\\",
        "\"\"\"",
        "-",
        "9e999",
        ",",
    ];
    for at in 0..FIXTURE.len() {
        for text in noise {
            for removed in [0, 1, 9] {
                let end = (at + removed).min(FIXTURE.len());
                let source = [&FIXTURE[..at], text, &FIXTURE[end..]].concat();
                for diagnostic in load_in(&project, &source).err().unwrap_or_default() {
                    assert_eq!(diagnostic.code.exit_code(), ExitCode::InvalidProgram);
                    if let Some(location) = diagnostic.span {
                        let span = location.span;
                        assert!(source.get(span.start()..span.end()).is_some(), "{source}");
                    }
                }
            }
        }
    }
}

/// Inputs near the size limit that aim at recursion or quadratic work.
#[test]
fn hostile_sizes_finish() {
    let project = directory("sizes");
    let limit = usize::try_from(MAX_MANIFEST_BYTES).unwrap();
    let many = |item: &dyn Fn(usize) -> String| {
        let mut text = String::new();
        for i in 0.. {
            let next = item(i);
            if text.len() + next.len() > limit - 1000 {
                break;
            }
            text.push_str(&next);
        }
        text
    };
    let roots = with("[\".\"]", &format!("[{}]", "\"r\",".repeat(100_000)));
    let datasets = many(&|i| format!("[datasets.d{i}]\npath='x/{i}'\nformat='csv'\nschema={{}}\n"));
    let sources = [
        ("arrays", format!("a = {}", "[".repeat(limit - 10))),
        ("tables", format!("a = {}", "{a=".repeat(limit / 3 - 10))),
        ("dots", "a.".repeat(limit / 2 - 10) + "a = 1"),
        ("headers", many(&|i| format!("[a{i}.b.c.d]\n"))),
        ("keys", many(&|i| format!("k{i}=1\n"))),
        ("roots", roots),
        ("datasets", FIXTURE.to_owned() + &datasets),
        (
            "name",
            with(
                "\"first-run\"",
                &format!("\"{}\"", "\\u0001".repeat(100_000)),
            ),
        ),
    ];
    for (name, source) in sources {
        let start = Instant::now();
        let _ = load_in(&project, source);
        let elapsed = start.elapsed();
        println!("{name}: {elapsed:?}");
        assert!(elapsed < Duration::from_secs(20), "{name}: {elapsed:?}");
    }
}
