//! Where credentials, tokens and paths may go, and inputs that used to crash. No test
//! needs a real key or token, and nothing leaves this machine.

mod support;

use serde_json::json;
use std::net::TcpListener;
use std::path::Path;
#[cfg(unix)]
use support::uuid_like;
use support::{openssl_p8, pushbench, serve, workdir};

const TOKEN: &str = "0123456789abcdef0123456789abcdefSECRETTAIL";

/// A local port that accepts connections but never answers, and a check that nobody
/// connected to it.
struct Silent(TcpListener);

impl Silent {
    fn new() -> (String, Self) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        (url, Self(listener))
    }

    fn was_contacted(&self) -> bool {
        self.0.accept().is_ok()
    }
}

/// A local URL where nothing listens.
fn closed_port() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}

fn adc(dir: &Path) {
    std::fs::write(
        dir.join("adc.json"),
        json!({ "type": "authorized_user", "client_id": "cid", "client_secret": "sec", "refresh_token": "ref" }).to_string(),
    )
    .unwrap();
}

const FCM_CONFIG: &str = "[fcm]\nproject = 'demo-dev'\ncredentials = 'adc.json'\n";
const APNS_CONFIG: &str = "bundle_id = 'com.example.app'\n[apns]\nkey = 'AuthKey_TEST.p8'\nkey_id = 'KEY123'\nteam_id = 'TEAM42'\n";

#[test]
fn a_network_error_does_not_show_the_device_token() {
    let dir = workdir(APNS_CONFIG);
    if openssl_p8(&dir).is_none() {
        eprintln!("skipped: openssl is not available to make a test key");
        return;
    }
    let url = closed_port();
    let to = format!("apns:{TOKEN}");
    for json in [false, true] {
        let mut args = vec!["send", "chat", "--to", &to];
        if json {
            args.push("--json");
        }
        let (code, _, all) = pushbench(&dir, &args, &[("PUSHBENCH_APNS_URL", &url)]);
        assert_eq!(code, 3, "{all}");
        assert!(!all.contains("SECRETTAIL"), "{all}");
        assert!(all.contains("apns:0123…TAIL"), "{all}");
    }
}

#[test]
fn credentials_go_only_to_google_apple_or_this_machine() {
    let dir = workdir(&format!("{APNS_CONFIG}{FCM_CONFIG}"));
    adc(&dir);
    let (code, out, all) = pushbench(
        &dir,
        &["send", "chat", "--to", "topic:news", "--json"],
        &[(
            "PUSHBENCH_GOOGLE_TOKEN_URL",
            "https://example.invalid/token",
        )],
    );
    assert_eq!(code, 3, "{all}");
    let error = out["results"][0]["error"].as_str().unwrap();
    assert!(
        error.contains("refusing to send to `https://example.invalid`"),
        "{error}"
    );

    // sign in locally, then send to FCM's host over plain HTTP
    let (url, server) = serve(vec![(
        200,
        "",
        json!({ "access_token": "at-1" }).to_string(),
    )]);
    let (code, out, _) = pushbench(
        &dir,
        &["send", "chat", "--to", "topic:news", "--json"],
        &[
            ("PUSHBENCH_GOOGLE_TOKEN_URL", &url),
            ("PUSHBENCH_FCM_URL", "http://fcm.googleapis.com"),
        ],
    );
    server.join().unwrap();
    assert_eq!(code, 3);
    assert!(
        out["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("refusing")
    );

    if openssl_p8(&dir).is_some() {
        let (code, out, _) = pushbench(
            &dir,
            &["send", "chat", "--to", &format!("apns:{TOKEN}"), "--json"],
            &[("PUSHBENCH_APNS_URL", "https://example.invalid")],
        );
        assert_eq!(code, 3);
        assert!(
            out["results"][0]["error"]
                .as_str()
                .unwrap()
                .contains("refusing")
        );
    }
}

#[test]
fn a_service_account_token_uri_must_be_google() {
    let dir = workdir("[fcm]\nproject = 'demo-dev'\ncredentials = 'sa.json'\n");
    let key = dir.join("sa.pem");
    let made = std::process::Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
            "-out",
        ])
        .arg(&key)
        .output()
        .is_ok_and(|o| o.status.success());
    if !made {
        eprintln!("skipped: openssl is not available to make a test key");
        return;
    }
    std::fs::write(
        dir.join("sa.json"),
        json!({
            "type": "service_account",
            "client_email": "pushbench-test@demo-dev.iam.gserviceaccount.com",
            "private_key": std::fs::read_to_string(&key).unwrap(),
            "token_uri": "https://example.invalid/token",
        })
        .to_string(),
    )
    .unwrap();
    let (code, out, all) = pushbench(&dir, &["send", "chat", "--to", "topic:news", "--json"], &[]);
    assert_eq!(code, 3, "{all}");
    assert!(
        out["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("refusing"),
        "{all}"
    );
}

#[test]
fn redirects_are_not_followed() {
    let dir = workdir(FCM_CONFIG);
    adc(&dir);
    let (elsewhere, silent) = Silent::new();
    let location: &'static str = Box::leak(format!("location: {elsewhere}/steal").into_boxed_str());
    let (url, server) = serve(vec![(307, location, String::new())]);
    let (code, _, all) = pushbench(
        &dir,
        &["send", "chat", "--to", "topic:news"],
        &[("PUSHBENCH_GOOGLE_TOKEN_URL", &url)],
    );
    server.join().unwrap();
    assert_eq!(code, 3, "{all}");
    assert!(
        !silent.was_contacted(),
        "the refresh token was replayed elsewhere"
    );
}

#[test]
fn the_local_test_server_is_not_reached_through_a_proxy() {
    let dir = workdir(FCM_CONFIG);
    adc(&dir);
    let (proxy, silent) = Silent::new();
    let (url, server) = serve(vec![
        (200, "", json!({ "access_token": "at-1" }).to_string()),
        (
            200,
            "",
            json!({ "name": "projects/demo-dev/messages/0:1" }).to_string(),
        ),
    ]);
    let (code, _, all) = pushbench(
        &dir,
        &["send", "chat", "--to", "topic:news"],
        &[
            ("PUSHBENCH_FCM_URL", &url),
            ("PUSHBENCH_GOOGLE_TOKEN_URL", &url),
            ("HTTP_PROXY", &proxy),
            ("http_proxy", &proxy),
            ("ALL_PROXY", &proxy),
            ("NO_PROXY", ""),
            ("no_proxy", ""),
        ],
    );
    assert_eq!(code, 0, "{all}");
    let seen = server.join().unwrap();
    assert!(seen[0].body.contains("refresh_token=ref"));
    assert_eq!(seen[1].path, "/v1/projects/demo-dev/messages:send");
    assert_eq!(seen[1].headers["authorization"], "Bearer at-1");
    assert!(!silent.was_contacted());
}

#[test]
fn dry_run_masks_device_tokens() {
    let dir = workdir(APNS_CONFIG);
    for to in [format!("apns:{TOKEN}"), format!("fcm:{TOKEN}")] {
        let (code, out, all) = pushbench(
            &dir,
            &["send", "chat", "--to", &to, "--dry-run", "--json"],
            &[],
        );
        assert_eq!(code, 0, "{all}");
        assert!(!all.contains("SECRETTAIL"), "{all}");
        assert!(out.to_string().contains("0123…TAIL"), "{all}");
        let (_, _, all) = pushbench(&dir, &["send", "chat", "--to", &to, "--dry-run"], &[]);
        assert!(!all.contains("SECRETTAIL"), "{all}");
    }
}

#[test]
fn title_on_a_template_that_is_not_a_mapping_is_an_error_not_a_crash() {
    let dir = workdir("bundle_id = 'com.example.app'\n");
    std::fs::write(dir.join("push/plain.yaml"), "message: hello\n").unwrap();
    std::fs::write(dir.join("push/text.yaml"), "message:\n  notification: hi\n").unwrap();
    for name in ["plain", "text"] {
        let (code, _, all) = pushbench(
            &dir,
            &["send", name, "--title", "T", "--to", "sim", "--dry-run"],
            &[],
        );
        assert_eq!(code, 2, "{all}");
        assert!(!all.contains("panicked"), "{all}");
        assert!(all.contains("must") || all.contains("need"), "{all}");
    }
}

#[test]
fn resend_zero_is_an_error() {
    // FCM credentials that do not exist: a send fails before any network access
    let dir = workdir("[fcm]\nproject = 'demo-dev'\ncredentials = 'missing.json'\n");
    std::fs::write(
        dir.join("history.jsonl"),
        format!(
            "{}\n",
            json!({ "time": 1, "template": "chat", "sets": [], "title": null, "body": null, "to": ["topic:news"], "ok": true })
        ),
    )
    .unwrap();
    let (code, out, all) = pushbench(&dir, &["history", "--resend", "0", "--json"], &[]);
    assert_eq!(code, 2, "{all}");
    assert!(out["error"].as_str().unwrap().contains("from 1"), "{all}");
    let (code, _, all) = pushbench(&dir, &["history", "--resend", "2"], &[]);
    assert_eq!(code, 2, "{all}");
}

#[test]
fn lint_reports_paths_inside_the_project_only() {
    let dir = workdir("bundle_id = 'com.example.app'\n");
    std::fs::create_dir_all(dir.join("app/lib")).unwrap();
    for cwd in [dir.clone(), dir.join("app/lib")] {
        let (code, out, all) = pushbench(&cwd, &["lint", "--json"], &[]);
        assert_eq!(code, 0, "{all}");
        assert_eq!(out[0]["template"], "push/chat.yaml", "{all}");
        let (_, _, all) = pushbench(&cwd, &["lint"], &[]);
        let base = dir.file_name().unwrap().to_string_lossy().to_string();
        assert!(!all.contains(&base), "{all}");
        assert!(all.contains("push/chat.yaml"), "{all}");
    }
}

#[cfg(unix)]
#[test]
fn init_makes_the_local_file_readable_by_the_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("pushbench-init-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    let (code, _, all) = pushbench(&dir, &["init"], &[]);
    assert_eq!(code, 0, "{all}");
    let mode = |f: &str| std::fs::metadata(dir.join(f)).unwrap().permissions().mode() & 0o077;
    assert_eq!(mode("pushbench.local.toml"), 0);
    assert_ne!(
        mode("pushbench.toml"),
        0,
        "the committed file keeps normal permissions"
    );
}

#[cfg(unix)]
#[test]
fn the_history_file_is_readable_by_the_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = workdir(FCM_CONFIG);
    adc(&dir);
    let (url, server) = serve(vec![
        (200, "", json!({ "access_token": "at-1" }).to_string()),
        (
            200,
            "",
            json!({ "name": "projects/demo-dev/messages/0:1" }).to_string(),
        ),
    ]);
    let env = [
        ("PUSHBENCH_FCM_URL", url.as_str()),
        ("PUSHBENCH_GOOGLE_TOKEN_URL", url.as_str()),
    ];
    let (code, _, all) = pushbench(&dir, &["send", "chat", "--to", "topic:news"], &env);
    server.join().unwrap();
    assert_eq!(code, 0, "{all}");
    let mode = std::fs::metadata(dir.join("history.jsonl"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0);
}

#[test]
fn config_errors_do_not_show_tokens() {
    let dir = workdir("[fcm]\nprojcet = 'demo-dev'\n");
    std::fs::write(
        dir.join("pushbench.local.toml"),
        format!("[targets]\nphone = apns:{TOKEN}\n"),
    )
    .unwrap();
    let (code, _, all) = pushbench(&dir, &["targets"], &[]);
    assert_eq!(code, 2, "{all}");
    assert!(!all.contains("SECRETTAIL"), "{all}");
    assert!(all.contains("line 2, column 9"), "{all}");

    std::fs::remove_file(dir.join("pushbench.local.toml")).unwrap();
    for to in [format!("fcm:{TOKEN}"), format!("fmc:{TOKEN}")] {
        let (code, _, all) = pushbench(&dir, &["send", "chat", "--to", &to, "--dry-run"], &[]);
        assert_eq!(code, 2, "{all}");
        assert!(!all.contains("SECRETTAIL"), "{all}");
    }
}

#[test]
fn a_damaged_history_line_hides_only_itself() {
    let dir = workdir("");
    let entry = json!({ "time": 1, "template": "chat", "sets": [], "title": null, "body": null, "to": ["sim"], "ok": true });
    let mut bytes = format!("{entry}\n").into_bytes();
    bytes.extend_from_slice(b"\xff\xfe damaged\n");
    bytes.extend_from_slice(format!("{entry}\n").as_bytes());
    std::fs::write(dir.join("history.jsonl"), bytes).unwrap();
    let (code, out, all) = pushbench(&dir, &["history", "--json"], &[]);
    assert_eq!(code, 0, "{all}");
    assert_eq!(out.as_array().map(Vec::len), Some(2), "{all}");
}
