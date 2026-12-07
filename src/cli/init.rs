//! `init`: a starting config, a local file for secrets, and an example template.

use super::{FAILED, INVALID, Res};
use crate::core::config::{Config, FILE, LOCAL_FILE};
use crate::infra::config_file;

const INIT_CONFIG: &str = r#"# pushbench: https://github.com/saimskywalker/pushbench
# Commit this file. Tokens and key paths go in pushbench.local.toml, which git ignores.

templates = "push"
bundle_id = "com.example.app"        # iOS bundle id
package = "com.example.app"          # Android application id (for --state on adb devices)

[fcm]
project = "my-firebase-dev-project"  # the Firebase project your dev build uses
# credentials = "~/keys/firebase-dev.json"  # a service account key; default: `gcloud auth application-default login`

[apns]
environment = "sandbox"              # debug builds: sandbox; TestFlight and App Store builds: production
# key, key_id and team_id go in pushbench.local.toml

[targets]
sim = "sim"                          # the booted iOS Simulator
# pixel = { to = "fcm:{{env.PIXEL_FCM_TOKEN}}", adb = "emulator-5554" }
# iphone = "apns:{{env.IPHONE_APNS_TOKEN}}"
"#;

const INIT_LOCAL: &str = r#"# Not committed: tokens, key paths and anything else specific to this machine.

# [apns]
# key = "~/keys/AuthKey_ABC123DEFG.p8"
# key_id = "ABC123DEFG"
# team_id = "TEAM123456"

# [targets]
# my-phone = "apns:<device token>"
"#;

const INIT_TEMPLATE: &str = r#"description: A chat message; tapping it should open the thread.
params:
  name: Ada
message:
  notification:
    title: "{{name}} sent you a message"
    body: Tap to open the chat.
  data:
    type: chat_message
    thread_id: "{{uuid}}"
  android:
    priority: high
  apns:
    payload:
      aps:
        sound: default
        badge: 1
"#;

pub fn init(config: &Config) -> Res {
    let dir = std::env::current_dir().map_err(|e| (FAILED, e.to_string()))?;
    if dir.join(FILE).exists() {
        return Err((INVALID, format!("{FILE} already exists here")));
    }
    if config.found {
        eprintln!(
            "note: {} also has a pushbench.toml; this one takes over below it",
            config.home_relative(&config.dir)
        );
    }
    // the local file holds device tokens and key paths: only the user may read it
    for (file, text, private) in [
        (FILE, INIT_CONFIG, false),
        (LOCAL_FILE, INIT_LOCAL, true),
        ("push/hello.yaml", INIT_TEMPLATE, false),
    ] {
        if config_file::create(&dir.join(file), text, private).map_err(|e| (FAILED, e))? {
            println!("created {file}");
        }
    }
    if config_file::git_ignore(&dir, LOCAL_FILE).map_err(|e| (FAILED, e))? {
        println!("added {LOCAL_FILE} to .gitignore");
    }
    println!(
        "\nnext: set bundle_id, boot a simulator with the app installed, then run\n  pushbench send hello --to sim"
    );
    Ok(0)
}
