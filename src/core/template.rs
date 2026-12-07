//! A template is one push written as an FCM v1 `message`, with `{{name}}` placeholders.

use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Looks up `{{env.NAME}}`. The caller decides where values come from, so this module
/// never reads the process environment itself.
pub type Env = fn(&str) -> Option<String>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    #[serde(default)]
    pub description: Option<String>,
    /// Default values for the placeholders; `--set name=value` overrides them.
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
    pub message: Value,
}

impl Template {
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_saphyr::from_str(text).map_err(|e| e.to_string())
    }

    /// The message with every placeholder filled in.
    pub fn render(&self, sets: &[(String, String)], env: Env) -> Result<Value, String> {
        fill_all(&self.message, &self.vars(sets), env)
    }

    /// The message with what can be filled, and the names that had no value.
    pub fn render_partial(&self, sets: &[(String, String)], env: Env) -> (Value, Vec<String>) {
        let mut missing = Vec::new();
        let message = fill(&self.message, &self.vars(sets), env, &mut missing);
        missing.sort();
        missing.dedup();
        (message, missing)
    }

    fn vars(&self, sets: &[(String, String)]) -> BTreeMap<String, Value> {
        let mut vars = self.params.clone();
        for (k, v) in sets {
            vars.insert(k.clone(), scalar(v));
        }
        vars
    }
}

/// `message` with `notification.title` and `notification.body` replaced where given.
pub fn with_text(
    mut message: Value,
    title: Option<&str>,
    body: Option<&str>,
) -> Result<Value, String> {
    if title.is_none() && body.is_none() {
        return Ok(message);
    }
    let Some(top) = message.as_object_mut() else {
        return Err("--title and --body need the template's `message` to be a mapping".into());
    };
    let notification = top.entry("notification").or_insert(Value::Null);
    if notification.is_null() {
        *notification = Value::Object(Map::new());
    }
    let Some(notification) = notification.as_object_mut() else {
        return Err(
            "--title and --body need `notification` in the template to be a mapping".into(),
        );
    };
    for (key, value) in [("title", title), ("body", body)] {
        if let Some(v) = value {
            notification.insert(key.into(), v.into());
        }
    }
    Ok(message)
}

/// `--set badge=3` gives a number, `--set name=Ada` a string.
fn scalar(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_string()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn lookup(key: &str, vars: &BTreeMap<String, Value>, env: Env) -> Option<Value> {
    match key {
        "uuid" => Some(uuid::Uuid::new_v4().to_string().into()),
        "unix" => Some(now().into()),
        _ => match key.strip_prefix("env.") {
            Some(name) => env(name).map(Value::String),
            None => vars.get(key).cloned(),
        },
    }
}

/// Fills placeholders everywhere in `value`, failing with every name that has no value.
pub fn fill_all(value: &Value, vars: &BTreeMap<String, Value>, env: Env) -> Result<Value, String> {
    let mut missing = Vec::new();
    let out = fill(value, vars, env, &mut missing);
    if missing.is_empty() {
        return Ok(out);
    }
    missing.sort();
    missing.dedup();
    Err(format!(
        "no value for {}: add it under `params:`, pass --set NAME=VALUE, or set the environment variable",
        missing.join(", ")
    ))
}

fn fill(
    value: &Value,
    vars: &BTreeMap<String, Value>,
    env: Env,
    missing: &mut Vec<String>,
) -> Value {
    match value {
        Value::String(s) => fill_str(s, vars, env, missing),
        Value::Array(a) => a.iter().map(|v| fill(v, vars, env, missing)).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| (k.clone(), fill(v, vars, env, missing)))
            .collect(),
        other => other.clone(),
    }
}

fn fill_str(s: &str, vars: &BTreeMap<String, Value>, env: Env, missing: &mut Vec<String>) -> Value {
    // a string that is exactly one placeholder takes the value's own type
    if let Some(key) = s.strip_prefix("{{").and_then(|r| r.strip_suffix("}}"))
        && !key.contains("{{")
        && !key.contains("}}")
    {
        return lookup(key.trim(), vars, env).unwrap_or_else(|| {
            missing.push(key.trim().to_string());
            Value::String(s.to_string())
        });
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start..].find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        let key = rest[start + 2..start + len].trim();
        match lookup(key, vars, env) {
            Some(Value::String(v)) => out.push_str(&v),
            Some(v) => out.push_str(&v.to_string()),
            None => {
                missing.push(key.to_string());
                out.push_str(&rest[start..start + len + 2]);
            }
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    Value::String(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn fills_params_sets_and_keeps_types() {
        let t = Template::parse(
            "params: { sender: Ada, badge: 1 }\nmessage:\n  notification: { title: '{{sender}} says hi', body: '{{ sender }}' }\n  apns: { payload: { aps: { badge: '{{badge}}' } } }\n",
        )
        .unwrap();
        let m = t.render(&[("badge".into(), "3".into())], no_env).unwrap();
        assert_eq!(m["notification"]["title"], "Ada says hi");
        assert_eq!(m["notification"]["body"], "Ada");
        assert_eq!(m["apns"]["payload"]["aps"]["badge"], json!(3));
    }

    #[test]
    fn names_every_missing_value() {
        let t = Template::parse("message: { data: { a: '{{x}}', b: 'id {{y}}', c: '{{x}}' } }")
            .unwrap();
        let err = t.render(&[], no_env).unwrap_err();
        assert!(err.starts_with("no value for x, y:"), "{err}");
    }

    #[test]
    fn built_in_values() {
        let t = Template::parse(
            "message: { data: { e: '{{env.HOME_DIR}}', id: '{{uuid}}', t: '{{unix}}' } }",
        )
        .unwrap();
        let env: Env = |name| (name == "HOME_DIR").then(|| "/home/ada".to_string());
        let m = t.render(&[], env).unwrap();
        assert_eq!(m["data"]["e"], "/home/ada");
        assert_eq!(m["data"]["id"].as_str().unwrap().len(), 36);
        assert!(m["data"]["t"].as_u64().unwrap() > 1_700_000_000);
    }

    #[test]
    fn title_and_body_replace_the_notification_text() {
        let m = with_text(
            json!({ "notification": { "title": "a", "image": "i" } }),
            Some("T"),
            None,
        );
        assert_eq!(
            m.unwrap(),
            json!({ "notification": { "title": "T", "image": "i" } })
        );
        let m = with_text(json!({ "notification": null }), None, Some("B"));
        assert_eq!(m.unwrap(), json!({ "notification": { "body": "B" } }));
        assert_eq!(with_text(json!("x"), None, None).unwrap(), json!("x"));
    }

    #[test]
    fn title_on_a_message_that_is_not_a_mapping_is_an_error() {
        assert!(with_text(json!("hello"), Some("T"), None).is_err());
        assert!(with_text(json!({ "notification": "hi" }), Some("T"), None).is_err());
    }

    #[test]
    fn rejects_unknown_fields() {
        assert!(Template::parse("mesage: {}").is_err());
    }
}
