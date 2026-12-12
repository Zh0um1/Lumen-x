//! Pure application state shared by every GPUI view and platform adapter.

use crate::i18n::{I18n, Locale};
use crate::search::SearchController;
use crate::settings::{AppSettings, SettingsIssue, ThemeMode};
use lumen_core::{Availability, Hit};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_PREVIEW_TEXT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PREVIEW_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelMode {
    #[default]
    Search,
    Preview,
    Settings,
    Onboarding,
    Agent,
    QuickSwitch,
    Translation,
    ClipboardHistory,
}

impl PanelMode {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Preview => "preview",
            Self::Settings => "settings",
            Self::Onboarding => "onboarding",
            Self::Agent => "agent",
            Self::QuickSwitch => "quick_switch",
            Self::Translation => "translation",
            Self::ClipboardHistory => "clipboard_history",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelOverlay {
    Permission {
        service: String,
        message: String,
    },
    FileDialog {
        title: String,
        path: Option<PathBuf>,
    },
    Update {
        version: String,
        notes: String,
    },
    Error {
        message: String,
        recoverable: bool,
    },
}

impl PanelOverlay {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Permission { .. } => "permission",
            Self::FileDialog { .. } => "file_dialog",
            Self::Update { .. } => "update",
            Self::Error { .. } => "error",
        }
    }

    pub fn blocks_launcher_input(&self) -> bool {
        true
    }
}

/// Overlays are a stack so a file dialog can open above a permission prompt and
/// only the top layer receives keyboard focus.
#[derive(Clone, Debug, Default)]
pub struct OverlayStack {
    overlays: Vec<PanelOverlay>,
}

impl OverlayStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, overlay: PanelOverlay) {
        self.overlays.push(overlay);
    }

    pub fn pop(&mut self) -> Option<PanelOverlay> {
        self.overlays.pop()
    }

    pub fn remove(&mut self, kind: &str) -> Option<PanelOverlay> {
        self.overlays
            .iter()
            .rposition(|overlay| overlay.kind() == kind)
            .map(|index| self.overlays.remove(index))
    }

    pub fn top(&self) -> Option<&PanelOverlay> {
        self.overlays.last()
    }

    pub fn active_kind(&self) -> Option<&'static str> {
        self.top().map(PanelOverlay::kind)
    }

    pub fn is_empty(&self) -> bool {
        self.overlays.is_empty()
    }

    pub fn len(&self) -> usize {
        self.overlays.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &PanelOverlay> {
        self.overlays.iter()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewContent {
    Markdown {
        text: String,
    },
    Code {
        language: String,
        text: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Image {
        path: PathBuf,
    },
    Text {
        text: String,
    },
    Pdf {
        path: PathBuf,
        page: u32,
    },
    Office {
        path: PathBuf,
    },
    Html {
        html: String,
    },
    CloudPlaceholder {
        name: String,
        provider: String,
    },
    Unsupported {
        reason: String,
    },
}

impl PreviewContent {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Markdown { .. } => "markdown",
            Self::Code { .. } => "code",
            Self::Table { .. } => "table",
            Self::Image { .. } => "image",
            Self::Text { .. } => "text",
            Self::Pdf { .. } => "pdf",
            Self::Office { .. } => "office",
            Self::Html { .. } => "html",
            Self::CloudPlaceholder { .. } => "cloud_placeholder",
            Self::Unsupported { .. } => "unsupported",
        }
    }

    pub fn from_title(title: impl Into<String>, path: Option<&Path>, hit: Option<&Hit>) -> Self {
        let title = title.into();
        if hit.is_some_and(|hit| hit.availability == Availability::Placeholder) {
            return Self::CloudPlaceholder {
                name: title,
                provider: "cloud".to_owned(),
            };
        }
        let Some(path) = path else {
            return Self::Unsupported {
                reason: "The result has no local path.".to_owned(),
            };
        };
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let fallback_text = || hit.and_then(|hit| hit.snippet.clone()).unwrap_or_default();
        match extension.as_str() {
            "md" | "markdown" | "mdown" | "mkd" => Self::Markdown {
                text: read_text(path, lumen_preview::MAX_MARKDOWN_BYTES as u64)
                    .unwrap_or_else(fallback_text),
            },
            "rs" | "go" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cc" | "cpp" | "hpp"
            | "swift" | "kt" | "java" | "json" | "toml" | "yaml" | "yml" | "sh" | "zsh"
            | "fish" | "css" => Self::Code {
                language: extension,
                text: read_text(path, MAX_PREVIEW_TEXT_BYTES).unwrap_or_else(fallback_text),
            },
            "csv" | "tsv" => read_text(path, MAX_PREVIEW_TEXT_BYTES)
                .map(|text| {
                    let table = lumen_preview::parse_delimited(
                        &text,
                        if extension == "tsv" { '\t' } else { ',' },
                        lumen_preview::DEFAULT_MAX_DELIMITED_ROWS,
                        lumen_preview::DEFAULT_MAX_DELIMITED_COLS,
                    );
                    Self::Table {
                        headers: table.headers,
                        rows: table.rows,
                    }
                })
                .unwrap_or(Self::Table {
                    headers: Vec::new(),
                    rows: Vec::new(),
                }),
            "xlsx" => read_bytes(path, MAX_PREVIEW_ARCHIVE_BYTES)
                .and_then(|bytes| lumen_preview::extract_xlsx_preview_model(&bytes).ok())
                .and_then(|model| {
                    let sheet = model.sheets.into_iter().next()?;
                    let mut rows = sheet.rows.into_iter();
                    Some(Self::Table {
                        headers: rows.next().unwrap_or_default(),
                        rows: rows.collect(),
                    })
                })
                .unwrap_or(Self::Table {
                    headers: Vec::new(),
                    rows: Vec::new(),
                }),
            "xls" => Self::Table {
                headers: Vec::new(),
                rows: Vec::new(),
            },
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "heic" => {
                Self::Image {
                    path: path.to_path_buf(),
                }
            }
            "pdf" => Self::Pdf {
                path: path.to_path_buf(),
                page: hit.and_then(|hit| hit.pdf_page).unwrap_or(1),
            },
            "doc" | "docx" | "ppt" | "pptx" | "odt" | "ods" | "odp" => Self::Office {
                path: path.to_path_buf(),
            },
            "html" | "htm" | "xhtml" => Self::Html {
                html: lumen_preview::inject_strict_offline_csp(
                    &read_text(path, lumen_preview::MAX_HTML_BYTES as u64)
                        .unwrap_or_else(fallback_text),
                    lumen_preview::DEFAULT_OFFLINE_CSP,
                ),
            },
            "txt" | "log" | "rtf" => Self::Text {
                text: read_text(path, MAX_PREVIEW_TEXT_BYTES).unwrap_or_else(fallback_text),
            },
            _ => Self::Text {
                text: read_text(path, MAX_PREVIEW_TEXT_BYTES).unwrap_or_else(fallback_text),
            },
        }
    }
}

fn read_text(path: &Path, max_bytes: u64) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return None;
    }
    String::from_utf8(fs::read(path).ok()?).ok()
}

fn read_bytes(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return None;
    }
    fs::read(path).ok()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexingState {
    pub running: bool,
    pub scanned: u64,
    pub indexed: u64,
    pub message: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AppState {
    pub mode: PanelMode,
    pub overlays: OverlayStack,
    pub search: SearchController,
    pub settings: AppSettings,
    pub i18n: I18n,
    pub selected_index: Option<usize>,
    pub preview: Option<PreviewContent>,
    pub indexing: IndexingState,
    pub theme: ThemeMode,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(AppSettings::default(), I18n::default_english())
    }
}

impl AppState {
    pub fn new(settings: AppSettings, i18n: I18n) -> Self {
        let theme = settings.theme_mode;
        Self {
            mode: PanelMode::Search,
            overlays: OverlayStack::new(),
            search: SearchController::new(),
            settings,
            i18n,
            selected_index: None,
            preview: None,
            indexing: IndexingState::default(),
            theme,
        }
    }

    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.i18n.t(key)
    }

    pub fn locale(&self) -> Locale {
        self.i18n.locale()
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.i18n.set_locale(locale);
        self.settings.locale = locale.code().to_owned();
    }

    pub fn switch_mode(&mut self, mode: PanelMode) {
        self.mode = mode;
        if mode != PanelMode::Preview {
            self.preview = None;
        }
        if mode != PanelMode::Search {
            self.selected_index = None;
        }
    }

    pub fn push_overlay(&mut self, overlay: PanelOverlay) {
        self.overlays.push(overlay);
    }

    pub fn close_top_overlay(&mut self) -> bool {
        self.overlays.pop().is_some()
    }

    pub fn active_overlay(&self) -> Option<&PanelOverlay> {
        self.overlays.top()
    }

    pub fn hits(&self) -> &[Hit] {
        self.search.hits()
    }

    pub fn selected_hit(&self) -> Option<&Hit> {
        self.selected_index
            .and_then(|index| self.search.hits().get(index))
    }

    pub fn select_first(&mut self) {
        self.selected_index = (!self.search.hits().is_empty()).then_some(0);
    }

    pub fn select_next(&mut self) {
        self.selected_index = next_selection(self.selected_index, self.search.hits().len(), 1);
    }

    pub fn select_previous(&mut self) {
        self.selected_index = next_selection(self.selected_index, self.search.hits().len(), -1);
    }

    pub fn select_page(&mut self, delta: isize) {
        let len = self.search.hits().len();
        if len == 0 {
            self.selected_index = None;
            return;
        }
        let current = self.selected_index.unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, len as isize - 1);
        self.selected_index = Some(next as usize);
    }

    /// Reconcile selection with a committed result list.
    pub fn sync_search_selection(&mut self) {
        self.selected_index = if self.search.hits().is_empty() {
            None
        } else {
            Some(
                self.selected_index
                    .unwrap_or(0)
                    .min(self.search.hits().len() - 1),
            )
        };
    }

    pub fn refresh_preview(&mut self) {
        self.preview = self.selected_hit().map(|hit| {
            PreviewContent::from_title(hit.display.clone(), hit.path.as_deref(), Some(hit))
        });
        self.mode = if self.preview.is_some() {
            PanelMode::Preview
        } else {
            PanelMode::Search
        };
    }

    pub fn close_preview(&mut self) {
        self.preview = None;
        if self.mode == PanelMode::Preview {
            self.mode = PanelMode::Search;
        }
    }

    pub fn apply_settings(&mut self, settings: AppSettings) -> Vec<SettingsIssue> {
        let issues = settings.validate();
        if issues.is_empty() {
            self.theme = settings.theme_mode;
            if let Some(locale) = Locale::from_code(&settings.locale) {
                self.i18n.set_locale(locale);
            }
            self.settings = settings;
        }
        issues
    }
}

fn next_selection(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let Some(current) = current else {
        return Some(if delta >= 0 { 0 } else { len - 1 });
    };
    let next = current as isize + delta;
    Some(next.clamp(0, len as isize - 1) as usize)
}

impl fmt::Display for PanelMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::{Hit, HitKind};

    fn hit(id: u64, path: &str, availability: Availability) -> Hit {
        Hit {
            id,
            path: Some(PathBuf::from(path)),
            display: format!("hit {id}"),
            subtitle: None,
            kind: HitKind::File,
            score: 1.0,
            matched_by: "name".into(),
            snippet: None,
            pdf_page: None,
            availability,
        }
    }

    #[test]
    fn overlay_stack_gives_focus_only_to_the_top_layer() {
        let mut state = AppState::default();
        state.push_overlay(PanelOverlay::Permission {
            service: "Accessibility".into(),
            message: "grant access".into(),
        });
        state.push_overlay(PanelOverlay::FileDialog {
            title: "Choose folder".into(),
            path: None,
        });
        assert_eq!(state.active_overlay().unwrap().kind(), "file_dialog");
        assert!(state.close_top_overlay());
        assert_eq!(state.active_overlay().unwrap().kind(), "permission");
        assert!(state.close_top_overlay());
        assert!(state.active_overlay().is_none());
    }

    #[test]
    fn selection_wraps_at_the_list_boundaries() {
        let mut state = AppState::default();
        let mut controller = SearchController::new();
        let ticket = controller.begin(lumen_core::SearchRequest::new("x"));
        controller.accept(
            ticket,
            Ok(vec![
                hit(1, "/a", Availability::Verified),
                hit(2, "/b", Availability::Verified),
            ]),
        );
        state.search = controller;
        state.select_first();
        assert_eq!(state.selected_index, Some(0));
        state.select_previous();
        assert_eq!(state.selected_index, Some(0));
        state.select_next();
        assert_eq!(state.selected_index, Some(1));
        state.select_next();
        assert_eq!(state.selected_index, Some(1));
    }

    #[test]
    fn preview_dispatch_covers_native_and_isolated_content() {
        let cases = [
            ("/a/readme.md", "markdown"),
            ("/a/main.rs", "code"),
            ("/a/table.csv", "table"),
            ("/a/picture.png", "image"),
            ("/a/book.pdf", "pdf"),
            ("/a/report.docx", "office"),
            ("/a/page.html", "html"),
            ("/a/notes.txt", "text"),
        ];
        for (path, expected) in cases {
            let content = PreviewContent::from_title("x", Some(Path::new(path)), None);
            assert_eq!(content.kind(), expected, "{path}");
        }
    }

    #[test]
    fn cloud_placeholders_precede_extension_dispatch() {
        let placeholder = hit(1, "/cloud/report.pdf", Availability::Placeholder);
        let content = PreviewContent::from_title(
            "report.pdf",
            Some(Path::new("/cloud/report.pdf")),
            Some(&placeholder),
        );
        assert_eq!(content.kind(), "cloud_placeholder");
    }

    #[test]
    fn pdf_page_comes_from_the_hit() {
        let mut hit = hit(1, "/a/book.pdf", Availability::Verified);
        hit.pdf_page = Some(17);
        let content =
            PreviewContent::from_title("book", Some(Path::new("/a/book.pdf")), Some(&hit));
        assert_eq!(
            content,
            PreviewContent::Pdf {
                path: PathBuf::from("/a/book.pdf"),
                page: 17
            }
        );
    }

    #[test]
    fn preview_reads_bounded_markdown_and_delimited_tables() {
        let root = std::env::temp_dir().join(format!(
            "lumen-x-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let markdown = root.join("notes.md");
        fs::write(&markdown, "# Lumen\n\npreview body").unwrap();
        let table = root.join("table.csv");
        fs::write(&table, "name,value\nlumen,1\nsearch,2\n").unwrap();

        let content = PreviewContent::from_title("notes", Some(&markdown), None);
        assert_eq!(
            content,
            PreviewContent::Markdown {
                text: "# Lumen\n\npreview body".to_owned()
            }
        );
        let content = PreviewContent::from_title("table", Some(&table), None);
        assert_eq!(
            content,
            PreviewContent::Table {
                headers: vec!["name".into(), "value".into()],
                rows: vec![
                    vec!["lumen".into(), "1".into()],
                    vec!["search".into(), "2".into()]
                ],
            }
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn oversized_preview_files_fall_back_to_the_hit_snippet() {
        let root = std::env::temp_dir().join(format!(
            "lumen-x-preview-large-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("huge.txt");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_PREVIEW_TEXT_BYTES + 1).unwrap();
        drop(file);
        let mut hit = hit(1, "/huge.txt", Availability::Verified);
        hit.snippet = Some("indexed snippet".to_owned());
        let content = PreviewContent::from_title("huge", Some(&path), Some(&hit));
        assert_eq!(
            content,
            PreviewContent::Text {
                text: "indexed snippet".to_owned()
            }
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn html_preview_gets_a_strict_offline_csp_and_drops_scripts() {
        let root = std::env::temp_dir().join(format!(
            "lumen-x-preview-html-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("page.html");
        fs::write(
            &path,
            "<html><head><script>alert(1)</script></head><body>hi</body></html>",
        )
        .unwrap();
        let content = PreviewContent::from_title("page", Some(&path), None);
        let PreviewContent::Html { html } = content else {
            panic!("expected html preview");
        };
        assert!(html.contains("Content-Security-Policy"));
        assert!(html.contains("script-src"));
        assert!(!html.contains("<script"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn html_snippet_fallback_is_also_sanitized() {
        let mut hit = hit(1, "/missing.html", Availability::Verified);
        hit.snippet = Some("<script>alert(1)</script>body".to_owned());
        let content =
            PreviewContent::from_title("missing", Some(Path::new("/missing.html")), Some(&hit));
        let PreviewContent::Html { html } = content else {
            panic!("expected html preview");
        };
        assert!(html.contains("Content-Security-Policy"));
        assert!(!html.contains("<script"));
        assert!(html.contains("body"));
    }
}
