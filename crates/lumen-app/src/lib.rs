//! UI-independent application layer for Lumen-x.
//!
//! This crate owns state, actions, settings, migration, and search generation
//! tracking. It deliberately has no GPUI dependency so the same behaviour can
//! be exercised headlessly in CI and reused by the macOS/Windows UI adapters.

pub mod actions;
pub mod i18n;
pub mod index;
pub mod instant;
mod json;
pub mod lock;
pub mod paths;
pub mod search;
pub mod settings;
pub mod state;

pub use actions::{
    ActionContext, ActionDispatcher, AppCommand, CommandSpec, DEFAULT_COMMANDS, DispatchError,
    KeyChord, Modifiers, Requirement,
};
pub use i18n::{I18n, I18nError, LOCALE_CODES, Locale};
pub use index::{IndexPreparation, IndexPrepareError, prepare_index};
pub use instant::instant_hits;
pub use lock::{IndexLock, LockError, LockInfo};
pub use paths::DataPaths;
pub use search::{AcceptOutcome, SearchController, SearchFailure, SearchPhase, SearchTicket};
pub use settings::{
    AiProviderConfig, AppSettings, AppSnippet, DefaultFileAction, LoadedSettings, MigrationReport,
    PinnedApp, QuickSwitchFolder, SettingsError, SettingsIssue, ThemeMode, UpdateChannel,
    load_or_migrate,
};
pub use state::{AppState, IndexingState, OverlayStack, PanelMode, PanelOverlay, PreviewContent};
