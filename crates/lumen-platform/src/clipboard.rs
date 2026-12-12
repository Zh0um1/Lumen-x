use crate::error::{PlatformError, PlatformResult};
use crate::traits::ClipboardService;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default)]
pub struct InMemoryClipboard {
    text: Option<String>,
}

impl ClipboardService for InMemoryClipboard {
    fn read_text(&mut self) -> PlatformResult<Option<String>> {
        Ok(self.text.clone())
    }

    fn write_text(&mut self, text: &str) -> PlatformResult<()> {
        self.text = Some(text.to_owned());
        Ok(())
    }

    fn clear(&mut self) -> PlatformResult<()> {
        self.text = None;
        Ok(())
    }

    fn backend_name(&self) -> &'static str {
        "in-memory"
    }
}

/// Command-backed clipboard used until the AppKit/Win32 adapters replace the
/// underlying helper. The trait keeps callers platform-agnostic.
#[derive(Clone, Debug, Default)]
pub struct CommandClipboard;

impl CommandClipboard {
    pub fn new() -> Self {
        Self
    }
}

impl ClipboardService for CommandClipboard {
    fn read_text(&mut self) -> PlatformResult<Option<String>> {
        #[cfg(target_os = "macos")]
        let output = Command::new("pbpaste").output();

        #[cfg(windows)]
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-Clipboard -Raw",
            ])
            .output();

        #[cfg(all(unix, not(target_os = "macos")))]
        let output = Command::new("wl-paste")
            .arg("--no-newline")
            .output()
            .or_else(|_| {
                Command::new("xclip")
                    .args(["-selection", "clipboard", "-o"])
                    .output()
            });

        #[cfg(not(any(unix, windows)))]
        let output = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no clipboard backend",
        ));

        let output = output.map_err(|error| {
            PlatformError::Unavailable(format!("clipboard reader is not available: {error}"))
        })?;
        if !output.status.success() {
            return Err(PlatformError::Unavailable(
                "clipboard reader failed".to_owned(),
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok((!text.is_empty()).then_some(text))
    }

    fn write_text(&mut self, text: &str) -> PlatformResult<()> {
        #[cfg(target_os = "macos")]
        let mut child = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|error| {
                PlatformError::Unavailable(format!("pbcopy is not available: {error}"))
            })?;

        #[cfg(windows)]
        let mut child = Command::new("clip")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|error| {
                PlatformError::Unavailable(format!("clip.exe is not available: {error}"))
            })?;

        #[cfg(all(unix, not(target_os = "macos")))]
        let mut child = Command::new("wl-copy")
            .stdin(Stdio::piped())
            .spawn()
            .or_else(|_| {
                Command::new("xclip")
                    .args(["-selection", "clipboard"])
                    .stdin(Stdio::piped())
                    .spawn()
            })
            .map_err(|error| {
                PlatformError::Unavailable(format!("clipboard writer is not available: {error}"))
            })?;

        #[cfg(not(any(unix, windows)))]
        let mut child = return Err(PlatformError::Unsupported("clipboard write"));

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| PlatformError::message("clipboard writer has no stdin"))?;
        stdin.write_all(text.as_bytes())?;
        drop(stdin);
        let status = child.wait()?;
        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::Unavailable(
                "clipboard writer exited unsuccessfully".to_owned(),
            ))
        }
    }

    fn clear(&mut self) -> PlatformResult<()> {
        self.write_text("")
    }

    fn backend_name(&self) -> &'static str {
        "command"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_clipboard_round_trips_and_clears() {
        let mut clipboard = InMemoryClipboard::default();
        assert_eq!(clipboard.read_text().unwrap(), None);
        clipboard.write_text("hello").unwrap();
        assert_eq!(clipboard.read_text().unwrap().as_deref(), Some("hello"));
        clipboard.clear().unwrap();
        assert_eq!(clipboard.read_text().unwrap(), None);
    }
}
