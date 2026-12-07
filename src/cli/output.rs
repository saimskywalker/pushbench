//! How results and lint findings look in a terminal.

use crate::core::lint::{Finding, Level};
use serde_json::Value;

pub fn print_findings(findings: &[Finding], file: Option<&str>) {
    for f in findings {
        let level = if f.level == Level::Error {
            "error"
        } else {
            "warning"
        };
        let file = file.map_or(String::new(), |p| format!("{p}: "));
        eprintln!("{level}: {file}{}: {}", f.at, f.message);
    }
}

pub fn print_result(r: &Value) {
    let target = r["target"].as_str().unwrap_or("?");
    let via = r["via"]
        .as_str()
        .map_or(String::new(), |v| format!(" ({v})"));
    if let Some(request) = r.get("request") {
        println!(
            "→ {target}{via} would get:\n{}",
            serde_json::to_string_pretty(request).unwrap_or_default()
        );
    } else if r["ok"] == true {
        let id = r["id"]
            .as_str()
            .map_or(String::new(), |i| format!("  id {i}"));
        println!("✓ {target}{via}  sent{id}");
    } else if let Some(e) = r["error"].as_str() {
        println!("✗ {target}  could not send: {e}");
    } else {
        let status = r["status"]
            .as_u64()
            .map_or(String::new(), |s| format!(" (HTTP {s})"));
        println!(
            "✗ {target}{via}  {}{status}",
            r["code"].as_str().unwrap_or("rejected")
        );
        if let Some(x) = r.get("explanation") {
            println!(
                "    {}\n    fix: {}",
                x["meaning"].as_str().unwrap_or(""),
                x["fix"].as_str().unwrap_or("")
            );
        }
        if let Some(d) = r["detail"].as_str() {
            println!("    {d}");
        }
    }
}
