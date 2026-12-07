//! The `PR rules` workflow prints file names and added lines from the pull request. A
//! file named `::error title=x::a.rs` must be shown, not run as a GitHub Actions
//! workflow command.

use std::path::Path;
#[cfg(unix)]
use std::process::Command;

fn workflow() -> Option<String> {
    // .github/ is not in the published crate; there is nothing to check there
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/pr-rules.yml"),
    )
    .ok()
}

#[test]
fn pr_controlled_text_is_printed_with_workflow_commands_stopped() {
    let Some(workflow) = workflow() else { return };
    let mut stopped = false;
    let mut printed = 0;
    for (n, line) in workflow.lines().enumerate() {
        let line = line.trim();
        if line.starts_with("echo \"::stop-commands::$") {
            stopped = true;
        } else if line == "echo \"::$token::\"" {
            stopped = false;
        } else if (line.starts_with("echo") || line.starts_with("printf"))
            && line.contains("\"$hits\"")
        {
            printed += 1;
            assert!(
                stopped,
                "pr-rules.yml:{} prints $hits without ::stop-commands::",
                n + 1
            );
        }
    }
    assert!(
        printed > 0,
        "the lint suppression step no longer prints $hits"
    );
    assert!(!stopped, "workflow commands are never resumed");
}

/// The `run:` script of the step whose name starts with `name`.
#[cfg(unix)]
fn step_script(workflow: &str, name: &str) -> String {
    let mut lines = workflow
        .lines()
        .skip_while(|l| !l.trim().starts_with(&format!("- name: {name}")))
        .skip_while(|l| l.trim() != "run: |")
        .skip(1);
    let first = lines.next().unwrap_or_default();
    let indent = first.len() - first.trim_start().len();
    std::iter::once(first)
        .chain(
            lines.take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() >= indent),
        )
        .map(|l| l.get(indent..).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(unix)]
#[test]
fn the_suppression_step_shows_a_crafted_file_name_without_running_it() {
    let Some(workflow) = workflow() else { return };
    let has = |tool: &str| Command::new(tool).arg("--version").output().is_ok();
    if !has("jq") || !has("bash") || !has("openssl") {
        eprintln!("skipped: needs bash, jq and openssl");
        return;
    }
    let script = step_script(&workflow, "No lint suppressions");
    assert!(script.contains("stop-commands"), "{script}");
    let dir = std::env::temp_dir().join(format!("pushbench-pr-rules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Built at run time, so this file's own diff does not trip the step it tests.
    let suppressed = format!(
        "@@ -1 +1 @@\n+#[{}(dead_code)] // ::error title=Fake::from a diff line",
        "allow"
    );
    let files = serde_json::json!([
        { "filename": "src/a.rs", "patch": suppressed },
        { "filename": "::error title=Fake::x/clippy.toml", "patch": "" },
        { "filename": "rustfmt.toml" }
    ]);
    std::fs::write(dir.join("files.json"), files.to_string()).unwrap();
    let out = Command::new("bash")
        .args(["-euo", "pipefail", "-c", &script])
        .env("RUNNER_TEMP", &dir)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    let stop = lines
        .iter()
        .position(|l| l.starts_with("::stop-commands::"))
        .expect("stops workflow commands");
    let token = lines[stop].trim_start_matches("::stop-commands::");
    let resume = lines
        .iter()
        .position(|l| *l == format!("::{token}::"))
        .expect("resumes workflow commands");
    for (i, line) in lines.iter().enumerate() {
        if line.contains("Fake") {
            assert!(stop < i && i < resume, "{stdout}");
        }
    }
    assert!(
        stdout.contains("::error title=Fake::x/clippy.toml is changed"),
        "{stdout}"
    );
    assert!(stdout.contains("rustfmt.toml is changed"), "{stdout}");
}
