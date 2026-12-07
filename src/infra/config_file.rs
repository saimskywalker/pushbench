//! Finds and reads `pushbench.toml` and `pushbench.local.toml`.

use crate::core::config::{Config, FILE, LOCAL_FILE};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// `{{env.NAME}}` from the process environment.
pub fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Finds `pushbench.toml` in `start` or a parent folder, and merges the local file over it.
pub fn load(start: &Path) -> Result<Config, String> {
    let home = dirs::home_dir();
    let Some(dir) = start.ancestors().find(|d| d.join(FILE).is_file()) else {
        return Ok(Config::new(
            start.to_path_buf(),
            false,
            home,
            env_var,
            vec![],
        ));
    };
    // ../ for each folder between the working folder and the config folder
    let up: PathBuf = start
        .strip_prefix(dir)
        .map(|rel| rel.components().map(|_| "..").collect())
        .unwrap_or_default();
    let mut tables = vec![read(&dir.join(FILE), &up.join(FILE))?];
    if dir.join(LOCAL_FILE).is_file() {
        tables.push(read(&dir.join(LOCAL_FILE), &up.join(LOCAL_FILE))?);
    }
    Ok(Config::new(dir.to_path_buf(), true, home, env_var, tables))
}

/// Parses one file. A syntax error names the line and column but never quotes the
/// line: `pushbench.local.toml` holds device tokens, and errors end up in CI logs.
fn read(path: &Path, shown: &Path) -> Result<Map<String, Value>, String> {
    let shown = shown.display();
    let bytes = std::fs::read(path).map_err(|e| format!("{shown}: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{shown}: not UTF-8 text"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    toml::from_str(text).map_err(|e| {
        let at = e.span().map_or(String::new(), |span| {
            let before = text.get(..span.start).unwrap_or(text);
            let line = before.matches('\n').count() + 1;
            let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
            format!(", line {line}, column {column}")
        });
        format!("{shown}{at}: {}", e.message())
    })
}

/// Writes a new file, creating its folder. Returns false, and writes nothing, if the file
/// exists. A `private` file is readable by the user only, on Unix.
pub fn create(path: &Path, text: &str, private: bool) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(path).map_err(fail)?;
    std::io::Write::write_all(&mut file, text.as_bytes()).map_err(fail)?;
    Ok(true)
}

/// Adds `name` to `dir/.gitignore` unless a line already says it. Returns whether it did.
pub fn git_ignore(dir: &Path, name: &str) -> Result<bool, String> {
    let ignore = dir.join(".gitignore");
    let current = std::fs::read_to_string(&ignore).unwrap_or_default();
    if current.lines().any(|l| l.trim() == name) {
        return Ok(false);
    }
    let sep = if current.is_empty() || current.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    std::fs::write(&ignore, format!("{current}{sep}{name}\n"))
        .map_err(|e| format!(".gitignore: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pushbench-config-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("app/lib")).unwrap();
        dir
    }

    #[test]
    fn finds_the_config_in_a_parent_folder() {
        let dir = temp_dir();
        std::fs::write(
            dir.join("app").join(FILE),
            "bundle_id = 'com.example.app'\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("app").join(LOCAL_FILE),
            "[targets]\nme = 'apns:tok'\n",
        )
        .unwrap();
        let c = load(&dir.join("app/lib")).unwrap();
        assert!(c.found);
        assert_eq!(c.dir, dir.join("app"));
        assert_eq!(c.aliases()["me"], "apns:tok");
        assert!(!load(&dir).unwrap().found);
    }

    #[test]
    fn a_syntax_error_does_not_quote_the_file() {
        let dir = temp_dir();
        std::fs::write(dir.join("app").join(FILE), "").unwrap();
        std::fs::write(
            dir.join("app").join(LOCAL_FILE),
            "[targets]\nphone = apns:0123456789abcdefSECRETTOKEN\n",
        )
        .unwrap();
        let err = load(&dir.join("app/lib")).err().unwrap();
        assert!(!err.contains("SECRETTOKEN"), "{err}");
        let shown = Path::new("..").join(LOCAL_FILE).display().to_string();
        assert!(
            err.starts_with(&format!("{shown}, line 2, column 9: ")),
            "{err}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_readable_by_the_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert!(create(&dir.join("secret.toml"), "x", true).unwrap());
        assert_eq!(mode(&dir.join("secret.toml")), 0o600);
        assert!(!create(&dir.join("secret.toml"), "y", true).unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.join("secret.toml")).unwrap(),
            "x"
        );
    }

    #[test]
    fn reads_a_byte_order_mark_and_crlf() {
        let dir = temp_dir();
        std::fs::write(
            dir.join("app").join(FILE),
            "\u{feff}bundle_id = 'com.example.app'\r\n[targets]\r\nsim = 'sim'\r\n",
        )
        .unwrap();
        let c = load(&dir.join("app")).unwrap();
        assert_eq!(
            c.target("sim").unwrap().bundle_id.as_deref(),
            Some("com.example.app")
        );
    }
}
