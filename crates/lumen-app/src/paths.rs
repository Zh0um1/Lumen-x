//! Data-directory detection and migration-compatible paths.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SETTINGS_FILE: &str = "lumen-x-settings.json";
pub const INDEX_FILE: &str = "index.sqlite";
pub const INDEX_LOCK_FILE: &str = "index.lock";
pub const INDEX_BACKUP_SUFFIX: &str = ".lumen-x-backup-v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataPaths {
    root: PathBuf,
}

impl DataPaths {
    pub fn detect() -> Self {
        if let Some(root) = std::env::var_os("LUMEN_X_DATA_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
        {
            return Self::from_root(root);
        }

        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            return Self::from_root(
                home.join("Library")
                    .join("Application Support")
                    .join("Lumen"),
            );
        }

        #[cfg(windows)]
        {
            let exe = std::env::current_exe().ok();
            if let Some(portable) = exe
                .as_deref()
                .and_then(Path::parent)
                .map(|dir| dir.join("data"))
                .filter(|dir| dir.is_dir())
            {
                return Self::from_root(portable);
            }
            if let Some(local) = std::env::var_os("LOCALAPPDATA")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
            {
                return Self::from_root(local.join("Lumen"));
            }
        }

        #[cfg(not(any(target_os = "macos", windows)))]
        {
            if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
            {
                return Self::from_root(xdg.join("lumen-x"));
            }
            let home = std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            return Self::from_root(home.join(".local").join("share").join("lumen-x"));
        }

        #[allow(unreachable_code)]
        Self::from_root(std::env::temp_dir().join("lumen-x"))
    }

    pub fn from_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join(SETTINGS_FILE)
    }

    pub fn index_database(&self) -> PathBuf {
        self.root.join(INDEX_FILE)
    }

    pub fn index_lock(&self) -> PathBuf {
        self.root.join(INDEX_LOCK_FILE)
    }

    pub fn index_backup(&self) -> PathBuf {
        self.root.join(format!("{INDEX_FILE}{INDEX_BACKUP_SUFFIX}"))
    }

    pub fn legacy_json_settings(&self) -> Vec<PathBuf> {
        vec![
            self.root.join("windows-settings.json"),
            self.root.join("settings.json"),
        ]
    }

    pub fn legacy_snippets(&self) -> PathBuf {
        self.root.join("Snippets").join("snippets.json")
    }

    pub fn ensure(&self) -> io::Result<()> {
        fs::create_dir_all(&self.root)?;
        secure_directory(&self.root)
    }

    /// Creates a one-time copy of an existing legacy index before the first
    /// Lumen-x write. The marker is only written after the copy succeeds.
    pub fn backup_index_once(&self) -> io::Result<Option<PathBuf>> {
        let index = self.index_database();
        if !index.is_file() {
            return Ok(None);
        }
        let backup = self.index_backup();
        if backup.exists() {
            return Ok(Some(backup));
        }
        let temporary = self
            .root
            .join(format!("{INDEX_FILE}.backup-{}", std::process::id()));
        fs::copy(&index, &temporary)?;
        fs::rename(&temporary, &backup)?;
        Ok(Some(backup))
    }
}

#[cfg(unix)]
fn secure_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
fn secure_directory(_path: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_share_the_legacy_lumen_data_root() {
        let paths = DataPaths::from_root("/tmp/lumen-test");
        assert_eq!(
            paths.index_database(),
            Path::new("/tmp/lumen-test/index.sqlite")
        );
        assert_eq!(
            paths.settings(),
            Path::new("/tmp/lumen-test/lumen-x-settings.json")
        );
        assert!(
            paths
                .legacy_json_settings()
                .iter()
                .any(|path| path.ends_with("windows-settings.json"))
        );
    }
}
