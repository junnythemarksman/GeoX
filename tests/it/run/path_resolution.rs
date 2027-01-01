use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use super::{
    during, geox_run, preview, replies, worker, Project, DONE, FIRST_RUN, MUST_NOT_START, PRIOR,
};

fn rejected(project: &Project, output: &str) {
    let error = project
        .execute(&project.manifest(), output, &replies(DONE))
        .expect_err(output);
    assert_eq!(error.code.as_str(), "GX-RUN-006", "{output}: {error}");
    assert_eq!(project.read("out/result.json"), PRIOR, "{output}");
    assert!(!project.root.join("out/new.json").exists(), "{output}");
}

#[test]
fn an_output_cannot_skip_a_missing_directory_or_use_a_file_as_one() {
    let project = Project::new("run-invalid-components");
    for output in [
        "out/result.json/",
        "out/result.json/.",
        "out/result.json/..",
        "out/result.json/../result.json",
        "out/missing/../result.json",
        "out/new.json/",
        "out/new.json/.",
        "out/result.json/../new.json",
        "out/missing/../new.json",
    ] {
        rejected(&project, output);
        project.assert_untouched();
    }
}

#[test]
fn the_same_directory_requirements_apply_inside_and_after_links() {
    let project = Project::new("run-invalid-link-components");
    let out = project.root.join("out");
    symlink("missing", out.join("dangling")).unwrap();
    rejected(&project, "out/dangling/..");
    rejected(&project, "out/dangling/../result.json");
    rejected(&project, "out/dangling/../new.json");
    symlink("target", out.join("latest")).unwrap();
    for target in [
        "result.json/",
        "result.json/.",
        "result.json/../result.json",
        "missing/../result.json",
        "new.json/",
        "new.json/.",
        "result.json/../new.json",
        "missing/../new.json",
    ] {
        symlink(target, out.join("target")).unwrap();
        rejected(&project, "out/latest");
        assert!(out.join("latest").is_symlink());
        fs::remove_file(out.join("target")).unwrap();
    }
    assert_eq!(fs::read_dir(out).unwrap().count(), 3);
}

#[test]
fn a_new_file_can_follow_a_link_and_a_real_parent_step() {
    let project = Project::new("run-valid-components");
    let out = project.root.join("out");
    fs::create_dir_all(out.join("nested/child")).unwrap();
    symlink("nested/child", out.join("alias")).unwrap();
    symlink("alias/../new.json", out.join("latest")).unwrap();
    let output = out.join("./alias/../new.json");
    project
        .execute(
            &project.manifest(),
            output.to_str().unwrap(),
            &replies(DONE),
        )
        .unwrap();
    assert!(out.join("latest").is_symlink());
    assert_eq!(
        project.read("out/nested/new.json"),
        "[{\"events\":2,\"cell\":\"a\"}]\n"
    );
    assert!(!out.join("new.json").exists());

    project
        .execute(
            &project.manifest(),
            "out/nested/../new.json",
            &replies(DONE),
        )
        .unwrap();
    assert_eq!(
        project.read("out/new.json"),
        project.read("out/nested/new.json")
    );
}

#[test]
fn a_directory_traversed_by_dot_dot_must_still_exist_at_publication() {
    let project = Project::new("run-removed-component");
    fs::create_dir(project.root.join("out/sub")).unwrap();
    let body = format!("pause\n{}", replies(DONE));
    let run = during(
        &project.root.join("data/pings.csv"),
        &project.directory,
        || {
            fs::remove_dir(project.root.join("out/sub")).unwrap();
        },
        || project.execute(&project.manifest(), "out/sub/../new.json", &body),
    );
    assert_eq!(run.unwrap_err().code.as_str(), "GX-RUN-006");
    project.assert_untouched();
}

fn static_checks(root: &Path) {
    for command in ["check", "plan"] {
        let result = Command::new(env!("CARGO_BIN_EXE_geox"))
            .current_dir(root)
            .args([command, "main.geox", "--json"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
    }
}

fn input_rejected(project: &Project, worker: &Path, exit: i32, code: &str) {
    static_checks(&project.root);
    let (status, run) = geox_run(&project.root, worker.as_os_str(), &FIRST_RUN);
    assert_eq!(status, Some(exit), "{run}");
    let (status, preview) = preview(&project.root, worker, "1");
    assert_eq!(status, exit, "{preview}");
    for report in [run, preview] {
        assert_eq!(report["diagnostics"][0]["code"], code);
        assert!(!report.to_string().contains("real.csv"));
        for key in ["run", "counts", "preview"] {
            assert!(report.get(key).is_none());
        }
    }
    project.assert_untouched();
}

#[test]
fn a_dataset_must_be_reachable_by_its_declared_path() {
    let project = Project::new("run-invalid-dataset-path");
    let worker = worker(&project.directory, MUST_NOT_START);
    let input = project.root.join("data/pings.csv");
    fs::rename(&input, project.root.join("data/real.csv")).unwrap();
    for target in [
        "missing/../real.csv",
        "real.csv/../real.csv",
        "real.csv/",
        "real.csv/.",
    ] {
        symlink(target, &input).unwrap();
        input_rejected(&project, &worker, 5, "GX-RUN-001");
        fs::remove_file(&input).unwrap();
    }
    // The manifest itself can also specify a trailing separator.
    let manifest = project.read("geox.toml").replace("pings.csv", "real.csv/");
    fs::write(project.root.join("geox.toml"), manifest).unwrap();
    input_rejected(&project, &worker, 5, "GX-RUN-001");
}

#[test]
fn a_broken_link_cannot_authorize_a_read_or_write_root() {
    let project = Project::new("run-invalid-roots");
    let worker = worker(&project.directory, MUST_NOT_START);
    let original = project.read("geox.toml");
    let manifest = project.root.join("geox.toml");
    let alias = project.root.join("alias");
    for step in ["missing", "main.geox"] {
        symlink(format!("{step}/../data"), &alias).unwrap();
        fs::write(&manifest, original.replace("[\"data\"]", "[\"alias\"]")).unwrap();
        input_rejected(&project, &worker, 4, "GX-POLICY-001");
        fs::remove_file(&alias).unwrap();

        symlink(format!("{step}/../out"), &alias).unwrap();
        fs::write(&manifest, original.replace("\"out\"", "\"alias\"")).unwrap();
        static_checks(&project.root);
        let (status, report) = geox_run(&project.root, worker.as_os_str(), &FIRST_RUN);
        assert_eq!(status, Some(4), "{report}");
        assert_eq!(report["diagnostics"][0]["code"], "GX-POLICY-001");
        project.assert_untouched();
        fs::remove_file(&alias).unwrap();
    }
}

#[test]
fn exact_file_roots_allow_only_the_named_files() {
    let project = Project::new("run-exact-file-roots");
    let source = project
        .read("geox.toml")
        .replace("[\"data\"]", "[\"data/pings.csv\", \"data/other.csv\"]")
        .replace(
            "[\"out\", \"data\"]",
            "[\"out/new.json\", \"out/result.json\"]",
        );
    fs::write(project.root.join("geox.toml"), source).unwrap();
    let manifest = project.manifest();
    project
        .execute(&manifest, "out/new.json", &replies(DONE))
        .unwrap();
    assert_eq!(
        project.read("out/new.json"),
        "[{\"events\":2,\"cell\":\"a\"}]\n"
    );
    let occupied = project
        .execute(&manifest, "out/result.json", MUST_NOT_START)
        .unwrap_err();
    assert_eq!(occupied.code.as_str(), "GX-RUN-006");
    assert_eq!(project.read("out/result.json"), PRIOR);
    let error = project
        .execute(&manifest, "out/other.json", MUST_NOT_START)
        .unwrap_err();
    assert_eq!(super::problem(&error), "outside_write_roots");
    assert!(!project.root.join("out/other.json").exists());
}

#[test]
fn exact_file_roots_must_be_traversable() {
    let project = Project::new("run-invalid-file-roots");
    let source = project
        .read("geox.toml")
        .replace("[\"out\", \"data\"]", "[\"alias\"]");
    fs::write(project.root.join("geox.toml"), source).unwrap();
    let alias = project.root.join("alias");
    for (target, output) in [
        ("out/new.json/", "out/new.json"),
        ("out/result.json/.", "out/result.json"),
        ("missing/../out/new.json", "out/new.json"),
        ("main.geox/../out/result.json", "out/result.json"),
    ] {
        symlink(target, &alias).unwrap();
        let error = project
            .execute(&project.manifest(), output, MUST_NOT_START)
            .unwrap_err();
        assert_eq!(super::problem(&error), "outside_write_roots");
        project.assert_untouched();
        fs::remove_file(&alias).unwrap();
    }
}

#[test]
fn publication_protects_both_targets_of_a_redirected_dataset_link() {
    let project = Project::new("run-retargeted-dataset");
    let input = project.root.join("data/pings.csv");
    fs::rename(&input, project.root.join("data/original.csv")).unwrap();
    symlink("original.csv", &input).unwrap();
    let manifest = project.manifest();
    let body = format!("pause\n{}", replies(DONE));
    let error = during(
        &input,
        &project.directory,
        || {
            fs::remove_file(&input).unwrap();
            symlink("../out/new.json", &input).unwrap();
        },
        || project.execute(&manifest, "out/new.json", &body),
    )
    .unwrap_err();
    assert_eq!(error.code.as_str(), "GX-POLICY-001");
    assert_eq!(super::problem(&error), "project_file");
    assert_eq!(fs::read_link(input).unwrap(), Path::new("../out/new.json"));
    project.assert_untouched();

    // The same loaded manifest must still protect the original target.
    let error = project
        .execute(&manifest, "data/original.csv", MUST_NOT_START)
        .unwrap_err();
    assert_eq!(super::problem(&error), "project_file");
    assert_eq!(project.read("data/original.csv"), "lon,lat\n1,2\n");
}

#[test]
fn reachable_links_work_alongside_unused_or_broken_roots() {
    let project = Project::new("run-valid-input-link");
    let root = &project.root;
    let input = root.join("data/pings.csv");
    fs::rename(&input, root.join("data/real.csv")).unwrap();
    fs::create_dir(root.join("data/sub")).unwrap();
    symlink("sub/../real.csv", &input).unwrap();
    symlink("missing/../data", root.join("broken")).unwrap();
    symlink("out/../data", root.join("valid")).unwrap();
    let manifest = project
        .read("geox.toml")
        .replace("[\"data\"]", "[\"absent\", \"broken\", \"valid\"]")
        .replace("\"out\"", "\"absent\", \"out\"");
    fs::write(root.join("geox.toml"), manifest).unwrap();
    let job = super::echoed_job(&project);
    let fd = job["input"]["inherited_fd"].as_i64().unwrap();
    assert_eq!(job["input"]["path"], format!("/proc/self/fd/{fd}"));
    assert!(!job.to_string().contains("real.csv"));
}

#[test]
fn competing_entries_created_while_the_worker_runs_are_never_replaced() {
    for case in ["file", "symlink", "hardlink"] {
        let project = Project::new(&format!("competing-{case}"));
        let input = project.root.join("data/pings.csv");
        let path = project.root.join("out/new.json");
        let body = format!("pause\n{}", replies(DONE));
        let result = during(
            &input,
            &project.directory,
            || match case {
                "file" => fs::write(&path, b"other writer").unwrap(),
                "symlink" => symlink("absent", &path).unwrap(),
                "hardlink" => fs::hard_link(&input, &path).unwrap(),
                _ => unreachable!(),
            },
            || project.execute(&project.manifest(), "out/new.json", &body),
        );
        let error = result.unwrap_err();
        match case {
            "hardlink" => {
                assert_eq!(error.code.as_str(), "GX-POLICY-001");
                assert_eq!(super::problem(&error), "project_file");
                assert_eq!(fs::read(path).unwrap(), b"lon,lat\n1,2\n");
            }
            "file" => {
                assert_eq!(error.code.as_str(), "GX-RUN-006");
                assert_eq!(fs::read(path).unwrap(), b"other writer");
            }
            "symlink" => {
                assert_eq!(error.code.as_str(), "GX-RUN-006");
                assert_eq!(fs::read_link(path).unwrap(), Path::new("absent"));
            }
            _ => unreachable!(),
        }
        assert_eq!(project.read("out/result.json"), PRIOR);
        assert_eq!(fs::read_dir(project.root.join("out")).unwrap().count(), 2);
    }
}

#[test]
fn the_longest_filename_needs_no_space_for_a_temporary_suffix() {
    use std::os::fd::AsRawFd;
    let project = Project::new("run-name-max");
    let out = fs::File::open(project.root.join("out")).unwrap();
    // SAFETY: 'out' holds a valid open directory descriptor.
    let limit = unsafe { libc::fpathconf(out.as_raw_fd(), libc::_PC_NAME_MAX) };
    assert!((1..=4096).contains(&limit));
    let longest = format!("out/{}", "a".repeat(limit as usize));
    let error = project
        .execute(&project.manifest(), &format!("{longest}x"), MUST_NOT_START)
        .unwrap_err();
    assert_eq!(error.code.as_str(), "GX-POLICY-001");
    project.assert_untouched();
    project
        .execute(&project.manifest(), &longest, &replies(DONE))
        .unwrap();
    assert_eq!(project.read(&longest), "[{\"events\":2,\"cell\":\"a\"}]\n");
}
