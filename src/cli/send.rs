//! `send`, and `history`, which shows past sends and sends one again.

use super::{FAILED, INVALID, REJECTED, Res, SendArgs, output};
use crate::core::config::Config;
use crate::core::lint::{Level, lint};
use crate::core::target::{Kind, Target, mask};
use crate::core::template::with_text;
use crate::infra::device::{self, AppState, Device};
use crate::infra::send::Sender;
use crate::infra::{history, templates};
use serde_json::{Value, json};

fn message(config: &Config, args: &SendArgs) -> Result<Value, String> {
    let message = match &args.template {
        Some(name) => templates::load(config, name)?.render(&args.set, config.env)?,
        None => json!({}),
    };
    let message = with_text(message, args.title.as_deref(), args.body.as_deref())?;
    match message.as_object() {
        Some(o) if !o.is_empty() => Ok(message),
        _ => Err("give a template, or --title and --body".into()),
    }
}

pub fn send(config: &Config, args: &SendArgs, json_out: bool) -> Res {
    let message = message(config, args).map_err(|e| (INVALID, e))?;
    let findings = lint(&message);
    if !json_out {
        output::print_findings(&findings, None);
    }
    if findings.iter().any(|f| f.level == Level::Error) {
        if json_out {
            println!("{}", json!({ "lint": findings, "results": [] }));
        }
        return Ok(INVALID);
    }
    let targets = args
        .to
        .iter()
        .map(|spec| config.target(spec))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| (INVALID, e))?;
    let mut sender = Sender::new(args.dry_run, args.validate).map_err(|e| (FAILED, e))?;
    let mut code = 0;
    let mut results = Vec::new();
    for mut target in targets {
        target.name = mask(&target.name);
        let outcome = match args.state.filter(|_| !args.dry_run) {
            Some(state) => prepare(&target, state).and_then(|()| sender.send(&target, &message)),
            None => sender.send(&target, &message),
        };
        let result = match outcome {
            Ok(o) => {
                if !o.ok {
                    code = code.max(REJECTED);
                }
                serde_json::to_value(&o).unwrap_or_default()
            }
            Err(e) => {
                code = FAILED;
                json!({ "target": target.name, "ok": false, "error": e })
            }
        };
        if !json_out {
            output::print_result(&result);
        }
        results.push(result);
    }
    if !args.dry_run {
        let entry = history::Entry {
            time: super::now(),
            template: args.template.clone(),
            sets: args.set.clone(),
            title: args.title.clone(),
            body: args.body.clone(),
            to: args.to.iter().map(|t| mask(t)).collect(),
            ok: code == 0,
        };
        if let Err(e) = history::append(&entry) {
            eprintln!("warning: history not saved: {e}");
        }
    }
    if json_out {
        println!("{}", json!({ "lint": findings, "results": results }));
    }
    Ok(code)
}

/// Gets the app into `state` on the device behind `target`.
fn prepare(target: &Target, state: AppState) -> Result<(), String> {
    let (device, id) = match &target.kind {
        Kind::Sim => (Device::Sim(target.address.clone()), target.bundle_id.clone()),
        Kind::Fcm(_) => match &target.adb {
            Some(serial) => (Device::Adb((!serial.is_empty()).then(|| serial.clone())), target.package.clone()),
            None => return Err(format!("--state on `{}` needs `adb = \"<serial>\"` on the target", target.name)),
        },
        Kind::Apns => return Err("--state works on simulators and adb devices; on an iPhone, set the app's state by hand".into()),
    };
    let id =
        id.ok_or("--state needs `bundle_id` (iOS) or `package` (Android) in pushbench.toml")?;
    device::set_state(&device, &id, state)?;
    std::thread::sleep(std::time::Duration::from_millis(1500));
    Ok(())
}

fn ago(time: u64) -> String {
    let s = super::now().saturating_sub(time);
    match s {
        0..60 => format!("{s}s ago"),
        60..3600 => format!("{}m ago", s / 60),
        3600..86400 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

pub fn history(config: &Config, resend: Option<usize>, limit: usize, json_out: bool) -> Res {
    let entries = history::read();
    if let Some(n) = resend {
        if n == 0 {
            return Err((INVALID, "--resend counts from 1, the latest send".into()));
        }
        let entry = entries
            .iter()
            .rev()
            .nth(n - 1)
            .ok_or((INVALID, format!("no history entry {n}")))?;
        if let Some(t) = entry.to.iter().find(|t| t.contains('…')) {
            return Err((
                INVALID,
                format!(
                    "`{t}` was an inline token and history keeps only a masked copy; resend to a [targets] name instead"
                ),
            ));
        }
        let args = SendArgs {
            template: entry.template.clone(),
            to: entry.to.clone(),
            set: entry.sets.clone(),
            title: entry.title.clone(),
            body: entry.body.clone(),
            ..SendArgs::default()
        };
        return send(config, &args, json_out);
    }
    let recent: Vec<_> = entries.iter().rev().take(limit).collect();
    if json_out {
        println!("{}", json!(recent));
        return Ok(0);
    }
    if recent.is_empty() {
        println!("no sends yet");
    }
    for (i, e) in recent.iter().enumerate() {
        let what = e
            .template
            .clone()
            .or_else(|| e.title.clone())
            .unwrap_or_else(|| "(quick)".into());
        let mark = if e.ok { "✓" } else { "✗" };
        println!(
            "{:>3}  {mark} {:<9} {what} → {}",
            i + 1,
            ago(e.time),
            e.to.join(", ")
        );
    }
    Ok(0)
}
