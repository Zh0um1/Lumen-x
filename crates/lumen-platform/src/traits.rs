use crate::error::PlatformResult;
use crate::window::WindowPlacement;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenu {
    pub title: String,
    pub items: Vec<TrayMenuItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    pub id: u32,
    pub work_area: WindowRect,
    pub scale: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateCheck {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub signature: Option<String>,
}

pub trait HotkeyService {
    fn register(&mut self, chord: &str) -> PlatformResult<()>;
    fn unregister(&mut self) -> PlatformResult<()>;
    fn registered(&self) -> Option<&str>;
    fn poll_activation(&mut self) -> bool;
    fn backend_name(&self) -> &'static str;
}

pub trait TrayService {
    fn install(&mut self, menu: &TrayMenu) -> PlatformResult<()>;
    fn update(&mut self, menu: &TrayMenu) -> PlatformResult<()>;
    fn remove(&mut self) -> PlatformResult<()>;
}

pub trait ClipboardService {
    fn read_text(&mut self) -> PlatformResult<Option<String>>;
    fn write_text(&mut self, text: &str) -> PlatformResult<()>;
    fn clear(&mut self) -> PlatformResult<()>;
    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

pub trait SelectionService {
    /// Reads the current foreground selection. Callers must treat this as
    /// explicit user intent and never invoke it from a passive preview.
    fn selected_text(&mut self) -> PlatformResult<Option<String>>;
}

pub trait FileDialogService {
    fn pick_folder(&mut self, title: &str) -> PlatformResult<Option<PathBuf>>;
    fn pick_file(&mut self, title: &str, filters: &[FileFilter])
    -> PlatformResult<Option<PathBuf>>;
    fn reveal(&mut self, path: &Path) -> PlatformResult<()>;
    fn open(&mut self, path: &Path) -> PlatformResult<()>;
    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

pub trait QuickSwitchService {
    fn folders(&mut self) -> PlatformResult<Vec<PathBuf>>;
}

pub trait WindowManagementService {
    fn show_launcher(&mut self, placement: WindowPlacement) -> PlatformResult<()>;
    fn hide_launcher(&mut self) -> PlatformResult<()>;
    fn focus_launcher(&mut self) -> PlatformResult<()>;
    fn set_non_activating(&mut self, non_activating: bool) -> PlatformResult<()>;
    fn monitors(&mut self) -> PlatformResult<Vec<MonitorInfo>>;
    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

pub trait HttpService {
    fn get(&mut self, url: &str) -> PlatformResult<HttpResponse>;
    fn post_json(&mut self, url: &str, body: &[u8]) -> PlatformResult<HttpResponse>;
    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

pub trait SecretStore {
    fn get(&mut self, key: &str) -> PlatformResult<Option<String>>;
    fn set(&mut self, key: &str, value: &str) -> PlatformResult<()>;
    fn delete(&mut self, key: &str) -> PlatformResult<()>;
    fn backend_name(&self) -> &'static str {
        "unsupported"
    }
}

pub trait UpdaterService {
    fn check(&mut self, channel: &str) -> PlatformResult<Option<UpdateCheck>>;
    fn install(&mut self, update: &UpdateCheck) -> PlatformResult<()>;
}
