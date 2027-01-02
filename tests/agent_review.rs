//! Agent review must be static, expose blockers and avoid echoing source data.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "geox-agent-review-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("geox.toml"),
            include_str!("../fixtures/first-run/geox.toml"),
        )
        .unwrap();
        Self(path)
    }

    fn review(&self, source: &str) -> serde_json::Value {
        fs::write(self.0.join("test.geox"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_geox"))
            .args(["agent", "review", "test.geox", "--json"])
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reports_known_blockers_without_opening_data_or_echoing_comments() {
    let project = Project::new();
    let report = project.review("from pings\n|> sort lon\n# private-secret-402\n");
    let review = &report["agent_review"];
    assert_eq!(review["status"], "blocked");
    let reasons: Vec<_> = review["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["reason"].as_str().unwrap())
        .collect();
    assert!(reasons.contains(&"nan_comparison"));
    assert!(reasons.contains(&"null_placement"));
    assert!(reasons.contains(&"sort_ties"));
    assert_eq!(review["output"][0]["type"], "Float64");
    assert_eq!(review["output"][0]["nullable"], true);
    assert!(!report.to_string().contains("private-secret-402"));
    assert!(!project.0.join("pings.csv").exists());
}

#[test]
fn no_static_blockers_is_unknown_not_an_execution_guarantee() {
    let project = Project::new();
    let report = project.review(include_str!("../fixtures/first-run/main.geox"));
    let review = &report["agent_review"];
    assert_eq!(review["schema_version"], 1);
    assert_eq!(review["status"], "unknown");
    assert!(review["blockers"].as_array().unwrap().is_empty());
    assert_eq!(review["output"][0]["name"], "cell");
    assert!(review["unknowns"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("authorization")));
}
