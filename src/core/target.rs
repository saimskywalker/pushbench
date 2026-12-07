//! Where a push goes: the target schemes, a resolved target, and how a token is masked.

use crate::core::render::FcmTo;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Sim,
    Fcm(FcmTo),
    Apns,
}

/// A resolved target: where to send, plus the settings that apply to it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    #[serde(skip_deserializing, default)]
    pub name: String,
    #[serde(skip_deserializing, default = "no_kind")]
    pub kind: Kind,
    /// The device for `sim`, the token for `fcm`/`apns`.
    #[serde(skip_deserializing)]
    pub address: String,
    pub bundle_id: Option<String>,
    /// Android application id, for `--state` on an adb device.
    pub package: Option<String>,
    #[serde(default = "yes")]
    pub fcm_compat: bool,
    pub project: Option<String>,
    pub credentials: Option<String>,
    pub key: Option<String>,
    pub key_id: Option<String>,
    pub team_id: Option<String>,
    pub environment: Option<String>,
    /// adb serial of the device behind an FCM target, for `--state`.
    pub adb: Option<String>,
}

fn no_kind() -> Kind {
    Kind::Sim
}

fn yes() -> bool {
    true
}

/// `sim`, `sim:<device>`, `fcm:<token>`, `topic:<name>`, `condition:<expr>`, `apns:<token>`.
/// Returns the kind, the config section that applies to it, and the address.
pub fn parse_spec(spec: &str) -> Result<(Kind, &'static str, String), String> {
    let (scheme, rest) = spec.split_once(':').unwrap_or((spec, ""));
    let rest = rest.to_string();
    let need = |what: &str| {
        if rest.is_empty() {
            Err(format!("`{spec}`: give the {what} after `{scheme}:`"))
        } else {
            Ok(())
        }
    };
    Ok(match scheme {
        "sim" => (
            Kind::Sim,
            "sim",
            if rest.is_empty() {
                "booted".into()
            } else {
                rest
            },
        ),
        "fcm" => {
            need("device token").map(|_| (Kind::Fcm(FcmTo::Token(String::new())), "fcm", rest))?
        }
        "topic" => need("topic").map(|_| (Kind::Fcm(FcmTo::Topic(String::new())), "fcm", rest))?,
        "condition" => {
            need("condition").map(|_| (Kind::Fcm(FcmTo::Condition(String::new())), "fcm", rest))?
        }
        "apns" => need("device token").map(|_| (Kind::Apns, "apns", rest))?,
        _ => {
            // a typo in the scheme may still be followed by a real token
            let shown = if rest.is_empty() {
                spec.to_string()
            } else {
                format!("{scheme}:{}", mask_token(&rest))
            };
            return Err(format!(
                "unknown target `{shown}`: use a name from [targets], or sim, sim:<device>, fcm:<token>, topic:<name>, condition:<expr>, apns:<token>"
            ));
        }
    })
}

/// `fcm:abcd…wxyz`: enough to recognise a token, not enough to use it.
pub fn mask(spec: &str) -> String {
    match spec.split_once(':') {
        Some((scheme, rest)) if matches!(scheme, "fcm" | "apns") => {
            format!("{scheme}:{}", mask_token(rest))
        }
        _ => spec.to_string(),
    }
}

/// The first and last four characters of a token longer than 12, with `…` between.
pub fn mask_token(token: &str) -> String {
    let chars: Vec<char> = token.chars().collect();
    if chars.len() <= 12 {
        return token.to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_inline_tokens_only() {
        assert_eq!(mask("fcm:dGhpcyBpcyBhIHRva2Vu"), "fcm:dGhp…a2Vu");
        assert_eq!(mask("apns:short"), "apns:short");
        assert_eq!(mask("pixel"), "pixel");
        assert_eq!(mask("topic:news"), "topic:news");
    }
}
