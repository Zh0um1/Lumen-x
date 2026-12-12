//! Cross-process index writer lease.
//!
//! The lease is a create-new file containing the owner PID. A dead owner is
//! considered stale; a live owner must be closed before indexing can start.

use crate::json::{MAX_JSON_NESTING, nesting_exceeds};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockInfo {
    pub pid: u32,
    pub created_unix: u64,
    pub host: String,
    pub process: String,
}

#[derive(Debug)]
pub enum LockError {
    Held(LockInfo),
    Io(io::Error),
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Held(info) => write!(
                f,
                "another index writer is running (pid {}, started {})",
                info.pid, info.created_unix
            ),
            Self::Io(error) => write!(f, "index lock error: {error}"),
        }
    }
}

impl std::error::Error for LockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Held(_) => None,
            Self::Io(error) => Some(error),
        }
    }
}

#[derive(Debug)]
pub struct IndexLock {
    path: PathBuf,
    info: LockInfo,
    _file: File,
}

impl IndexLock {
    pub fn acquire(path: impl Into<PathBuf>) -> Result<Self, LockError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(LockError::Io)?;
        }

        for _ in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let info = LockInfo {
                        pid: std::process::id(),
                        created_unix: unix_now(),
                        host: std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_owned()),
                        process: std::env::current_exe()
                            .ok()
                            .and_then(|path| {
                                path.file_name()
                                    .and_then(|name| name.to_str())
                                    .map(ToOwned::to_owned)
                            })
                            .unwrap_or_else(|| "lumen-x".to_owned()),
                    };
                    let bytes = serde_json::to_vec_pretty(&info)
                        .map_err(|error| LockError::Io(io::Error::other(error)))?;
                    file.write_all(&bytes).map_err(LockError::Io)?;
                    file.write_all(b"\n").map_err(LockError::Io)?;
                    file.sync_all().map_err(LockError::Io)?;
                    return Ok(Self {
                        path,
                        info,
                        _file: file,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let bytes = fs::read(&path).map_err(LockError::Io)?;
                    if nesting_exceeds(&bytes, MAX_JSON_NESTING) {
                        return Err(LockError::Io(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "index lock JSON nesting exceeds the limit",
                        )));
                    }
                    let info: LockInfo = serde_json::from_slice(&bytes)
                        .map_err(|error| LockError::Io(io::Error::other(error.to_string())))?;
                    if process_alive(info.pid) {
                        return Err(LockError::Held(info));
                    }
                    // The owner is gone, but another process may have replaced the
                    // lease while we inspected it. Remove it only if the contents
                    // are unchanged, then retry.
                    match fs::read(&path) {
                        Ok(current) if current == bytes => {
                            fs::remove_file(&path).map_err(LockError::Io)?;
                        }
                        Ok(_) => continue,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                        Err(error) => return Err(LockError::Io(error)),
                    }
                }
                Err(error) => return Err(LockError::Io(error)),
            }
        }
        Err(LockError::Io(io::Error::new(
            io::ErrorKind::WouldBlock,
            "could not acquire index lock after stale-lock takeover",
        )))
    }

    pub fn info(&self) -> &LockInfo {
        &self.info
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if let Ok(bytes) = fs::read(&self.path)
            && !nesting_exceeds(&bytes, MAX_JSON_NESTING)
            && let Ok(info) = serde_json::from_slice::<LockInfo>(&bytes)
            && info.pid == self.info.pid
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn process_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn process_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    let filter = format!("PID eq {pid}");
    std::process::Command::new("tasklist")
        .args(["/FI", filter.as_str(), "/NH"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .is_some_and(|output| String::from_utf8_lossy(&output.stdout).contains(&pid.to_string()))
}

#[cfg(not(any(unix, windows)))]
fn process_alive(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "lumen-x-lock-{}-{}-{name}",
            std::process::id(),
            unix_now()
        ))
    }

    #[test]
    fn a_live_lease_excludes_a_second_writer_and_releases_on_drop() {
        let path = temp_path("live.lock");
        let lock = IndexLock::acquire(&path).unwrap();
        assert_eq!(lock.info().pid, std::process::id());
        assert!(matches!(
            IndexLock::acquire(&path),
            Err(LockError::Held(info)) if info.pid == std::process::id()
        ));
        drop(lock);
        assert!(!path.exists());
        let _ = IndexLock::acquire(&path).unwrap();
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_stale_lease_is_taken_over() {
        let path = temp_path("stale.lock");
        fs::write(
            &path,
            br#"{"pid":4294967295,"created_unix":0,"host":"old","process":"gone"}"#,
        )
        .unwrap();
        let lock = IndexLock::acquire(&path).unwrap();
        assert_eq!(lock.info().pid, std::process::id());
        drop(lock);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn corrupt_lease_is_reported_not_silently_stolen() {
        let path = temp_path("corrupt.lock");
        fs::write(&path, b"not json").unwrap();
        assert!(matches!(IndexLock::acquire(&path), Err(LockError::Io(_))));
        let _ = fs::remove_file(path);
    }
}
