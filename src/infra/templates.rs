//! Finds and reads template files.

use crate::core::config::Config;
use crate::core::template::Template;
use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &["yaml", "yml", "json"];

/// A template by name in the templates folder, or by path.
pub fn find(config: &Config, name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(name);
    if path.is_file() {
        return Ok(path);
    }
    let dir = config.templates_dir();
    EXTENSIONS
        .iter()
        .map(|ext| dir.join(format!("{name}.{ext}")))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            format!(
                "no template `{name}`: not a file, and not in {}",
                config.display(&dir)
            )
        })
}

/// Every template in the templates folder, sorted.
pub fn list(config: &Config) -> Result<Vec<PathBuf>, String> {
    let dir = config.templates_dir();
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", config.display(&dir)))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|x| EXTENSIONS.iter().any(|e| x == *e))
        })
        .collect();
    found.sort();
    Ok(found)
}

/// Reads and parses one template. The error does not repeat the path.
pub fn read(path: &Path) -> Result<Template, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Template::parse(&text)
}

/// Finds, reads and parses a template; the error names the file.
pub fn load(config: &Config, name: &str) -> Result<Template, String> {
    let path = find(config, name)?;
    read(&path).map_err(|e| format!("{}: {e}", config.display(&path)))
}
