//! State-to-view mapping. GPUI renderers consume this tree without owning state.

use crate::design::{DesignTokens, TOKENS, Theme};
use lumen_app::{AppState, PanelMode, PanelOverlay, PreviewContent};
use lumen_core::{Hit, HitKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Launcher,
    Preview,
    Settings,
    Onboarding,
    Agent,
    QuickSwitch,
    Translation,
    ClipboardHistory,
}

impl WindowKind {
    pub fn for_mode(mode: PanelMode) -> Self {
        match mode {
            PanelMode::Search => Self::Launcher,
            PanelMode::Preview => Self::Preview,
            PanelMode::Settings => Self::Settings,
            PanelMode::Onboarding => Self::Onboarding,
            PanelMode::Agent => Self::Agent,
            PanelMode::QuickSwitch => Self::QuickSwitch,
            PanelMode::Translation => Self::Translation,
            PanelMode::ClipboardHistory => Self::ClipboardHistory,
        }
    }

    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::Launcher | Self::QuickSwitch => (720, 480),
            Self::Preview => (980, 680),
            Self::Settings => (860, 640),
            Self::Onboarding => (780, 560),
            Self::Agent => (900, 700),
            Self::Translation | Self::ClipboardHistory => (760, 520),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    Overlay,
    SearchInput,
    Results,
    Preview,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchBarModel {
    pub placeholder: String,
    pub query: String,
    pub focused: bool,
    pub pending: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResultRowModel {
    pub id: u64,
    pub title: String,
    pub subtitle: Option<String>,
    pub snippet: Option<String>,
    pub kind: HitKind,
    pub selected: bool,
    pub cloud_placeholder: bool,
    pub matched_by: String,
    pub accessibility_label: String,
}

impl ResultRowModel {
    fn from_hit(hit: &Hit, selected: bool) -> Self {
        let accessibility_label = match hit.subtitle.as_deref() {
            Some(subtitle) => format!("{} — {subtitle}", hit.display),
            None => hit.display.clone(),
        };
        Self {
            id: hit.id,
            title: hit.display.clone(),
            subtitle: hit.subtitle.clone(),
            snippet: hit.snippet.clone(),
            kind: hit.kind,
            selected,
            cloud_placeholder: !hit.passive_preview_allowed(),
            matched_by: hit.matched_by.clone(),
            accessibility_label,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewPaneModel {
    pub kind: &'static str,
    pub title: String,
    pub body: String,
    pub isolated_webview: bool,
    pub cloud_placeholder: bool,
}

impl PreviewPaneModel {
    fn from_content(title: impl Into<String>, content: &PreviewContent) -> Self {
        let title = title.into();
        let (body, cloud_placeholder) = match content {
            PreviewContent::Markdown { text } => (text.clone(), false),
            PreviewContent::Code { language, text } => (format!("{language}\n\n{text}"), false),
            PreviewContent::Table { headers, rows } => (
                format!("{} columns · {} rows", headers.len(), rows.len()),
                false,
            ),
            PreviewContent::Image { path } => (path.display().to_string(), false),
            PreviewContent::Text { text } => (text.clone(), false),
            PreviewContent::Pdf { path, page } => {
                (format!("{} · page {page}", path.display()), false)
            }
            PreviewContent::Office { path } => (path.display().to_string(), false),
            PreviewContent::Html { html } => (html.clone(), false),
            PreviewContent::CloudPlaceholder { name, provider } => {
                (format!("{name} · {provider}"), true)
            }
            PreviewContent::Unsupported { reason } => (reason.clone(), false),
        };
        Self {
            kind: content.kind(),
            title,
            body,
            isolated_webview: matches!(
                content,
                PreviewContent::Pdf { .. }
                    | PreviewContent::Office { .. }
                    | PreviewContent::Html { .. }
            ),
            cloud_placeholder,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlayModel {
    pub kind: &'static str,
    pub title: String,
    pub message: String,
    pub actions: Vec<String>,
}

impl OverlayModel {
    fn from_overlay(overlay: &PanelOverlay) -> Self {
        match overlay {
            PanelOverlay::Permission { service, message } => Self {
                kind: "permission",
                title: service.clone(),
                message: message.clone(),
                actions: vec!["open_settings".into(), "dismiss".into()],
            },
            PanelOverlay::FileDialog { title, path } => Self {
                kind: "file_dialog",
                title: title.clone(),
                message: path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
                actions: vec!["cancel".into(), "choose".into()],
            },
            PanelOverlay::Update { version, notes } => Self {
                kind: "update",
                title: version.clone(),
                message: notes.clone(),
                actions: vec!["later".into(), "install".into()],
            },
            PanelOverlay::Error {
                message,
                recoverable,
            } => Self {
                kind: "error",
                title: "Error".into(),
                message: message.clone(),
                actions: if *recoverable {
                    vec!["retry".into(), "dismiss".into()]
                } else {
                    vec!["dismiss".into()]
                },
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusModel {
    pub text: String,
    pub busy: bool,
    pub error: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyStateModel {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LauncherViewModel {
    pub window: WindowKind,
    pub width: u32,
    pub height: u32,
    pub focus: FocusTarget,
    pub search: SearchBarModel,
    pub rows: Vec<ResultRowModel>,
    pub preview: Option<PreviewPaneModel>,
    pub overlay: Option<OverlayModel>,
    pub status: Option<StatusModel>,
    pub empty: Option<EmptyStateModel>,
    pub theme: Theme,
    pub tokens: DesignTokens,
    pub reduce_motion: bool,
}

impl LauncherViewModel {
    pub fn from_state(state: &AppState, system_is_dark: bool) -> Self {
        let window = WindowKind::for_mode(state.mode);
        let (width, height) = window.size();
        let overlay = state.active_overlay().map(OverlayModel::from_overlay);
        let focus = if overlay.is_some() {
            FocusTarget::Overlay
        } else {
            match state.mode {
                PanelMode::Preview => FocusTarget::Preview,
                PanelMode::Search => FocusTarget::SearchInput,
                _ => FocusTarget::Results,
            }
        };
        let rows = state
            .hits()
            .iter()
            .enumerate()
            .map(|(index, hit)| ResultRowModel::from_hit(hit, state.selected_index == Some(index)))
            .collect::<Vec<_>>();
        let query = state.search.request().query.clone();
        let preview = state
            .preview
            .as_ref()
            .map(|preview| PreviewPaneModel::from_content(window_title(state), preview));
        let status = if state.indexing.running {
            Some(StatusModel {
                text: state
                    .indexing
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("Indexed {} files", state.indexing.indexed)),
                busy: true,
                error: false,
            })
        } else if state.search.is_pending() {
            Some(StatusModel {
                text: state.t("search.placeholder").to_owned(),
                busy: true,
                error: false,
            })
        } else {
            None
        };
        let empty = (rows.is_empty()
            && query.trim().is_empty()
            && overlay.is_none()
            && state.mode == PanelMode::Search)
            .then(|| EmptyStateModel {
                title: state.t("search.recent_section").to_owned(),
                body: state.t("search.placeholder").to_owned(),
            });
        Self {
            window,
            width,
            height,
            focus,
            search: SearchBarModel {
                placeholder: state.t("search.placeholder").to_owned(),
                query,
                focused: focus == FocusTarget::SearchInput,
                pending: state.search.is_pending(),
            },
            rows,
            preview,
            overlay,
            status,
            empty,
            theme: crate::design::resolve_theme(state.theme, system_is_dark),
            tokens: TOKENS,
            reduce_motion: state.settings.reduce_motion,
        }
    }

    pub fn selected_row(&self) -> Option<&ResultRowModel> {
        self.rows.iter().find(|row| row.selected)
    }
}

fn window_title(state: &AppState) -> String {
    state
        .selected_hit()
        .map(|hit| hit.display.clone())
        .unwrap_or_else(|| state.t("search.placeholder").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_app::{AppSettings, I18n};
    use lumen_core::{Availability, SearchRequest};

    fn state_with_hits() -> AppState {
        let mut state = AppState::new(AppSettings::default(), I18n::default_english());
        let ticket = state.search.begin(SearchRequest::new("lumen"));
        state.search.accept(
            ticket,
            Ok(vec![Hit {
                id: 1,
                path: Some("/tmp/lumen.md".into()),
                display: "lumen.md".into(),
                subtitle: Some("/tmp/lumen.md".into()),
                kind: HitKind::File,
                score: 1.0,
                matched_by: "name".into(),
                snippet: Some("notes".into()),
                pdf_page: None,
                availability: Availability::Verified,
            }]),
        );
        state.select_first();
        state
    }

    #[test]
    fn search_view_maps_rows_and_focus() {
        let state = state_with_hits();
        let view = LauncherViewModel::from_state(&state, false);
        assert_eq!(view.window, WindowKind::Launcher);
        assert_eq!(view.focus, FocusTarget::SearchInput);
        assert_eq!(view.rows.len(), 1);
        assert!(view.rows[0].selected);
        assert_eq!(view.search.query, "lumen");
    }

    #[test]
    fn overlay_receives_focus_over_every_panel() {
        let mut state = state_with_hits();
        state.push_overlay(PanelOverlay::Error {
            message: "failed".into(),
            recoverable: true,
        });
        let view = LauncherViewModel::from_state(&state, false);
        assert_eq!(view.focus, FocusTarget::Overlay);
        assert_eq!(view.overlay.as_ref().unwrap().kind, "error");
    }

    #[test]
    fn pdf_office_and_html_require_an_isolated_webview() {
        for content in [
            PreviewContent::Pdf {
                path: "/a.pdf".into(),
                page: 3,
            },
            PreviewContent::Office {
                path: "/a.docx".into(),
            },
            PreviewContent::Html {
                html: "<p>x</p>".into(),
            },
        ] {
            let pane = PreviewPaneModel::from_content("doc", &content);
            assert!(pane.isolated_webview, "{}", content.kind());
        }
        let pane = PreviewPaneModel::from_content(
            "cloud",
            &PreviewContent::CloudPlaceholder {
                name: "a.pdf".into(),
                provider: "iCloud".into(),
            },
        );
        assert!(pane.cloud_placeholder);
        assert!(!pane.isolated_webview);
    }

    #[test]
    fn empty_query_gets_an_empty_state_only_without_a_result() {
        let state = AppState::default();
        let view = LauncherViewModel::from_state(&state, true);
        assert!(view.empty.is_some());
        assert_eq!(view.theme, crate::design::DARK);
    }
}
