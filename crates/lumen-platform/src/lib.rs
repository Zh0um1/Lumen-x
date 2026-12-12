//! Platform boundary for Lumen-x.
//!
//! Business code depends only on these traits. macOS AppKit/Carbon/AX and
//! Windows Win32/COM implementations stay in this crate, so no `cfg` branch
//! leaks into the app or UI layers.

pub mod clipboard;
pub mod error;
pub mod filedialog;
pub mod hotkey;
pub mod http;
pub mod secret;
pub mod services;
pub mod traits;
pub mod window;

pub use clipboard::{CommandClipboard, InMemoryClipboard};
pub use error::PlatformError;
pub use filedialog::{CommandFileDialog, InMemoryFileDialog};
pub use hotkey::{InMemoryHotkey, NativeHotkey, UnsupportedHotkey};
pub use http::LoopbackHttp;
pub use secret::{CommandSecretStore, InMemorySecretStore};
pub use services::{PlatformServices, PlatformSummary};
pub use traits::*;
pub use window::{
    HeadlessWindowManagement, UnsupportedWindowManagement, WindowPlacement, WindowRect,
};
