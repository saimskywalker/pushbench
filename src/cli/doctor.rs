//! `doctor`: checks the tools, the config, the templates and the credentials.

use super::{FAILED, Res};
use crate::core::config::{Config, FILE};
use crate::infra::{device, send, templates};
use std::path::PathBuf;

pub fn doctor(config: &Config) -> Res {
    let mut problems = 0;
    let mut check = |ok: Option<bool>, what: &str, detail: String| {
        let mark = match ok {
            Some(true) => "✓",
            Some(false) => {
                problems += 1;
                "✗"
            }
            None => "–",
        };
        println!("{mark} {what:<12} {detail}");
    };
    if config.found {
        check(
            Some(true),
            "config",
            config.home_relative(&config.dir.join(FILE)),
        );
    } else {
        check(
            None,
            "config",
            "no pushbench.toml here or above: run `pushbench init`".into(),
        );
    }
    let dir = config.templates_dir();
    match templates::list(config) {
        Ok(found) => check(
            Some(true),
            "templates",
            format!("{} in {}", found.len(), config.display(&dir)),
        ),
        Err(_) => check(
            None,
            "templates",
            format!("no folder {}", config.display(&dir)),
        ),
    }
    match device::run("xcrun", &["simctl", "help"], None) {
        Ok(_) => check(
            Some(true),
            "simctl",
            format!("{} booted simulator(s)", device::booted_sims().len()),
        ),
        Err(_) => check(
            None,
            "simctl",
            "not available (the iOS Simulator needs macOS with Xcode)".into(),
        ),
    }
    match device::run("adb", &["version"], None) {
        Ok(_) => check(
            Some(true),
            "adb",
            format!("{} device(s)", device::adb_devices().len()),
        ),
        Err(_) => check(
            None,
            "adb",
            "not found (needed only for Android --state and links)".into(),
        ),
    }
    if config.has("fcm") {
        match config.target("topic:doctor") {
            Ok(t) => {
                let path = t
                    .credentials
                    .as_ref()
                    .map_or_else(send::adc_path, PathBuf::from);
                if t.credentials.is_none() && !path.exists() {
                    check(
                        None,
                        "fcm",
                        "no credentials yet: run `gcloud auth application-default login`, or set `credentials` under [fcm]".into(),
                    );
                } else {
                    match send::check_google(&path) {
                        Ok(msg) => check(
                            Some(true),
                            "fcm",
                            format!("{msg} via {}", config.home_relative(&path)),
                        ),
                        Err(e) => check(Some(false), "fcm", e),
                    }
                }
                if t.project.is_none() {
                    check(
                        None,
                        "fcm",
                        "no `project` under [fcm]: taken from the credentials if they name one"
                            .into(),
                    );
                }
            }
            Err(e) => check(Some(false), "fcm", e),
        }
    } else {
        check(None, "fcm", "not set up (no [fcm] section)".into());
    }
    match config.target("apns:doctor-check-token") {
        Ok(t) if t.key.is_some() || t.key_id.is_some() || t.team_id.is_some() => {
            match (t.key.as_deref(), t.key_id.as_deref(), t.team_id.as_deref()) {
                (Some(key), Some(id), Some(team)) => match send::apns_jwt(key, id, team) {
                    Ok(_) => check(
                        Some(true),
                        "apns",
                        format!(
                            "key {id} (team {team}) signs, {}",
                            t.environment.as_deref().unwrap_or("sandbox")
                        ),
                    ),
                    Err(e) => check(Some(false), "apns", e),
                },
                _ => check(
                    Some(false),
                    "apns",
                    "set all of key, key_id and team_id".into(),
                ),
            }
        }
        Ok(_) => check(None, "apns", "not set up (no key under [apns])".into()),
        Err(e) => check(Some(false), "apns", e),
    }
    for name in config.aliases().keys() {
        if let Err(e) = config.target(name) {
            check(Some(false), "target", e);
        }
    }
    Ok(if problems > 0 { FAILED } else { 0 })
}
