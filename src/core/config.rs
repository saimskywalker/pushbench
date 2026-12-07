//! `pushbench.toml` (committed, no secrets) and `pushbench.local.toml` (git-ignored:
//! tokens and key paths), merged, and the targets they name. `infra::config_file` reads
//! the files; nothing here touches the disk or the environment.

use crate::core::render::FcmTo;
use crate::core::target::{Kind, Target, mask, parse_spec};
use crate::core::template::{Env, fill_all};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const FILE: &str = "pushbench.toml";
pub const LOCAL_FILE: &str = "pushbench.local.toml";

pub struct Config {
    /// The folder holding `pushbench.toml`, or the working folder if there is none.
    pub dir: PathBuf,
    pub found: bool,
    /// The user's home folder, for `~/` in paths and for shortening paths in messages.
    pub home: Option<PathBuf>,
    /// Where `{{env.NAME}}` values come from.
    pub env: Env,
    root: Map<String, Value>,
}

impl Config {
    /// A config from the parsed `pushbench.toml` and `pushbench.local.toml` tables.
    /// `found` is false when there is no `pushbench.toml`.
    pub fn new(
        dir: PathBuf,
        found: bool,
        home: Option<PathBuf>,
        env: Env,
        tables: Vec<Map<String, Value>>,
    ) -> Self {
        let mut root = Map::new();
        for table in tables {
            merge(&mut root, table);
        }
        Self {
            dir,
            found,
            home,
            env,
            root,
        }
    }

    /// Whether the config has a top-level key or section, e.g. `fcm`.
    pub fn has(&self, key: &str) -> bool {
        self.root.contains_key(key)
    }

    pub fn templates_dir(&self) -> PathBuf {
        self.path(
            self.root
                .get("templates")
                .and_then(Value::as_str)
                .unwrap_or("push"),
        )
    }

    /// `~/x` from home, a relative path from the config folder.
    pub fn path(&self, p: &str) -> PathBuf {
        match p.strip_prefix("~/") {
            Some(rest) => self.home.clone().unwrap_or_default().join(rest),
            None => self.dir.join(p),
        }
    }

    /// A path for messages and reports: relative to the config folder when it is inside
    /// it, `~/...` when it is under the home folder, otherwise as given. Relative paths
    /// use `/` on every system, so reports read the same everywhere.
    pub fn display(&self, path: &Path) -> String {
        match path.strip_prefix(&self.dir) {
            Ok(rel) if self.found && !rel.as_os_str().is_empty() => slashed(rel),
            _ => self.home_relative(path),
        }
    }

    /// `path` with the home folder written as `~`.
    pub fn home_relative(&self, path: &Path) -> String {
        home_relative(path, self.home.as_deref())
    }

    /// Target names and what they point at, as written.
    pub fn aliases(&self) -> BTreeMap<String, String> {
        let Some(Value::Object(targets)) = self.root.get("targets") else {
            return BTreeMap::new();
        };
        targets
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.as_str().or(v["to"].as_str()).unwrap_or("?").to_string(),
                )
            })
            .collect()
    }

    /// A target from an alias in `[targets]` or a spec such as `fcm:<token>`.
    pub fn target(&self, name: &str) -> Result<Target, String> {
        // `name` may be an inline token: never put it in a message unmasked
        let shown = mask(name);
        let entry = self.root.get("targets").and_then(|t| t.get(name)).cloned();
        let (spec, overrides) = match entry {
            Some(Value::String(spec)) => (spec, Map::new()),
            Some(Value::Object(mut o)) => match o.remove("to") {
                Some(Value::String(spec)) => (spec, o),
                _ => return Err(format!("target `{shown}` needs `to = \"...\"`")),
            },
            Some(_) => return Err(format!("target `{shown}` must be a string or a table")),
            None => (name.to_string(), Map::new()),
        };
        let (kind, section, address) = parse_spec(&spec)?;

        let mut settings = Map::new();
        for key in ["bundle_id", "package", "fcm_compat"] {
            if let Some(v) = self.root.get(key) {
                settings.insert(key.into(), v.clone());
            }
        }
        if let Some(Value::Object(s)) = self.root.get(section) {
            merge(&mut settings, s.clone());
        }
        merge(&mut settings, overrides);
        let settings = fill_all(&Value::Object(settings), &BTreeMap::new(), self.env)
            .map_err(|e| format!("target `{shown}`: {e}"))?;
        let address = fill_all(&Value::String(address), &BTreeMap::new(), self.env)
            .map_err(|e| format!("target `{shown}`: {e}"))?;

        let mut target: Target = serde_json::from_value(settings)
            .map_err(|e| format!("target `{shown}` ([{section}] or [targets]): {e}"))?;
        target.address = address.as_str().unwrap_or_default().to_string();
        for path in [&mut target.key, &mut target.credentials]
            .into_iter()
            .flatten()
        {
            *path = self.path(path).display().to_string();
        }
        target.kind = match kind {
            Kind::Fcm(to) => Kind::Fcm(match to {
                FcmTo::Token(_) => FcmTo::Token(target.address.clone()),
                FcmTo::Topic(_) => FcmTo::Topic(target.address.clone()),
                FcmTo::Condition(_) => FcmTo::Condition(target.address.clone()),
            }),
            k => k,
        };
        target.name = name.to_string();
        Ok(target)
    }
}

/// `path` with `home` written as `~`.
pub fn home_relative(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if !rest.as_os_str().is_empty() => format!("~/{}", slashed(rest)),
        _ => path.display().to_string(),
    }
}

/// A relative path with `/` between its parts.
fn slashed(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn merge(into: &mut Map<String, Value>, from: Map<String, Value>) {
    for (k, v) in from {
        match (into.get_mut(&k), v) {
            (Some(Value::Object(a)), Value::Object(b)) => merge(a, b),
            (_, v) => {
                into.insert(k, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    fn config(toml_text: &str, local: Option<&str>) -> Config {
        let mut tables = vec![toml::from_str(toml_text).unwrap()];
        if let Some(l) = local {
            tables.push(toml::from_str(l).unwrap());
        }
        Config::new(
            PathBuf::from("/work/app"),
            true,
            Some(PathBuf::from("/home/ada")),
            no_env,
            tables,
        )
    }

    #[test]
    fn aliases_merge_sections_and_the_local_file() {
        let c = config(
            "bundle_id = 'com.example.app'\n[apns]\nkey_id = 'K'\nteam_id = 'T'\nenvironment = 'sandbox'\n[targets]\nphone = { to = 'apns:tok123', environment = 'production' }\nsim = 'sim'\n",
            Some("[apns]\nkey = '~/keys/AuthKey_K.p8'\n"),
        );
        assert!(c.found);
        let t = c.target("phone").unwrap();
        assert_eq!(t.kind, Kind::Apns);
        assert_eq!(t.address, "tok123");
        assert_eq!(t.environment.as_deref(), Some("production"));
        assert_eq!(
            t.key,
            Some(
                PathBuf::from("/home/ada")
                    .join("keys/AuthKey_K.p8")
                    .display()
                    .to_string()
            )
        );
        assert_eq!(t.bundle_id.as_deref(), Some("com.example.app"));
        assert!(t.fcm_compat);
        assert_eq!(c.target("sim").unwrap().address, "booted");
        assert_eq!(c.aliases()["phone"], "apns:tok123");
    }

    #[test]
    fn inline_specs() {
        let c = config("[fcm]\nproject = 'demo'\n", None);
        let t = c.target("topic:news").unwrap();
        assert_eq!(t.kind, Kind::Fcm(FcmTo::Topic("news".into())));
        assert_eq!(t.project.as_deref(), Some("demo"));
        assert_eq!(c.target("sim:iPhone 17").unwrap().address, "iPhone 17");
        assert!(c.target("fcm:").unwrap_err().contains("device token"));
        assert!(c.target("pager").unwrap_err().starts_with("unknown target"));
    }

    #[test]
    fn typos_in_settings_are_errors() {
        let c = config("[targets]\nx = { to = 'sim', bundel_id = 'a' }\n", None);
        assert!(c.target("x").unwrap_err().contains("bundel_id"));
    }

    #[test]
    fn errors_never_show_an_inline_token() {
        let token = "0123456789abcdef0123456789abcdefSECRET";
        let typo = config("[fcm]\nprojcet = 'demo'\n", None);
        let missing = config("[fcm]\nproject = '{{env.NOPE}}'\n", None);
        for err in [
            typo.target(&format!("fcm:{token}")).unwrap_err(),
            missing.target(&format!("fcm:{token}")).unwrap_err(),
            typo.target(&format!("fmc:{token}")).unwrap_err(),
        ] {
            assert!(!err.contains(token), "{err}");
            assert!(err.contains("0123…CRET"), "{err}");
        }
    }

    #[test]
    fn paths_in_messages_are_project_or_home_relative() {
        let c = config("", None);
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(c.display(&p("/work/app/push/chat.yaml")), "push/chat.yaml");
        assert_eq!(c.display(&p("/home/ada/keys/a.json")), "~/keys/a.json");
        assert_eq!(
            c.display(&p("/etc/keys/a.json")),
            p("/etc/keys/a.json").display().to_string()
        );
        let nested = p("/work/app").join("push").join("chat.yaml");
        assert_eq!(c.display(&nested), "push/chat.yaml");
    }
}
