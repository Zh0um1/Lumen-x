//! Renderer boundary used by the GPUI adapter and headless smoke tests.

use crate::view_model::{FocusTarget, LauncherViewModel};

pub trait Renderer {
    type Output;
    fn render(&mut self, view: &LauncherViewModel) -> Self::Output;
}

#[derive(Clone, Debug, Default)]
pub struct HeadlessRenderer {
    pub last_snapshot: String,
}

impl Renderer for HeadlessRenderer {
    type Output = String;

    fn render(&mut self, view: &LauncherViewModel) -> String {
        let mut lines = Vec::new();
        lines.push(format!(
            "[{} {}x{} focus={:?}]",
            window_name(view),
            view.width,
            view.height,
            view.focus
        ));
        if let Some(overlay) = &view.overlay {
            lines.push(format!("overlay {}: {}", overlay.kind, overlay.title));
            lines.push(format!("  {}", overlay.message));
            lines.push(format!("  actions: {}", overlay.actions.join(", ")));
        } else {
            lines.push(format!(
                "search[{}]: {}{}",
                if view.search.focused { "*" } else { " " },
                view.search.query,
                if view.search.pending { " …" } else { "" }
            ));
            if let Some(empty) = &view.empty {
                lines.push(format!("empty: {} — {}", empty.title, empty.body));
            }
            for row in &view.rows {
                lines.push(format!(
                    "{} {:<14} {}{}",
                    if row.selected { ">" } else { " " },
                    kind_name(row.kind),
                    row.title,
                    if row.cloud_placeholder {
                        " [cloud]"
                    } else {
                        ""
                    }
                ));
                if let Some(snippet) = &row.snippet {
                    lines.push(format!("    {snippet}"));
                }
            }
            if let Some(preview) = &view.preview {
                lines.push(format!(
                    "preview {}: {}{}",
                    preview.kind,
                    preview.title,
                    if preview.isolated_webview {
                        " [isolated webview]"
                    } else {
                        ""
                    }
                ));
            }
        }
        if let Some(status) = &view.status {
            lines.push(format!(
                "status{}: {}",
                if status.busy { " (busy)" } else { "" },
                status.text
            ));
        }
        if view.focus == FocusTarget::Overlay {
            lines.push("focus: overlay".to_owned());
        }
        self.last_snapshot = lines.join("\n");
        self.last_snapshot.clone()
    }
}

fn window_name(view: &LauncherViewModel) -> &'static str {
    match view.window {
        crate::view_model::WindowKind::Launcher => "launcher",
        crate::view_model::WindowKind::Preview => "preview",
        crate::view_model::WindowKind::Settings => "settings",
        crate::view_model::WindowKind::Onboarding => "onboarding",
        crate::view_model::WindowKind::Agent => "agent",
        crate::view_model::WindowKind::QuickSwitch => "quick-switch",
        crate::view_model::WindowKind::Translation => "translation",
        crate::view_model::WindowKind::ClipboardHistory => "clipboard-history",
    }
}

fn kind_name(kind: lumen_core::HitKind) -> &'static str {
    use lumen_core::HitKind;
    match kind {
        HitKind::File => "file",
        HitKind::Folder => "folder",
        HitKind::Application => "app",
        HitKind::Command => "command",
        HitKind::Calculator => "calc",
        HitKind::Clipboard => "clipboard",
        HitKind::Snippet => "snippet",
        HitKind::Bookmark => "bookmark",
        HitKind::Quicklink => "quicklink",
        HitKind::Setting => "setting",
        HitKind::System => "system",
        HitKind::Web => "web",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_app::{AppSettings, I18n, PanelOverlay};

    #[test]
    fn headless_snapshot_contains_search_results_and_selection() {
        let mut state = lumen_app::AppState::new(AppSettings::default(), I18n::default_english());
        let ticket = state.search.begin(lumen_core::SearchRequest::new("lumen"));
        state.search.accept(
            ticket,
            Ok(vec![lumen_core::Hit {
                id: 1,
                path: Some("/tmp/lumen.md".into()),
                display: "lumen.md".into(),
                subtitle: None,
                kind: lumen_core::HitKind::File,
                score: 1.0,
                matched_by: "name".into(),
                snippet: None,
                pdf_page: None,
                availability: lumen_core::Availability::Verified,
            }]),
        );
        state.select_first();
        let view = LauncherViewModel::from_state(&state, false);
        let snapshot = HeadlessRenderer::default().render(&view);
        assert!(snapshot.contains("search[*]: lumen"));
        assert!(snapshot.contains("> file"));
    }

    #[test]
    fn overlay_snapshot_hides_launcher_input() {
        let mut state = lumen_app::AppState::new(AppSettings::default(), I18n::default_english());
        state.push_overlay(PanelOverlay::Permission {
            service: "Accessibility".into(),
            message: "grant access".into(),
        });
        let view = LauncherViewModel::from_state(&state, false);
        let snapshot = HeadlessRenderer::default().render(&view);
        assert!(snapshot.contains("overlay permission: Accessibility"));
        assert!(!snapshot.contains("search["));
    }
}
