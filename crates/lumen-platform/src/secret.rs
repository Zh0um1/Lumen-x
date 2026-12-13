use crate::error::{PlatformError, PlatformResult};
use crate::traits::SecretStore;
use std::collections::BTreeMap;
#[cfg(unix)]
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct InMemorySecretStore {
    values: BTreeMap<String, String>,
}

impl SecretStore for InMemorySecretStore {
    fn get(&mut self, key: &str) -> PlatformResult<Option<String>> {
        Ok(self.values.get(key).cloned())
    }

    fn set(&mut self, key: &str, value: &str) -> PlatformResult<()> {
        self.values.insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&mut self, key: &str) -> PlatformResult<()> {
        self.values.remove(key);
        Ok(())
    }

    fn backend_name(&self) -> &'static str {
        "in-memory"
    }
}

/// Uses the OS keychain/credential helper. Secrets are never written to the
/// settings JSON.
#[derive(Clone, Debug, Default)]
pub struct CommandSecretStore;

impl CommandSecretStore {
    pub fn new() -> Self {
        Self
    }

    #[cfg(unix)]
    const SERVICE: &'static str = "io.github.surfire.lumen-x";
}

impl SecretStore for CommandSecretStore {
    fn get(&mut self, key: &str) -> PlatformResult<Option<String>> {
        #[cfg(target_os = "macos")]
        {
            let output = Command::new("security")
                .args([
                    "find-generic-password",
                    "-s",
                    Self::SERVICE,
                    "-a",
                    key,
                    "-w",
                ])
                .output()?;
            if !output.status.success() {
                return Ok(None);
            }
            let value = String::from_utf8_lossy(&output.stdout)
                .trim_end_matches(['\n', '\r'])
                .to_owned();
            Ok((!value.is_empty()).then_some(value))
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let output = Command::new("secret-tool")
                .args(["lookup", "service", Self::SERVICE, "account", key])
                .output()
                .map_err(|_| PlatformError::Unsupported("system secret storage"))?;
            if !output.status.success() {
                return Ok(None);
            }
            let value = String::from_utf8_lossy(&output.stdout).into_owned();
            Ok((!value.is_empty()).then_some(value))
        }
        #[cfg(windows)]
        {
            let _ = key;
            Err(PlatformError::Unsupported(
                "Windows Credential Manager adapter",
            ))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = key;
            Err(PlatformError::Unsupported("system secret storage"))
        }
    }

    fn set(&mut self, key: &str, value: &str) -> PlatformResult<()> {
        #[cfg(target_os = "macos")]
        {
            let status = Command::new("security")
                .args([
                    "add-generic-password",
                    "-U",
                    "-s",
                    Self::SERVICE,
                    "-a",
                    key,
                    "-w",
                    value,
                ])
                .status()?;
            if status.success() {
                Ok(())
            } else {
                Err(PlatformError::message("Keychain write failed"))
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::io::Write;
            let mut child = Command::new("secret-tool")
                .args([
                    "store",
                    "--label",
                    key,
                    "service",
                    Self::SERVICE,
                    "account",
                    key,
                ])
                .stdin(std::process::Stdio::piped())
                .spawn()
                .map_err(|_| PlatformError::Unsupported("system secret storage"))?;
            child
                .stdin
                .take()
                .ok_or_else(|| PlatformError::message("secret-tool has no stdin"))?
                .write_all(value.as_bytes())?;
            let status = child.wait()?;
            if status.success() {
                Ok(())
            } else {
                Err(PlatformError::message("secret store write failed"))
            }
        }
        #[cfg(windows)]
        {
            let _ = (key, value);
            Err(PlatformError::Unsupported(
                "Windows Credential Manager adapter",
            ))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (key, value);
            Err(PlatformError::Unsupported("system secret storage"))
        }
    }

    fn delete(&mut self, key: &str) -> PlatformResult<()> {
        #[cfg(target_os = "macos")]
        {
            let _ = Command::new("security")
                .args(["delete-generic-password", "-s", Self::SERVICE, "-a", key])
                .status()?;
            Ok(())
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = Command::new("secret-tool")
                .args(["clear", "service", Self::SERVICE, "account", key])
                .status();
            Ok(())
        }
        #[cfg(windows)]
        {
            let _ = key;
            Err(PlatformError::Unsupported(
                "Windows Credential Manager adapter",
            ))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = key;
            Err(PlatformError::Unsupported("system secret storage"))
        }
    }

    fn backend_name(&self) -> &'static str {
        #[cfg(windows)]
        {
            "unsupported"
        }
        #[cfg(not(windows))]
        {
            "system"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_secret_store_round_trips() {
        let mut store = InMemorySecretStore::default();
        assert_eq!(store.get("api").unwrap(), None);
        store.set("api", "secret").unwrap();
        assert_eq!(store.get("api").unwrap().as_deref(), Some("secret"));
        store.delete("api").unwrap();
        assert_eq!(store.get("api").unwrap(), None);
    }
}
