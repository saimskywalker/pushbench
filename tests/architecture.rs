//! The layers in `src/`, checked by reading the source (test modules excluded):
//!
//! - `core/` is pure: no files, network, processes, environment or printing, and it
//!   imports nothing from `infra/` or `cli/`.
//! - `infra/` does the I/O and does not print or import `cli/`.
//! - Only `infra/send.rs` opens network connections, and only `infra/device.rs` runs
//!   other programs.
//! - `cli/` reads and writes files only through `infra/`.

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Each source file under `src/` as (path with `/`, code before its test module).
fn code() -> Vec<(String, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or("").to_string();
            let rel = p
                .strip_prefix(&src)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, code)
        })
        .collect()
}

fn forbid(files: &[(String, String)], applies: impl Fn(&str) -> bool, words: &[&str], why: &str) {
    let mut found = Vec::new();
    for (path, code) in files.iter().filter(|(p, _)| applies(p)) {
        for (n, line) in code.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for word in words.iter().filter(|w| line.contains(**w)) {
                found.push(format!("src/{path}:{}: `{word}`", n + 1));
            }
        }
    }
    assert!(found.is_empty(), "{why}:\n{}", found.join("\n"));
}

#[test]
fn the_layers_exist() {
    let files = code();
    for dir in ["core/", "infra/", "cli/"] {
        assert!(
            files.iter().any(|(p, _)| p.starts_with(dir)),
            "no src/{dir}"
        );
    }
}

#[test]
fn core_is_pure() {
    forbid(
        &code(),
        |p| p.starts_with("core/"),
        &[
            "crate::infra",
            "crate::cli",
            "std::fs",
            "std::io",
            "std::net",
            "std::process",
            "std::env",
            "reqwest",
            "dirs::",
            ".exists()",
            ".is_file()",
            ".is_dir()",
            "read_dir",
            "print!",
            "println!",
        ],
        "core/ must not do I/O or depend on infra/ or cli/",
    );
}

#[test]
fn infra_does_not_print_or_depend_on_the_cli() {
    forbid(
        &code(),
        |p| p.starts_with("infra/"),
        &["crate::cli", "print!", "println!"],
        "infra/ returns values and errors; cli/ prints them",
    );
}

#[test]
fn only_send_opens_network_connections() {
    forbid(
        &code(),
        |p| p != "infra/send.rs",
        &["reqwest", "std::net", "TcpStream", "UdpSocket"],
        "network access belongs in infra/send.rs, which checks every host",
    );
}

#[test]
fn only_device_runs_other_programs() {
    forbid(
        &code(),
        |p| p != "infra/device.rs",
        &["std::process::Command", "Command::new", "process::Stdio"],
        "running xcrun and adb belongs in infra/device.rs",
    );
}

#[test]
fn the_cli_reaches_files_through_infra() {
    forbid(
        &code(),
        |p| p.starts_with("cli/"),
        &["std::fs", "File::"],
        "cli/ reads and writes files through infra/",
    );
}
