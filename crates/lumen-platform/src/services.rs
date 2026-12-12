use crate::clipboard::{CommandClipboard, InMemoryClipboard};
use crate::error::{PlatformError, PlatformResult};
use crate::filedialog::{CommandFileDialog, InMemoryFileDialog};
use crate::hotkey::{InMemoryHotkey, NativeHotkey};
use crate::http::LoopbackHttp;
use crate::secret::{CommandSecretStore, InMemorySecretStore};
use crate::traits::*;
use crate::window::{HeadlessWindowManagement, UnsupportedWindowManagement};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PlatformSummary {
    pub hotkey: &'static str,
    pub clipboard: &'static str,
    pub file_dialog: &'static str,
    pub http: &'static str,
    pub secrets: &'static str,
    pub windows: &'static str,
}

pub struct PlatformServices {
    pub hotkey: Box<dyn HotkeyService>,
    pub tray: Box<dyn TrayService>,
    pub clipboard: Box<dyn ClipboardService>,
    pub selection: Box<dyn SelectionService>,
    pub file_dialog: Box<dyn FileDialogService>,
    pub quick_switch: Box<dyn QuickSwitchService>,
    pub window: Box<dyn WindowManagementService>,
    pub http: Box<dyn HttpService>,
    pub secrets: Box<dyn SecretStore>,
    pub updater: Box<dyn UpdaterService>,
}

impl PlatformServices {
    pub fn headless() -> Self {
        Self {
            hotkey: Box::new(InMemoryHotkey::default()),
            tray: Box::new(UnsupportedTray),
            clipboard: Box::new(InMemoryClipboard::default()),
            selection: Box::new(UnsupportedSelection),
            file_dialog: Box::new(InMemoryFileDialog::default()),
            quick_switch: Box::new(UnsupportedQuickSwitch),
            window: Box::new(HeadlessWindowManagement::with_default_monitor()),
            http: Box::new(LoopbackHttp::new()),
            secrets: Box::new(InMemorySecretStore::default()),
            updater: Box::new(UnsupportedUpdater),
        }
    }

    pub fn native() -> Self {
        Self {
            hotkey: Box::new(NativeHotkey::new()),
            tray: Box::new(UnsupportedTray),
            clipboard: Box::new(CommandClipboard::new()),
            selection: Box::new(UnsupportedSelection),
            file_dialog: Box::new(CommandFileDialog::new()),
            quick_switch: Box::new(UnsupportedQuickSwitch),
            window: Box::new(UnsupportedWindowManagement),
            http: Box::new(LoopbackHttp::new()),
            secrets: Box::new(CommandSecretStore::new()),
            updater: Box::new(UnsupportedUpdater),
        }
    }

    pub fn summary(&self) -> PlatformSummary {
        PlatformSummary {
            hotkey: self.hotkey.backend_name(),
            clipboard: self.clipboard.backend_name(),
            file_dialog: self.file_dialog.backend_name(),
            http: self.http.backend_name(),
            secrets: self.secrets.backend_name(),
            windows: self.window.backend_name(),
        }
    }

    pub fn activate_hotkey(&mut self) -> bool {
        self.hotkey.poll_activation()
    }
}

pub struct UnsupportedTray;

impl TrayService for UnsupportedTray {
    fn install(&mut self, _menu: &TrayMenu) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("system tray"))
    }

    fn update(&mut self, _menu: &TrayMenu) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("system tray"))
    }

    fn remove(&mut self) -> PlatformResult<()> {
        Ok(())
    }
}

pub struct UnsupportedSelection;

impl SelectionService for UnsupportedSelection {
    fn selected_text(&mut self) -> PlatformResult<Option<String>> {
        Err(PlatformError::Unsupported("foreground selection"))
    }
}

pub struct UnsupportedQuickSwitch;

impl QuickSwitchService for UnsupportedQuickSwitch {
    fn folders(&mut self) -> PlatformResult<Vec<PathBuf>> {
        Err(PlatformError::Unsupported(
            "quick switch folder enumeration",
        ))
    }
}

pub struct UnsupportedUpdater;

impl UpdaterService for UnsupportedUpdater {
    fn check(&mut self, _channel: &str) -> PlatformResult<Option<UpdateCheck>> {
        Err(PlatformError::Unsupported("signed update checks"))
    }

    fn install(&mut self, _update: &UpdateCheck) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("signed update installation"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_services_are_usable_without_a_desktop() {
        let mut services = PlatformServices::headless();
        services.clipboard.write_text("hello").unwrap();
        assert_eq!(
            services.clipboard.read_text().unwrap().as_deref(),
            Some("hello")
        );
        services.hotkey.register("alt+space").unwrap();
        services
            .window
            .show_launcher(crate::window::WindowPlacement::Centered)
            .unwrap();
        services.window.focus_launcher().unwrap();
        let summary = services.summary();
        assert_eq!(summary.hotkey, "in-memory");
        assert_eq!(summary.clipboard, "in-memory");
        assert_eq!(summary.file_dialog, "in-memory");
        assert_eq!(summary.http, "loopback");
        assert_eq!(summary.secrets, "in-memory");
        assert_eq!(summary.windows, "headless");
    }

    #[test]
    fn unsupported_services_report_the_feature() {
        let mut tray = UnsupportedTray;
        assert!(matches!(
            tray.install(&TrayMenu {
                title: "Lumen".into(),
                items: Vec::new()
            }),
            Err(PlatformError::Unsupported("system tray"))
        ));
    }
}
