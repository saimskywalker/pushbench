//! `render`, `lint`, `explain`, `link` and `targets`.

use super::{FAILED, INVALID, Res, Via, output};
use crate::core::config::Config;
use crate::core::explain;
use crate::core::lint::{Finding, Level, lint as core_lint};
use crate::core::render::{self, FcmTo};
use crate::core::target::mask;
use crate::infra::device::{self, Device};
use crate::infra::templates;
use serde_json::{Value, json};
use std::path::PathBuf;

pub fn render(config: &Config, name: &str, via: Via, set: &[(String, String)]) -> Res {
    let message = templates::load(config, name)
        .and_then(|t| t.render(set, config.env))
        .map_err(|e| (INVALID, e))?;
    let sim = config.target("sim").map_err(|e| (INVALID, e))?;
    let bundle = sim.bundle_id.unwrap_or_else(|| "com.example.app".into());
    let out = match via {
        Via::Apns => {
            let p = render::apns(&message, &bundle, sim.fcm_compat);
            let headers: serde_json::Map<String, Value> =
                p.headers.into_iter().map(|(k, v)| (k, v.into())).collect();
            json!({ "headers": headers, "payload": p.payload })
        }
        Via::Sim => render::apns(&message, &bundle, sim.fcm_compat).payload,
        Via::Fcm => render::fcm(&message, &FcmTo::Token("<token>".into()), false),
    };
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    Ok(0)
}

pub fn lint(config: &Config, names: &[String], json_out: bool) -> Res {
    let paths: Vec<PathBuf> = if names.is_empty() {
        templates::list(config).map_err(|e| (INVALID, e))?
    } else {
        names
            .iter()
            .map(|n| templates::find(config, n))
            .collect::<Result<_, _>>()
            .map_err(|e| (INVALID, e))?
    };
    if paths.is_empty() {
        return Err((
            INVALID,
            format!(
                "no templates in {}",
                config.display(&config.templates_dir())
            ),
        ));
    }
    let mut report = Vec::new();
    let mut errors = 0;
    for path in &paths {
        let shown = config.display(path);
        let mut description = None;
        let findings = match templates::read(path) {
            Err(e) => vec![Finding {
                level: Level::Error,
                at: "template".into(),
                message: e,
            }],
            Ok(t) => {
                description = t.description.clone();
                let (message, missing) = t.render_partial(&[], config.env);
                let mut f = core_lint(&message);
                f.extend(missing.into_iter().map(|m| Finding {
                    level: Level::Warning,
                    at: format!("{{{{{m}}}}}"),
                    message: "has no default: pass --set or set the environment variable when sending".into(),
                }));
                f
            }
        };
        errors += findings.iter().filter(|f| f.level == Level::Error).count();
        if !json_out {
            if findings.is_empty() {
                println!(
                    "✓ {shown}{}",
                    description
                        .as_ref()
                        .map_or(String::new(), |d| format!("  {d}"))
                );
            } else {
                output::print_findings(&findings, Some(&shown));
            }
        }
        report.push(json!({ "template": shown, "description": description, "findings": findings }));
    }
    if json_out {
        println!("{}", json!(report));
    }
    Ok(if errors > 0 { INVALID } else { 0 })
}

pub fn explain(code: Option<&str>, json_out: bool) -> Res {
    let list: Vec<_> = match code {
        Some(c) => vec![explain::explain(c).ok_or((
            INVALID,
            format!("unknown code `{c}`; `pushbench explain` lists them"),
        ))?],
        None => explain::all().iter().collect(),
    };
    if json_out {
        println!("{}", json!(list));
    } else {
        for x in list {
            let retry = if x.retryable {
                "retryable"
            } else {
                "not retryable"
            };
            println!("{} ({retry})\n  {}\n  fix: {}", x.code, x.meaning, x.fix);
        }
    }
    Ok(0)
}

pub fn link(url: &str, on: &str) -> Res {
    let device = Device::parse(on).map_err(|e| (INVALID, e))?;
    device::open_link(&device, url).map_err(|e| (FAILED, e))?;
    println!("opened {url} on {on}");
    Ok(0)
}

pub fn targets(config: &Config, json_out: bool) -> Res {
    let aliases: Vec<(String, String)> = config
        .aliases()
        .into_iter()
        .map(|(k, v)| (k, mask(&v)))
        .collect();
    let sims = device::booted_sims();
    let adb = device::adb_devices();
    if json_out {
        println!(
            "{}",
            json!({
                "targets": aliases.iter().map(|(k, v)| json!({ "name": k, "to": v })).collect::<Vec<_>>(),
                "simulators": sims.iter().map(|(n, u, r)| json!({ "name": n, "udid": u, "runtime": r })).collect::<Vec<_>>(),
                "adb": adb.iter().map(|(s, st)| json!({ "serial": s, "state": st })).collect::<Vec<_>>(),
            })
        );
        return Ok(0);
    }
    println!("targets in pushbench.toml:");
    if aliases.is_empty() {
        println!("  (none)");
    }
    for (k, v) in &aliases {
        println!("  {k:<14} {v}");
    }
    println!("booted simulators (--to sim:<name or udid>):");
    if sims.is_empty() {
        println!("  (none)");
    }
    for (name, udid, runtime) in &sims {
        println!("  {name} ({runtime})  {udid}");
    }
    println!("adb devices:");
    if adb.is_empty() {
        println!("  (none)");
    }
    for (serial, state) in &adb {
        println!("  {serial}  {state}");
    }
    Ok(0)
}
