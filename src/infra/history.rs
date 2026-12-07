//! A local log of sends for `pushbench history`. Each entry keeps the template name, the
//! `--set`, `--title` and `--body` values and the target names, with inline tokens masked.
//! It never keeps credentials or the rendered payload. On Unix only the user can read it.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub time: u64,
    pub template: Option<String>,
    #[serde(default)]
    pub sets: Vec<(String, String)>,
    pub title: Option<String>,
    pub body: Option<String>,
    /// Target names; inline tokens are stored masked, so those can't be resent.
    pub to: Vec<String>,
    pub ok: bool,
}

fn path() -> PathBuf {
    std::env::var_os("PUSHBENCH_HISTORY")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_default()
                .join("pushbench/history.jsonl")
        })
}

pub fn append(entry: &Entry) -> Result<(), String> {
    append_to(&path(), entry)
}

/// Every entry, oldest first; unreadable lines are skipped.
pub fn read() -> Vec<Entry> {
    read_from(&path())
}

fn append_to(path: &Path, entry: &Entry) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        create_private_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut file = open_private(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let line = serde_json::to_string(entry).map_err(|e| e.to_string())?;
    writeln!(file, "{line}").map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)
}

/// Opens for appending, created readable by the user only. A file made by an older
/// version with wider permissions is narrowed.
#[cfg(unix)]
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    if file.metadata()?.permissions().mode() & 0o077 != 0 {
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

fn read_from(path: &Path) -> Vec<Entry> {
    std::fs::read(path)
        .unwrap_or_default()
        .split(|&b| b == b'\n')
        .filter_map(|l| serde_json::from_slice(l).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        Entry {
            time: 1,
            template: Some("chat".into()),
            sets: vec![("a".into(), "b".into())],
            title: None,
            body: None,
            to: vec!["sim".into()],
            ok: true,
        }
    }

    fn temp_file() -> PathBuf {
        std::env::temp_dir()
            .join(format!("pushbench-history-{}", uuid::Uuid::new_v4()))
            .join("history.jsonl")
    }

    #[test]
    fn appends_and_reads_back() {
        let file = temp_file();
        let e = entry();
        append_to(&file, &e).unwrap();
        append_to(
            &file,
            &Entry {
                ok: false,
                ..e.clone()
            },
        )
        .unwrap();
        assert_eq!(read_from(&file), vec![e.clone(), Entry { ok: false, ..e }]);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_damaged_line_hides_only_itself() {
        let file = temp_file();
        append_to(&file, &entry()).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap();
        f.write_all(b"\xff\xfe not json\n").unwrap();
        append_to(&file, &entry()).unwrap();
        assert_eq!(read_from(&file).len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let file = temp_file();
        append_to(&file, &entry()).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(file.parent().unwrap()), 0o700);

        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        append_to(&file, &entry()).unwrap();
        assert_eq!(mode(&file), 0o600);
    }
}
