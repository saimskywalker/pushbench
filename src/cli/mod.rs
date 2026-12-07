//! The command line: arguments, one function per command, and what they print.

mod commands;
mod doctor;
mod init;
mod output;
mod send;

use crate::infra::config_file;
use crate::infra::device::AppState;
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::json;
use std::process::ExitCode;

// Exit codes: 0 sent, 1 a service rejected a push, 2 bad input or lint errors,
// 3 could not send (credentials, network or a missing tool).
const REJECTED: u8 = 1;
const INVALID: u8 = 2;
const FAILED: u8 = 3;

type Res = Result<u8, (u8, String)>;

#[derive(Parser)]
#[command(
    version,
    about = "Test push notifications: iOS Simulator, APNs and FCM from one template"
)]
struct Cli {
    /// Print machine-readable JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Send a push from a template, or a quick one with --title and --body
    Send(SendArgs),
    /// Print what a template becomes for one way of delivering it
    Render {
        /// Template name in the templates folder, or a path
        template: String,
        #[arg(long = "for", value_enum, default_value = "apns")]
        via: Via,
        /// Set a template value: --set name=value
        #[arg(long = "set", short, value_parser = parse_set)]
        set: Vec<(String, String)>,
    },
    /// Check templates against FCM and APNs rules (every template by default)
    Lint { templates: Vec<String> },
    /// Explain an FCM, APNs or simulator error code (all codes without one)
    Explain { code: Option<String> },
    /// Open a deep link on a simulator or an Android device
    Link {
        url: String,
        /// sim, sim:<device>, adb or adb:<serial>
        #[arg(long, default_value = "sim")]
        on: String,
    },
    /// List configured targets, booted simulators and adb devices
    Targets,
    /// Check the tools, config, templates and credentials
    Doctor,
    /// Show recent sends, or send one again
    History {
        /// Send entry N again (1 is the latest)
        #[arg(long)]
        resend: Option<usize>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Create pushbench.toml and an example template in this folder
    Init,
}

#[derive(Args, Clone, Default)]
struct SendArgs {
    /// Template name in the templates folder, or a path
    template: Option<String>,
    /// Where to send; repeat for several. A name from [targets], or sim, sim:<device>,
    /// fcm:<token>, topic:<name>, condition:<expr>, apns:<token>
    #[arg(long, short, required = true)]
    to: Vec<String>,
    /// Set a template value: --set name=value
    #[arg(long = "set", short, value_parser = parse_set)]
    set: Vec<(String, String)>,
    /// Notification title (replaces the template's)
    #[arg(long)]
    title: Option<String>,
    /// Notification body (replaces the template's)
    #[arg(long)]
    body: Option<String>,
    /// Put the app in this state first (simulators, and FCM targets with `adb`)
    #[arg(long, value_enum)]
    state: Option<AppState>,
    /// Print what would be sent, without sending
    #[arg(long)]
    dry_run: bool,
    /// FCM: have FCM check the message without delivering it
    #[arg(long)]
    validate: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Via {
    Apns,
    Sim,
    Fcm,
}

fn parse_set(s: &str) -> Result<(String, String), String> {
    match s.split_once('=') {
        Some((k, v)) if !k.trim().is_empty() => Ok((k.trim().to_string(), v.to_string())),
        _ => Err(format!("`{s}`: use name=value")),
    }
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let result = std::env::current_dir()
        .map_err(|e| e.to_string())
        .and_then(|d| config_file::load(&d))
        .map_err(|e| (INVALID, e))
        .and_then(|config| match cli.command {
            Command::Send(args) => send::send(&config, &args, cli.json),
            Command::Render { template, via, set } => {
                commands::render(&config, &template, via, &set)
            }
            Command::Lint { templates } => commands::lint(&config, &templates, cli.json),
            Command::Explain { code } => commands::explain(code.as_deref(), cli.json),
            Command::Link { url, on } => commands::link(&url, &on),
            Command::Targets => commands::targets(&config, cli.json),
            Command::Doctor => doctor::doctor(&config),
            Command::History { resend, limit } => send::history(&config, resend, limit, cli.json),
            Command::Init => init::init(&config),
        });
    ExitCode::from(result.unwrap_or_else(|(code, msg)| {
        if cli.json {
            println!("{}", json!({ "error": msg }));
        } else {
            eprintln!("error: {msg}");
        }
        code
    }))
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
