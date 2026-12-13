use crate::error::{PlatformError, PlatformResult};
use crate::traits::{FileDialogService, FileFilter};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct InMemoryFileDialog {
    pub folder: Option<PathBuf>,
    pub file: Option<PathBuf>,
    pub revealed: Vec<PathBuf>,
    pub opened: Vec<PathBuf>,
}

impl FileDialogService for InMemoryFileDialog {
    fn pick_folder(&mut self, _title: &str) -> PlatformResult<Option<PathBuf>> {
        Ok(self.folder.clone())
    }

    fn pick_file(
        &mut self,
        _title: &str,
        _filters: &[FileFilter],
    ) -> PlatformResult<Option<PathBuf>> {
        Ok(self.file.clone())
    }

    fn reveal(&mut self, path: &Path) -> PlatformResult<()> {
        self.revealed.push(path.to_path_buf());
        Ok(())
    }

    fn open(&mut self, path: &Path) -> PlatformResult<()> {
        self.opened.push(path.to_path_buf());
        Ok(())
    }

    fn backend_name(&self) -> &'static str {
        "in-memory"
    }
}

#[derive(Clone, Debug, Default)]
pub struct CommandFileDialog;

impl CommandFileDialog {
    pub fn new() -> Self {
        Self
    }

    fn run_capture(mut command: Command) -> PlatformResult<Option<PathBuf>> {
        let output = command.output()?;
        if !output.status.success() {
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Ok((!path.is_empty()).then(|| PathBuf::from(path)))
    }
}

impl FileDialogService for CommandFileDialog {
    fn pick_folder(&mut self, title: &str) -> PlatformResult<Option<PathBuf>> {
        #[cfg(target_os = "macos")]
        {
            let script = format!(
                "POSIX path of (choose folder with prompt \"{}\")",
                escape_applescript(title)
            );
            let mut command = Command::new("osascript");
            command.args(["-e", script.as_str()]);
            Self::run_capture(command)
        }

        #[cfg(windows)]
        {
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
                 $d.Description = '{}'; \
                 if ($d.ShowDialog() -eq 'OK') {{ $d.SelectedPath }}",
                title.replace('\'', "''")
            );
            let mut command = Command::new("powershell");
            command.args(["-NoProfile", "-NonInteractive", "-Command", script.as_str()]);
            Self::run_capture(command)
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut command = Command::new("zenity");
            command.args(["--file-selection", "--directory", "--title", title]);
            Self::run_capture(command)
                .map_err(|_| crate::error::PlatformError::Unsupported("native folder dialog"))
        }

        #[cfg(not(any(unix, windows)))]
        Err(crate::error::PlatformError::Unsupported(
            "native folder dialog",
        ))
    }

    fn pick_file(
        &mut self,
        title: &str,
        _filters: &[FileFilter],
    ) -> PlatformResult<Option<PathBuf>> {
        #[cfg(target_os = "macos")]
        {
            let script = format!(
                "POSIX path of (choose file with prompt \"{}\")",
                escape_applescript(title)
            );
            let mut command = Command::new("osascript");
            command.args(["-e", script.as_str()]);
            Self::run_capture(command)
        }

        #[cfg(windows)]
        {
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.OpenFileDialog; \
                 $d.Title = '{}'; \
                 if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}",
                title.replace('\'', "''")
            );
            let mut command = Command::new("powershell");
            command.args(["-NoProfile", "-NonInteractive", "-Command", script.as_str()]);
            Self::run_capture(command)
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let mut command = Command::new("zenity");
            command.args(["--file-selection", "--title", title]);
            Self::run_capture(command)
                .map_err(|_| crate::error::PlatformError::Unsupported("native file dialog"))
        }

        #[cfg(not(any(unix, windows)))]
        Err(crate::error::PlatformError::Unsupported(
            "native file dialog",
        ))
    }

    fn reveal(&mut self, path: &Path) -> PlatformResult<()> {
        #[cfg(target_os = "macos")]
        let status = Command::new("open").arg("-R").arg(path).status()?;

        #[cfg(windows)]
        let status = Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .status()?;

        #[cfg(all(unix, not(target_os = "macos")))]
        let status = Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .status()?;

        #[cfg(not(any(unix, windows)))]
        return Err(crate::error::PlatformError::Unsupported(
            "reveal in file manager",
        ));

        if status.success() {
            Ok(())
        } else {
            Err(PlatformError::Unavailable(
                "file manager exited unsuccessfully".to_owned(),
            ))
        }
    }

    fn open(&mut self, path: &Path) -> PlatformResult<()> {
        #[cfg(target_os = "macos")]
        {
            let status = Command::new("open").arg(path).status()?;
            open_status(status)
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let status = Command::new("xdg-open").arg(path).status()?;
            open_status(status)
        }

        #[cfg(windows)]
        {
            shell_execute(path)
        }

        #[cfg(not(any(unix, windows)))]
        {
            Err(crate::error::PlatformError::Unsupported(
                "open with default application",
            ))
        }
    }

    fn backend_name(&self) -> &'static str {
        "command"
    }
}

#[cfg(unix)]
fn open_status(status: std::process::ExitStatus) -> PlatformResult<()> {
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::Unavailable(
            "default application exited unsuccessfully".to_owned(),
        ))
    }
}

#[cfg(windows)]
fn shell_execute(path: &Path) -> PlatformResult<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let operation: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(PlatformError::Unavailable(format!(
            "ShellExecuteW failed with code {result}"
        )))
    }
}

#[cfg(target_os = "macos")]
fn escape_applescript(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_dialog_records_actions() {
        let mut dialog = InMemoryFileDialog {
            folder: Some(PathBuf::from("/tmp")),
            file: Some(PathBuf::from("/tmp/a.txt")),
            ..InMemoryFileDialog::default()
        };
        assert_eq!(
            dialog.pick_folder("folder").unwrap(),
            Some(PathBuf::from("/tmp"))
        );
        assert_eq!(
            dialog.pick_file("file", &[]).unwrap(),
            Some(PathBuf::from("/tmp/a.txt"))
        );
        dialog.reveal(Path::new("/tmp/a.txt")).unwrap();
        dialog.open(Path::new("/tmp/a.txt")).unwrap();
        assert_eq!(dialog.revealed.len(), 1);
        assert_eq!(dialog.opened.len(), 1);
    }
}
