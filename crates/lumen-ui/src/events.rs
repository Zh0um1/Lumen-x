//! Keyboard, pointer, and IME events reduced to typed effects.

use crate::view_model::FocusTarget;
use lumen_app::{ActionContext, ActionDispatcher, AppCommand, AppState, KeyChord, PanelMode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEvent {
    Key(KeyChord),
    Text(String),
    Backspace,
    PointerSelect(usize),
    PointerActivate(usize),
    Escape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEffect {
    Command(AppCommand),
    AppendQuery(String),
    DeleteBackward,
    SetSelection(usize),
    None,
}

pub fn action_context(state: &AppState) -> ActionContext {
    ActionContext {
        mode: state.mode,
        has_selection: state.selected_hit().is_some(),
        preview_open: state.preview.is_some(),
        overlay: state.active_overlay().cloned(),
        clipboard_enabled: state.settings.clipboard_enabled,
        index_writable: !state.indexing.running,
        search_pending: state.search.is_pending(),
    }
}

pub fn handle(event: &UiEvent, state: &AppState, dispatcher: &ActionDispatcher) -> UiEffect {
    let context = action_context(state);
    match event {
        UiEvent::Key(chord) => dispatcher
            .dispatch_chord(chord, &context)
            .map(UiEffect::Command)
            .unwrap_or(UiEffect::None),
        UiEvent::Escape => {
            let chord = KeyChord::parse("escape").expect("escape is a valid chord");
            dispatcher
                .dispatch_chord(&chord, &context)
                .map(UiEffect::Command)
                .unwrap_or(UiEffect::None)
        }
        UiEvent::Text(text) => {
            if context.overlay.is_some()
                || state.mode != PanelMode::Search
                || text.chars().any(char::is_control)
            {
                UiEffect::None
            } else {
                UiEffect::AppendQuery(text.clone())
            }
        }
        UiEvent::Backspace => {
            if context.overlay.is_some() || state.mode != PanelMode::Search {
                UiEffect::None
            } else {
                UiEffect::DeleteBackward
            }
        }
        UiEvent::PointerSelect(index) => UiEffect::SetSelection(*index),
        UiEvent::PointerActivate(index) => {
            if context.overlay.is_some() || *index >= state.hits().len() {
                UiEffect::None
            } else {
                UiEffect::SetSelection(*index)
            }
        }
    }
}

/// Apply text-editing effects to the controller request without committing a
/// search; the caller decides when to start a generation.
pub fn apply_edit(state: &mut AppState, effect: &UiEffect) {
    let mut query = state.search.request().query.clone();
    match effect {
        UiEffect::AppendQuery(text) => query.push_str(text),
        UiEffect::DeleteBackward => {
            query.pop();
        }
        _ => return,
    }
    let mut request = state.search.request().clone();
    request.query = query;
    state.search.set_request(request);
}

pub fn focus_for(state: &AppState) -> FocusTarget {
    if state.active_overlay().is_some() {
        FocusTarget::Overlay
    } else {
        match state.mode {
            PanelMode::Preview => FocusTarget::Preview,
            PanelMode::Search => FocusTarget::SearchInput,
            _ => FocusTarget::Results,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_app::{AppSettings, I18n};

    #[test]
    fn navigation_keys_become_commands() {
        let state = AppState::new(AppSettings::default(), I18n::default_english());
        let dispatcher = ActionDispatcher::default();
        let effect = handle(
            &UiEvent::Key(KeyChord::parse("escape").unwrap()),
            &state,
            &dispatcher,
        );
        assert_eq!(effect, UiEffect::Command(AppCommand::HideLauncher));
    }

    #[test]
    fn typing_is_blocked_while_an_overlay_has_focus() {
        let mut state = AppState::new(AppSettings::default(), I18n::default_english());
        let dispatcher = ActionDispatcher::default();
        assert_eq!(
            handle(&UiEvent::Text("a".into()), &state, &dispatcher),
            UiEffect::AppendQuery("a".into())
        );
        state.push_overlay(lumen_app::PanelOverlay::Error {
            message: "x".into(),
            recoverable: true,
        });
        assert_eq!(
            handle(&UiEvent::Text("b".into()), &state, &dispatcher),
            UiEffect::None
        );
    }

    #[test]
    fn escape_closes_the_top_overlay_first() {
        let mut state = AppState::new(AppSettings::default(), I18n::default_english());
        state.push_overlay(lumen_app::PanelOverlay::FileDialog {
            title: "choose".into(),
            path: None,
        });
        let dispatcher = ActionDispatcher::default();
        assert_eq!(
            handle(&UiEvent::Escape, &state, &dispatcher),
            UiEffect::Command(AppCommand::CloseOverlay)
        );
    }
}
