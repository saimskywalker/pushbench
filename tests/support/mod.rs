//! Helpers shared by the integration tests: a local HTTP server standing in for Google
//! and Apple, a temporary project, and the binary.

use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::JoinHandle;

#[derive(Debug)]
pub struct Request {
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

/// Answers one request per canned response, in order, and returns what it received.
pub fn serve(responses: Vec<(u16, &'static str, String)>) -> (String, JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for (status, extra_header, body) in responses {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let path = line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_string();
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                }
            }
            let len = headers
                .get("content-length")
                .and_then(|l| l.parse().ok())
                .unwrap_or(0);
            let mut buf = vec![0; len];
            reader.read_exact(&mut buf).unwrap();
            seen.push(Request {
                path,
                headers,
                body: String::from_utf8_lossy(&buf).into(),
            });
            let mut stream = stream;
            let extra = if extra_header.is_empty() {
                String::new()
            } else {
                format!("{extra_header}\r\n")
            };
            write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n{extra}\r\n{body}",
                body.len()
            )
            .unwrap();
        }
        seen
    });
    (url, handle)
}

pub fn workdir(config: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pushbench-cli-{}", uuid_like()));
    std::fs::create_dir_all(dir.join("push")).unwrap();
    std::fs::write(dir.join("pushbench.toml"), config).unwrap();
    std::fs::write(
        dir.join("push/chat.yaml"),
        "params: { name: Ada }\nmessage:\n  notification: { title: '{{name}}', body: Hi }\n  data: { type: chat }\n",
    )
    .unwrap();
    dir
}

pub fn uuid_like() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!(
        "{:x}{:x}{:x}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}

pub fn pushbench(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, Value, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pushbench"));
    cmd.current_dir(dir)
        .args(args)
        .env("PUSHBENCH_HISTORY", dir.join("history.jsonl"));
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let json = serde_json::from_str(&stdout).unwrap_or(Value::Null);
    (
        out.status.code().unwrap_or(-1),
        json,
        format!("{stdout}{}", String::from_utf8_lossy(&out.stderr)),
    )
}

pub fn openssl_p8(dir: &Path) -> Option<PathBuf> {
    let path = dir.join("AuthKey_TEST.p8");
    let ok = Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "EC",
            "-pkeyopt",
            "ec_paramgen_curve:P-256",
            "-out",
        ])
        .arg(&path)
        .output()
        .is_ok_and(|o| o.status.success());
    ok.then_some(path)
}
