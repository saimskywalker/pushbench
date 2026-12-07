//! pushbench: test push notifications on iOS simulators, Android and iOS devices, through
//! `simctl`, FCM and APNs, from templates kept in your repo.
//!
//! `core` is pure logic, `infra` reads files, runs tools and talks to Google and Apple,
//! and `cli` parses the command line and prints. `tests/architecture.rs` checks that.

mod cli;
mod core;
mod infra;

fn main() -> std::process::ExitCode {
    cli::run()
}
