//! Delivery through `xcrun simctl push`, FCM HTTP v1 and APNs. The only module that
//! opens network connections.

use crate::core::config::home_relative;
use crate::core::explain::{Explanation, explain};
use crate::core::render::{self, FcmTo};
use crate::core::target::{Kind, Target, mask_token};
use crate::infra::device;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::redirect::Policy;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const FCM_URL: &str = "https://fcm.googleapis.com";

/// The only hosts that get a credential, a token or a payload.
const ALLOWED_HOSTS: &[&str] = &[
    "fcm.googleapis.com",
    "oauth2.googleapis.com",
    "api.push.apple.com",
    "api.sandbox.push.apple.com",
];

/// Overrides for tests, which stand in a local server for Google and Apple.
const URL_OVERRIDES: &[&str] = &[
    "PUSHBENCH_FCM_URL",
    "PUSHBENCH_APNS_URL",
    "PUSHBENCH_GOOGLE_TOKEN_URL",
];

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub target: String,
    pub via: &'static str,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<&'static Explanation>,
    /// With --dry-run: what would have been sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<Value>,
}

impl Outcome {
    fn new(target: &Target, via: &'static str) -> Self {
        Self {
            target: target.name.clone(),
            via,
            ok: true,
            id: None,
            status: None,
            code: None,
            detail: None,
            explanation: None,
            request: None,
        }
    }

    fn rejected(mut self, status: Option<u16>, code: String, detail: Option<String>) -> Self {
        self.ok = false;
        self.status = status;
        self.explanation = explain(&code);
        self.code = Some(code);
        self.detail = detail.filter(|d| !d.is_empty());
        self
    }
}

#[derive(Clone)]
struct GoogleAuth {
    token: String,
    project: Option<String>,
    /// User credentials need the project named in `x-goog-user-project`.
    user: bool,
}

pub struct Sender {
    http: Client,
    google: HashMap<PathBuf, GoogleAuth>,
    pub dry_run: bool,
    pub validate_only: bool,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn env_or(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

/// Refuses any URL but HTTPS to one of `ALLOWED_HOSTS`, or a server on this machine.
pub fn check_endpoint(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|e| format!("`{url}` is not a URL: {e}"))?;
    let host = parsed.host_str().unwrap_or_default();
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    let known = parsed.scheme() == "https" && ALLOWED_HOSTS.contains(&host);
    if known || (loopback && matches!(parsed.scheme(), "http" | "https")) {
        Ok(())
    } else {
        Err(format!(
            "refusing to send to `{}://{host}`: pushbench sends credentials and tokens only to Google's and Apple's servers ({}), or to this machine for tests",
            parsed.scheme(),
            ALLOWED_HOSTS.join(", ")
        ))
    }
}

/// A POST request, if `url` passes `check_endpoint`.
fn post(http: &Client, url: &str) -> Result<RequestBuilder, String> {
    check_endpoint(url)?;
    Ok(http.post(url))
}

/// An HTTP error without the URL, which holds the device token for APNs.
fn net_error(what: &str, e: reqwest::Error) -> String {
    format!("{what}: {}", e.without_url())
}

/// `path` for messages, with the home folder written as `~`.
fn shown(path: &Path) -> String {
    home_relative(path, dirs::home_dir().as_deref())
}

fn need<'a>(value: &'a Option<String>, what: &str, target: &Target) -> Result<&'a str, String> {
    value.as_deref().filter(|v| !v.is_empty()).ok_or_else(|| {
        format!(
            "target `{}` needs `{what}` (in pushbench.toml or pushbench.local.toml)",
            target.name
        )
    })
}

/// Where `gcloud auth application-default login` writes its credentials.
pub fn adc_path() -> PathBuf {
    if let Some(p) = std::env::var_os("GOOGLE_APPLICATION_CREDENTIALS") {
        return p.into();
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        dirs::home_dir().map(|h| h.join(".config"))
    };
    base.unwrap_or_default()
        .join("gcloud/application_default_credentials.json")
}

impl Sender {
    pub fn new(dry_run: bool, validate_only: bool) -> Result<Self, String> {
        let mut builder = Client::builder()
            .user_agent(concat!("pushbench/", env!("CARGO_PKG_VERSION")))
            // a redirect would replay the body, with its token or refresh token, elsewhere
            .redirect(Policy::none());
        if URL_OVERRIDES.iter().any(|v| std::env::var_os(v).is_some()) {
            // the local test server gets plain HTTP: keep it away from HTTP_PROXY
            builder = builder.no_proxy();
        }
        let http = builder.build().map_err(|e| format!("HTTP client: {e}"))?;
        Ok(Self {
            http,
            google: HashMap::new(),
            dry_run,
            validate_only,
        })
    }

    pub fn send(&mut self, target: &Target, message: &Value) -> Result<Outcome, String> {
        match &target.kind {
            Kind::Sim => self.sim(target, message),
            Kind::Fcm(to) => self.fcm(target, to, message),
            Kind::Apns => self.apns(target, message),
        }
    }

    fn sim(&self, target: &Target, message: &Value) -> Result<Outcome, String> {
        let bundle = need(&target.bundle_id, "bundle_id", target)?;
        let push = render::apns(message, bundle, target.fcm_compat);
        let mut out = Outcome::new(target, "sim");
        if self.dry_run {
            out.request = Some(
                json!({ "command": ["xcrun", "simctl", "push", target.address, bundle, "-"], "payload": push.payload }),
            );
            return Ok(out);
        }
        let payload = serde_json::to_vec(&push.payload).map_err(|e| e.to_string())?;
        match device::push_to_sim(&target.address, bundle, &payload) {
            Ok(_) => Ok(out),
            Err(e) if e.starts_with("could not run") => {
                Err(format!("{e} (the iOS Simulator needs macOS with Xcode)"))
            }
            Err(e) => {
                let code = if e.contains("No devices are booted") || e.contains("Invalid device") {
                    "SimulatorNotBooted"
                } else if e.contains("not authorized") {
                    "SimulatorNotAuthorized"
                } else {
                    "SimulatorPushFailed"
                };
                Ok(out.rejected(None, code.into(), Some(e)))
            }
        }
    }

    fn fcm(&mut self, target: &Target, to: &FcmTo, message: &Value) -> Result<Outcome, String> {
        let base = env_or("PUSHBENCH_FCM_URL", FCM_URL);
        let mut out = Outcome::new(target, "fcm");
        if self.dry_run {
            let shown_to = match to {
                FcmTo::Token(t) => FcmTo::Token(mask_token(t)),
                other => other.clone(),
            };
            let body = render::fcm(message, &shown_to, self.validate_only);
            let project = target.project.as_deref().unwrap_or("<project>");
            out.request = Some(
                json!({ "url": format!("{base}/v1/projects/{project}/messages:send"), "body": body }),
            );
            return Ok(out);
        }
        let body = render::fcm(message, to, self.validate_only);
        let auth = self.google_auth(target)?;
        let project = target.project.clone().or(auth.project.clone()).ok_or_else(|| {
            format!("target `{}` needs `project` under [fcm]: the Firebase project id the app is registered in", target.name)
        })?;
        let mut req = post(
            &self.http,
            &format!("{base}/v1/projects/{project}/messages:send"),
        )?
        .bearer_auth(&auth.token)
        .json(&body);
        if auth.user {
            req = req.header("x-goog-user-project", &project);
        }
        let resp = req.send().map_err(|e| net_error("FCM", e))?;
        let status = resp.status().as_u16();
        let v: Value = resp.json().unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            out.status = Some(status);
            out.id = v["name"]
                .as_str()
                .map(|n| n.rsplit('/').next().unwrap_or(n).to_string());
            return Ok(out);
        }
        let err = &v["error"];
        let code = err["details"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|d| d["errorCode"].as_str())
            .or(err["status"].as_str())
            .unwrap_or("HTTP_ERROR")
            .to_string();
        Ok(out.rejected(
            Some(status),
            code,
            err["message"].as_str().map(str::to_string),
        ))
    }

    fn google_auth(&mut self, target: &Target) -> Result<GoogleAuth, String> {
        let path = target
            .credentials
            .as_ref()
            .map_or_else(adc_path, PathBuf::from);
        if let Some(auth) = self.google.get(&path) {
            return Ok(auth.clone());
        }
        let auth = google_token(&self.http, &path)?;
        self.google.insert(path, auth.clone());
        Ok(auth)
    }

    fn apns(&self, target: &Target, message: &Value) -> Result<Outcome, String> {
        let bundle = need(&target.bundle_id, "bundle_id", target)?;
        let push = render::apns(message, bundle, target.fcm_compat);
        let host = match target.environment.as_deref().unwrap_or("sandbox") {
            "sandbox" | "development" => "https://api.sandbox.push.apple.com",
            "production" => "https://api.push.apple.com",
            other => {
                return Err(format!(
                    "target `{}`: environment must be sandbox or production, not `{other}`",
                    target.name
                ));
            }
        };
        let base = env_or("PUSHBENCH_APNS_URL", host);
        let url = format!("{base}/3/device/{}", target.address);
        let mut out = Outcome::new(target, "apns");
        if self.dry_run {
            let headers: serde_json::Map<String, Value> = push
                .headers
                .iter()
                .map(|(k, v)| (k.clone(), v.clone().into()))
                .collect();
            let shown_url = format!("{base}/3/device/{}", mask_token(&target.address));
            out.request =
                Some(json!({ "url": shown_url, "headers": headers, "payload": push.payload }));
            return Ok(out);
        }
        let jwt = apns_jwt(
            need(&target.key, "key", target)?,
            need(&target.key_id, "key_id", target)?,
            need(&target.team_id, "team_id", target)?,
        )?;
        let mut req = post(&self.http, &url)?
            .header("authorization", format!("bearer {jwt}"))
            .json(&push.payload);
        for (k, v) in &push.headers {
            req = req.header(k, v);
        }
        let resp = req.send().map_err(|e| net_error("APNs", e))?;
        let status = resp.status().as_u16();
        let id = resp
            .headers()
            .get("apns-id")
            .and_then(|h| h.to_str().ok())
            .map(str::to_string);
        let v: Value = resp.json().unwrap_or(Value::Null);
        out.id = id;
        if status == 200 {
            out.status = Some(status);
            return Ok(out);
        }
        let code = v["reason"].as_str().unwrap_or("HTTP_ERROR").to_string();
        Ok(out.rejected(Some(status), code, None))
    }
}

/// An OAuth access token for FCM from a service account key or `gcloud` user credentials.
fn google_token(http: &Client, path: &Path) -> Result<GoogleAuth, String> {
    let file = shown(path);
    let text = std::fs::read_to_string(path).map_err(|e| {
        format!("{file}: {e}. Run `gcloud auth application-default login`, or set `credentials` to a service account key")
    })?;
    let c: Value = serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
    let field = |k: &str| c[k].as_str().ok_or_else(|| format!("{file}: no `{k}`"));
    let (url, form, user) = match c["type"].as_str() {
        Some("service_account") => {
            let token_uri = c["token_uri"]
                .as_str()
                .unwrap_or(GOOGLE_TOKEN_URL)
                .to_string();
            let iat = now();
            let claims = json!({ "iss": field("client_email")?, "scope": FCM_SCOPE, "aud": token_uri, "iat": iat, "exp": iat + 3600 });
            let key = EncodingKey::from_rsa_pem(field("private_key")?.as_bytes())
                .map_err(|e| format!("{file}: private_key: {e}"))?;
            let jwt = jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &key)
                .map_err(|e| e.to_string())?;
            (
                token_uri,
                vec![
                    (
                        "grant_type",
                        "urn:ietf:params:oauth:grant-type:jwt-bearer".to_string(),
                    ),
                    ("assertion", jwt),
                ],
                false,
            )
        }
        Some("authorized_user") => (
            env_or("PUSHBENCH_GOOGLE_TOKEN_URL", GOOGLE_TOKEN_URL),
            vec![
                ("grant_type", "refresh_token".to_string()),
                ("client_id", field("client_id")?.to_string()),
                ("client_secret", field("client_secret")?.to_string()),
                ("refresh_token", field("refresh_token")?.to_string()),
            ],
            true,
        ),
        other => {
            return Err(format!(
                "{file}: credentials of type {other:?} are not supported; use a service account key or gcloud user credentials"
            ));
        }
    };
    let resp = post(http, &url)
        .map_err(|e| format!("{file}: {e}"))?
        .form(&form)
        .send()
        .map_err(|e| net_error("Google sign-in", e))?;
    let v: Value = resp.json().unwrap_or(Value::Null);
    let token = v["access_token"].as_str().ok_or_else(|| {
        let why = v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("no access token");
        format!("Google sign-in failed ({file}): {why}. For gcloud credentials, run `gcloud auth application-default login` again")
    })?;
    let project = c["project_id"]
        .as_str()
        .or(c["quota_project_id"].as_str())
        .map(str::to_string);
    Ok(GoogleAuth {
        token: token.to_string(),
        project,
        user,
    })
}

/// The provider token APNs expects: an ES256 JWT signed with the `.p8` key.
pub fn apns_jwt(key_path: &str, key_id: &str, team_id: &str) -> Result<String, String> {
    let file = shown(Path::new(key_path));
    let pem = std::fs::read(key_path).map_err(|e| format!("{file}: {e}"))?;
    let key =
        EncodingKey::from_ec_pem(&pem).map_err(|e| format!("{file}: not an APNs .p8 key ({e})"))?;
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some(key_id.to_string());
    jsonwebtoken::encode(&header, &json!({ "iss": team_id, "iat": now() }), &key)
        .map_err(|e| e.to_string())
}

/// Checks that credentials can be loaded and, for FCM, exchanged for a token.
pub fn check_google(path: &Path) -> Result<String, String> {
    let auth = google_token(&Sender::new(false, false)?.http, path)?;
    Ok(match auth.project {
        Some(p) => format!(
            "signed in ({}, project {p})",
            if auth.user {
                "gcloud user"
            } else {
                "service account"
            }
        ),
        None => "signed in".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_to_google_apple_or_this_machine() {
        for ok in [
            "https://fcm.googleapis.com/v1/projects/p/messages:send",
            "https://oauth2.googleapis.com/token",
            "https://api.push.apple.com/3/device/x",
            "https://api.sandbox.push.apple.com/3/device/x",
            "http://127.0.0.1:8080/token",
            "http://localhost:1/x",
            "http://[::1]:9/x",
        ] {
            assert!(check_endpoint(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://fcm.googleapis.com/v1",
            "https://example.com/token",
            "https://fcm.googleapis.com.example.com/v1",
            "http://127.0.0.1@example.com/x",
            "ftp://127.0.0.1/x",
            "not a url",
        ] {
            assert!(check_endpoint(bad).is_err(), "{bad}");
        }
    }
}
