//! Unified command registry for keyboard, mouse, menu, tray, and quick switch.

use crate::state::{PanelMode, PanelOverlay};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub modifiers: Modifiers,
    pub key: String,
}

impl KeyChord {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for part in raw
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.ctrl = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                "shift" => modifiers.shift = true,
                "cmd" | "command" | "meta" | "super" | "win" => modifiers.cmd = true,
                other => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(normalize_key(other)?);
                }
            }
        }
        Some(Self {
            modifiers,
            key: key?,
        })
    }

    pub fn normalized(&self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.ctrl {
            parts.push("ctrl");
        }
        if self.modifiers.alt {
            parts.push("alt");
        }
        if self.modifiers.shift {
            parts.push("shift");
        }
        if self.modifiers.cmd {
            parts.push("cmd");
        }
        parts.push(&self.key);
        parts.join("+")
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.normalized())
    }
}

fn normalize_key(raw: &str) -> Option<String> {
    let key = match raw {
        " " | "spacebar" => "space",
        "esc" => "escape",
        "return" => "enter",
        "arrowup" | "up" => "up",
        "arrowdown" | "down" => "down",
        "pageup" => "pageup",
        "pagedown" => "pagedown",
        other if other.chars().count() == 1 => return Some(other.to_owned()),
        other => other,
    };
    Some(key.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requirement {
    Selection,
    PreviewOpen,
    NoOverlay,
    Overlay,
    SearchMode,
    ClipboardEnabled,
    IndexWritable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionContext {
    pub mode: PanelMode,
    pub has_selection: bool,
    pub preview_open: bool,
    pub overlay: Option<PanelOverlay>,
    pub clipboard_enabled: bool,
    pub index_writable: bool,
    pub search_pending: bool,
}

impl ActionContext {
    pub fn with_overlay(mut self, overlay: PanelOverlay) -> Self {
        self.overlay = Some(overlay);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppCommand {
    ToggleLauncher,
    HideLauncher,
    FocusSearch,
    MoveSelectionUp,
    MoveSelectionDown,
    MoveSelectionPageUp,
    MoveSelectionPageDown,
    OpenSelected,
    RevealSelected,
    CopySelectedPath,
    CopySelectedText,
    TogglePreview,
    OpenPreviewWindow,
    OpenSettings,
    CloseOverlay,
    QuickSwitch,
    Translate,
    ClipboardHistory,
    OpenAgent,
    Reindex,
    CheckUpdates,
    Quit,
}

impl AppCommand {
    pub const fn id(self) -> &'static str {
        match self {
            Self::ToggleLauncher => "launcher.toggle",
            Self::HideLauncher => "launcher.hide",
            Self::FocusSearch => "search.focus",
            Self::MoveSelectionUp => "selection.up",
            Self::MoveSelectionDown => "selection.down",
            Self::MoveSelectionPageUp => "selection.page_up",
            Self::MoveSelectionPageDown => "selection.page_down",
            Self::OpenSelected => "result.open",
            Self::RevealSelected => "result.reveal",
            Self::CopySelectedPath => "result.copy_path",
            Self::CopySelectedText => "result.copy_text",
            Self::TogglePreview => "preview.toggle",
            Self::OpenPreviewWindow => "preview.window",
            Self::OpenSettings => "settings.open",
            Self::CloseOverlay => "overlay.close",
            Self::QuickSwitch => "quick_switch.open",
            Self::Translate => "translate.open",
            Self::ClipboardHistory => "clipboard.history",
            Self::OpenAgent => "agent.open",
            Self::Reindex => "index.reindex",
            Self::CheckUpdates => "update.check",
            Self::Quit => "app.quit",
        }
    }

    pub const fn i18n_key(self) -> Option<&'static str> {
        match self {
            Self::ToggleLauncher => Some("tray.show"),
            Self::HideLauncher => Some("common.close"),
            Self::FocusSearch => Some("search.placeholder"),
            Self::MoveSelectionUp
            | Self::MoveSelectionDown
            | Self::MoveSelectionPageUp
            | Self::MoveSelectionPageDown => None,
            Self::OpenSelected => Some("common.open"),
            Self::RevealSelected => Some("common.open"),
            Self::CopySelectedPath | Self::CopySelectedText => Some("common.copy"),
            Self::TogglePreview | Self::OpenPreviewWindow => None,
            Self::OpenSettings => Some("tray.settings"),
            Self::CloseOverlay => Some("common.close"),
            Self::QuickSwitch => Some("search.placeholder"),
            Self::Translate => Some("tray.translate"),
            Self::ClipboardHistory => Some("clipboard.clipboard_history_7e969d"),
            Self::OpenAgent => Some("agent.command_title"),
            Self::Reindex => Some("tray.reindex"),
            Self::CheckUpdates => Some("tray.check_updates"),
            Self::Quit => Some("tray.quit"),
        }
    }

    pub const fn requirements(self) -> &'static [Requirement] {
        match self {
            Self::ToggleLauncher | Self::OpenSettings | Self::Quit => &[],
            Self::HideLauncher => &[Requirement::NoOverlay],
            Self::FocusSearch => &[Requirement::NoOverlay],
            Self::MoveSelectionUp
            | Self::MoveSelectionDown
            | Self::MoveSelectionPageUp
            | Self::MoveSelectionPageDown => &[Requirement::Selection, Requirement::NoOverlay],
            Self::OpenSelected
            | Self::RevealSelected
            | Self::CopySelectedPath
            | Self::CopySelectedText => &[Requirement::Selection, Requirement::NoOverlay],
            Self::TogglePreview => &[
                Requirement::Selection,
                Requirement::NoOverlay,
                Requirement::SearchMode,
            ],
            Self::OpenPreviewWindow => &[Requirement::PreviewOpen, Requirement::NoOverlay],
            Self::CloseOverlay => &[Requirement::Overlay],
            Self::QuickSwitch | Self::Translate => {
                &[Requirement::SearchMode, Requirement::NoOverlay]
            }
            Self::ClipboardHistory => &[Requirement::ClipboardEnabled, Requirement::NoOverlay],
            Self::OpenAgent => &[Requirement::NoOverlay],
            Self::Reindex | Self::CheckUpdates => {
                &[Requirement::NoOverlay, Requirement::IndexWritable]
            }
        }
    }

    pub fn is_available(self, context: &ActionContext) -> bool {
        self.requirements()
            .iter()
            .all(|requirement| match requirement {
                Requirement::Selection => context.has_selection,
                Requirement::PreviewOpen => context.preview_open,
                Requirement::NoOverlay => context.overlay.is_none(),
                Requirement::Overlay => context.overlay.is_some(),
                Requirement::SearchMode => context.mode == PanelMode::Search,
                Requirement::ClipboardEnabled => context.clipboard_enabled,
                Requirement::IndexWritable => context.index_writable,
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub command: AppCommand,
    pub shortcut: Option<&'static str>,
    pub i18n_key: Option<&'static str>,
}

impl CommandSpec {
    pub fn chord(&self) -> Option<KeyChord> {
        self.shortcut.and_then(KeyChord::parse)
    }
}

pub const DEFAULT_COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        command: AppCommand::ToggleLauncher,
        shortcut: Some("alt+space"),
        i18n_key: Some("tray.show"),
    },
    CommandSpec {
        command: AppCommand::HideLauncher,
        shortcut: Some("escape"),
        i18n_key: Some("common.close"),
    },
    CommandSpec {
        command: AppCommand::FocusSearch,
        shortcut: Some("cmd+f"),
        i18n_key: Some("search.placeholder"),
    },
    CommandSpec {
        command: AppCommand::MoveSelectionUp,
        shortcut: Some("up"),
        i18n_key: None,
    },
    CommandSpec {
        command: AppCommand::MoveSelectionDown,
        shortcut: Some("down"),
        i18n_key: None,
    },
    CommandSpec {
        command: AppCommand::MoveSelectionPageUp,
        shortcut: Some("pageup"),
        i18n_key: None,
    },
    CommandSpec {
        command: AppCommand::MoveSelectionPageDown,
        shortcut: Some("pagedown"),
        i18n_key: None,
    },
    CommandSpec {
        command: AppCommand::OpenSelected,
        shortcut: Some("enter"),
        i18n_key: Some("common.open"),
    },
    CommandSpec {
        command: AppCommand::RevealSelected,
        shortcut: Some("cmd+enter"),
        i18n_key: Some("common.open"),
    },
    CommandSpec {
        command: AppCommand::CopySelectedPath,
        shortcut: Some("cmd+shift+c"),
        i18n_key: Some("common.copy"),
    },
    CommandSpec {
        command: AppCommand::CopySelectedText,
        shortcut: Some("cmd+c"),
        i18n_key: Some("common.copy"),
    },
    CommandSpec {
        command: AppCommand::TogglePreview,
        shortcut: Some("space"),
        i18n_key: None,
    },
    CommandSpec {
        command: AppCommand::OpenPreviewWindow,
        shortcut: Some("cmd+shift+space"),
        i18n_key: None,
    },
    CommandSpec {
        command: AppCommand::OpenSettings,
        shortcut: Some("cmd+comma"),
        i18n_key: Some("tray.settings"),
    },
    CommandSpec {
        command: AppCommand::CloseOverlay,
        shortcut: Some("escape"),
        i18n_key: Some("common.close"),
    },
    CommandSpec {
        command: AppCommand::QuickSwitch,
        shortcut: Some("cmd+shift+o"),
        i18n_key: Some("search.placeholder"),
    },
    CommandSpec {
        command: AppCommand::Translate,
        shortcut: Some("cmd+shift+t"),
        i18n_key: Some("tray.translate"),
    },
    CommandSpec {
        command: AppCommand::ClipboardHistory,
        shortcut: Some("cmd+shift+v"),
        i18n_key: Some("clipboard.clipboard_history_7e969d"),
    },
    CommandSpec {
        command: AppCommand::OpenAgent,
        shortcut: Some("cmd+shift+a"),
        i18n_key: Some("agent.command_title"),
    },
    CommandSpec {
        command: AppCommand::Reindex,
        shortcut: Some("cmd+shift+r"),
        i18n_key: Some("tray.reindex"),
    },
    CommandSpec {
        command: AppCommand::CheckUpdates,
        shortcut: None,
        i18n_key: Some("tray.check_updates"),
    },
    CommandSpec {
        command: AppCommand::Quit,
        shortcut: Some("cmd+q"),
        i18n_key: Some("tray.quit"),
    },
];

#[derive(Debug, PartialEq, Eq)]
pub enum DispatchError {
    Unavailable(AppCommand),
    UnknownCommand(AppCommand),
}

impl fmt::Display for DispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(command) => {
                write!(f, "command {} is not available here", command.id())
            }
            Self::UnknownCommand(command) => write!(f, "unknown command {}", command.id()),
        }
    }
}

impl std::error::Error for DispatchError {}

#[derive(Clone, Debug)]
pub struct ActionDispatcher {
    specs: Vec<CommandSpec>,
}

impl Default for ActionDispatcher {
    fn default() -> Self {
        Self::new(DEFAULT_COMMANDS.to_vec())
    }
}

impl ActionDispatcher {
    pub fn new(specs: Vec<CommandSpec>) -> Self {
        Self { specs }
    }

    pub fn specs(&self) -> &[CommandSpec] {
        &self.specs
    }

    pub fn spec(&self, command: AppCommand) -> Option<&CommandSpec> {
        self.specs.iter().find(|spec| spec.command == command)
    }

    pub fn dispatch_chord(&self, chord: &KeyChord, context: &ActionContext) -> Option<AppCommand> {
        self.specs
            .iter()
            .filter(|spec| spec.command.is_available(context))
            .find(|spec| spec.chord().as_ref() == Some(chord))
            .map(|spec| spec.command)
    }

    pub fn dispatch(
        &self,
        command: AppCommand,
        context: &ActionContext,
    ) -> Result<AppCommand, DispatchError> {
        if self.spec(command).is_none() {
            return Err(DispatchError::UnknownCommand(command));
        }
        if !command.is_available(context) {
            return Err(DispatchError::Unavailable(command));
        }
        Ok(command)
    }

    /// Detects duplicate command ids or shortcuts that would be ambiguous for
    /// the same context.
    pub fn conflicts(&self) -> Vec<String> {
        let mut conflicts = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        for spec in &self.specs {
            if !ids.insert(spec.command.id()) {
                conflicts.push(format!("duplicate command id {}", spec.command.id()));
            }
        }
        for (index, left) in self.specs.iter().enumerate() {
            for right in &self.specs[index + 1..] {
                if left.shortcut.is_some()
                    && left.shortcut == right.shortcut
                    && requirements_overlap(left.command, right.command)
                {
                    conflicts.push(format!(
                        "{} and {} both bind {}",
                        left.command.id(),
                        right.command.id(),
                        left.shortcut.unwrap_or_default()
                    ));
                }
            }
        }
        conflicts
    }
}

fn requirements_overlap(left: AppCommand, right: AppCommand) -> bool {
    let left = left.requirements();
    let right = right.requirements();
    let exclusive = |requirements: &[Requirement], requirement: Requirement| {
        requirements.contains(&requirement)
    };
    // Escape is deliberately context-sensitive: close overlays when one is open,
    // otherwise hide the launcher.
    exclusive(left, Requirement::Overlay) == exclusive(right, Requirement::Overlay)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::I18n;

    fn selection_context() -> ActionContext {
        ActionContext {
            mode: PanelMode::Search,
            has_selection: true,
            index_writable: true,
            ..ActionContext::default()
        }
    }

    #[test]
    fn default_registry_has_no_ambiguous_shortcuts() {
        assert_eq!(
            ActionDispatcher::default().conflicts(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn every_menu_label_exists_in_the_shipped_catalogues() {
        let i18n = I18n::default_english();
        for spec in DEFAULT_COMMANDS {
            if let Some(key) = spec.i18n_key {
                assert!(i18n.has_key(key), "missing i18n key {key}");
            }
        }
    }

    #[test]
    fn escape_is_context_sensitive_between_overlay_and_launcher() {
        let dispatcher = ActionDispatcher::default();
        let escape = KeyChord::parse("escape").unwrap();
        let context = selection_context();
        assert_eq!(
            dispatcher.dispatch_chord(&escape, &context),
            Some(AppCommand::HideLauncher)
        );
        let context = context.with_overlay(PanelOverlay::Error {
            message: "boom".into(),
            recoverable: true,
        });
        assert_eq!(
            dispatcher.dispatch_chord(&escape, &context),
            Some(AppCommand::CloseOverlay)
        );
    }

    #[test]
    fn selection_commands_are_unavailable_without_a_hit() {
        let dispatcher = ActionDispatcher::default();
        let enter = KeyChord::parse("enter").unwrap();
        assert_eq!(
            dispatcher.dispatch_chord(&enter, &ActionContext::default()),
            None
        );
        assert_eq!(
            dispatcher.dispatch(AppCommand::OpenSelected, &ActionContext::default()),
            Err(DispatchError::Unavailable(AppCommand::OpenSelected))
        );
    }

    #[test]
    fn chord_parsing_is_modifier_order_independent() {
        let left = KeyChord::parse("shift+cmd+space").unwrap();
        let right = KeyChord::parse("cmd + shift + space").unwrap();
        assert_eq!(left, right);
        assert_eq!(left.normalized(), "shift+cmd+space");
    }

    #[test]
    fn clipboard_history_requires_the_enabled_setting() {
        let command = AppCommand::ClipboardHistory;
        assert!(!command.is_available(&selection_context()));
        let enabled = ActionContext {
            clipboard_enabled: true,
            ..selection_context()
        };
        assert!(command.is_available(&enabled));
    }
}
