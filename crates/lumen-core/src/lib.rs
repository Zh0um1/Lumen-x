//! Process-local search and indexing contracts for Lumen-x.
//!
//! The UI never speaks JSON or FFI to the search engine. Every query becomes a
//! typed [`SearchRequest`] and every result is a typed [`Hit`].

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub mod scan;
pub mod sqlite;

pub use scan::{ScanOptions, ScanStats, index_path, scan_directory};
pub use sqlite::{
    DATABASE_APPLICATION_ID, IndexCompatibility, IndexHeader, IndexHeaderError,
    LEGACY_SCHEMA_VERSIONS, SCHEMA_VERSION, read_index_header,
};

/// Search lane used by the launcher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Match names, pinyin initials, and paths only.
    Name,
    /// Match indexed document bodies.
    Text,
    /// Match both names and document bodies.
    #[default]
    All,
}

impl Mode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Text => "text",
            Self::All => "all",
        }
    }
}

/// Result family rendered by the launcher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HitKind {
    #[default]
    File,
    Folder,
    Application,
    Command,
    Calculator,
    Clipboard,
    Snippet,
    Bookmark,
    Quicklink,
    Setting,
    System,
    Web,
}

/// Whether a hit may be acted on without an explicit fetch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    /// The path is present locally and safe for passive preview.
    #[default]
    Verified,
    /// The path exists in the index but has not been re-verified.
    Unverified,
    /// A cloud placeholder. Never materialized by passive preview.
    Placeholder,
    /// The item could not be read during the last refresh.
    Unreadable,
}

/// One ranked launcher result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub display: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    pub kind: HitKind,
    pub score: f64,
    pub matched_by: String,
    #[serde(default)]
    pub snippet: Option<String>,
    #[serde(default)]
    pub pdf_page: Option<u32>,
    #[serde(default)]
    pub availability: Availability,
}

impl Hit {
    /// Cloud placeholders must never be opened by a passive preview request.
    pub fn passive_preview_allowed(&self) -> bool {
        self.availability != Availability::Placeholder
    }
}

/// A document stored by an [`IndexBackend`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexDocument {
    pub id: u64,
    pub path: PathBuf,
    pub display: String,
    pub kind: HitKind,
    pub name: String,
    pub full: String,
    pub initials: String,
    pub searchable_path: String,
    pub body: Option<String>,
    pub mtime: u64,
    pub size: u64,
    pub availability: Availability,
}

impl IndexDocument {
    pub fn file(id: u64, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let display = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        let full = display.to_lowercase();
        let initials = full
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.chars().next())
            .collect();
        Self {
            id,
            searchable_path: path.to_string_lossy().to_lowercase(),
            path,
            display,
            kind: HitKind::File,
            name: full.clone(),
            full,
            initials,
            body: None,
            mtime: 0,
            size: 0,
            availability: Availability::Verified,
        }
    }

    pub fn with_body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    pub fn with_mtime(mut self, mtime: u64) -> Self {
        self.mtime = mtime;
        self
    }

    pub fn with_kind(mut self, kind: HitKind) -> Self {
        self.kind = kind;
        self
    }
}

/// Typed query passed to the core.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchRequest {
    pub query: String,
    pub mode: Mode,
    pub limit: usize,
    pub scope: Option<PathBuf>,
    pub include_hidden: bool,
}

impl SearchRequest {
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            mode: Mode::All,
            limit: 50,
            scope: None,
            include_hidden: false,
        }
    }

    pub fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    pub fn with_scope(mut self, scope: impl Into<PathBuf>) -> Self {
        self.scope = Some(scope.into());
        self
    }
}

/// Core error type. It intentionally stays allocation-light because search is a
/// keystroke hot path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    Cancelled,
    Backend(String),
    InvalidQuery(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("search cancelled"),
            Self::Backend(message) => write!(f, "index backend error: {message}"),
            Self::InvalidQuery(message) => write!(f, "invalid query: {message}"),
        }
    }
}

impl std::error::Error for CoreError {}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

/// Cooperative cancellation token shared by the controller and backend.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Storage/search boundary used by [`SearchSession`].
pub trait IndexBackend {
    fn upsert(&mut self, documents: Vec<IndexDocument>) -> Result<()>;
    fn remove(&mut self, id: u64) -> Result<()>;
    fn clear(&mut self) -> Result<()>;
    fn len(&self) -> usize;
    fn search(&self, request: &SearchRequest, cancel: &CancelToken) -> Result<Vec<Hit>>;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// In-memory backend used for tests, first-run onboarding, and the headless CLI.
#[derive(Clone, Debug, Default)]
pub struct MemoryIndex {
    documents: Vec<IndexDocument>,
}

impl MemoryIndex {
    pub fn from_documents(documents: impl IntoIterator<Item = IndexDocument>) -> Self {
        Self {
            documents: documents.into_iter().collect(),
        }
    }

    pub fn documents(&self) -> &[IndexDocument] {
        &self.documents
    }

    fn scope_matches(document: &IndexDocument, scope: Option<&Path>) -> bool {
        let Some(scope) = scope else {
            return true;
        };
        let path = document.path.to_string_lossy();
        let scope = scope.to_string_lossy();
        let scope = scope.trim_end_matches(['/', '\\']);
        path.eq_ignore_ascii_case(scope)
            || path
                .get(..scope.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scope))
                && path
                    .as_bytes()
                    .get(scope.len())
                    .is_some_and(|next| matches!(next, b'/' | b'\\'))
    }

    fn score_name(document: &IndexDocument, query: &str) -> Option<(f64, &'static str)> {
        if document.full == query {
            Some((1_000.0, "name"))
        } else if document.full.starts_with(query) {
            Some((850.0, "name-prefix"))
        } else if document.full.contains(query) {
            Some((700.0, "name"))
        } else if !document.initials.is_empty() && document.initials.starts_with(query) {
            Some((620.0, "initials"))
        } else if document.initials.contains(query) {
            Some((560.0, "initials"))
        } else if document.searchable_path.contains(query) {
            Some((260.0, "path"))
        } else {
            None
        }
    }

    fn score_body(document: &IndexDocument, query: &str) -> Option<(f64, String)> {
        let body = document.body.as_deref()?;
        let lower = body.to_lowercase();
        let index = lower.find(query)?;
        let start = lower[..index]
            .char_indices()
            .rev()
            .nth(40)
            .map(|(offset, _)| offset)
            .unwrap_or(0);
        let end = lower[index..]
            .char_indices()
            .nth(120)
            .map(|(offset, _)| index + offset)
            .unwrap_or(lower.len());
        let snippet_source = body.get(start..end).unwrap_or(&lower[start..end]);
        let mut snippet = snippet_source.replace(['\n', '\r', '\t'], " ");
        snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
        if start > 0 {
            snippet.insert(0, '…');
        }
        if end < lower.len() {
            snippet.push('…');
        }
        Some((180.0, snippet))
    }

    fn hit(document: &IndexDocument, score: f64, matched_by: &str, snippet: Option<String>) -> Hit {
        Hit {
            id: document.id,
            path: Some(document.path.clone()),
            display: document.display.clone(),
            subtitle: Some(document.path.display().to_string()),
            kind: document.kind,
            score,
            matched_by: matched_by.to_owned(),
            snippet,
            pdf_page: None,
            availability: document.availability,
        }
    }
}

impl IndexBackend for MemoryIndex {
    fn upsert(&mut self, documents: Vec<IndexDocument>) -> Result<()> {
        let mut positions: std::collections::HashMap<u64, usize> = self
            .documents
            .iter()
            .enumerate()
            .map(|(index, document)| (document.id, index))
            .collect();
        for document in documents {
            match positions.get(&document.id) {
                Some(&index) => self.documents[index] = document,
                None => {
                    positions.insert(document.id, self.documents.len());
                    self.documents.push(document);
                }
            }
        }
        Ok(())
    }

    fn remove(&mut self, id: u64) -> Result<()> {
        self.documents.retain(|document| document.id != id);
        Ok(())
    }

    fn clear(&mut self) -> Result<()> {
        self.documents.clear();
        Ok(())
    }

    fn len(&self) -> usize {
        self.documents.len()
    }

    fn search(&self, request: &SearchRequest, cancel: &CancelToken) -> Result<Vec<Hit>> {
        cancel.check()?;
        let query = request.query.trim().to_lowercase();
        let limit = request.limit.min(10_000);
        if limit == 0 {
            return Ok(Vec::new());
        }

        if query.is_empty() {
            let mut recent: Vec<&IndexDocument> = self
                .documents
                .iter()
                .filter(|document| Self::scope_matches(document, request.scope.as_deref()))
                .collect();
            recent.sort_by(|left, right| {
                right
                    .mtime
                    .cmp(&left.mtime)
                    .then_with(|| left.display.cmp(&right.display))
            });
            return Ok(recent
                .into_iter()
                .take(limit)
                .map(|document| Self::hit(document, 0.0, "recent", None))
                .collect());
        }

        let vocabulary: Vec<&str> = query.split_whitespace().collect();
        let mut hits = Vec::new();
        for (position, document) in self.documents.iter().enumerate() {
            if position % 128 == 0 {
                cancel.check()?;
            }
            if !Self::scope_matches(document, request.scope.as_deref()) {
                continue;
            }
            if !request.include_hidden
                && document
                    .path
                    .components()
                    .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
            {
                continue;
            }

            let mut score = 0.0;
            let mut matched_by = "name";
            let mut matched_all = true;
            let mut snippet = None;
            for term in &vocabulary {
                let name_match = matches!(request.mode, Mode::Name | Mode::All)
                    .then(|| Self::score_name(document, term))
                    .flatten();
                let body_match = matches!(request.mode, Mode::Text | Mode::All)
                    .then(|| Self::score_body(document, term))
                    .flatten();
                match (name_match, body_match) {
                    (Some((name_score, lane)), body) => {
                        score += name_score;
                        matched_by = lane;
                        if snippet.is_none() {
                            snippet = body.map(|(_, text)| text);
                        }
                    }
                    (None, Some((body_score, text))) => {
                        score += body_score;
                        matched_by = "body";
                        if snippet.is_none() {
                            snippet = Some(text);
                        }
                    }
                    (None, None) => {
                        matched_all = false;
                        break;
                    }
                }
            }
            if matched_all {
                hits.push(Self::hit(document, score, matched_by, snippet));
            }
        }

        hits.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| {
                    left.display
                        .to_lowercase()
                        .cmp(&right.display.to_lowercase())
                })
                .then_with(|| left.id.cmp(&right.id))
        });
        hits.truncate(limit);
        Ok(hits)
    }
}

/// Session owning an index backend. The UI keeps one session per process.
#[derive(Clone, Debug)]
pub struct SearchSession<B: IndexBackend> {
    backend: B,
}

impl<B: IndexBackend> SearchSession<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn search(&mut self, query: &str, mode: Mode, limit: usize) -> Result<Vec<Hit>> {
        let request = SearchRequest::new(query).with_mode(mode).with_limit(limit);
        self.search_cancellable(&request, &CancelToken::new())
    }

    pub fn search_cancellable(
        &mut self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> Result<Vec<Hit>> {
        search_cancellable(&self.backend, request, cancel)
    }
}

/// Free-function form kept for parity with the legacy core API.
pub fn search_cancellable<B: IndexBackend + ?Sized>(
    backend: &B,
    request: &SearchRequest,
    cancel: &CancelToken,
) -> Result<Vec<Hit>> {
    backend.search(request, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> SearchSession<MemoryIndex> {
        SearchSession::new(MemoryIndex::from_documents([
            IndexDocument::file(1, "/Users/me/Documents/Quarterly Report.pdf")
                .with_body("revenue forecast for the quarter")
                .with_mtime(30),
            IndexDocument::file(2, "/Users/me/Downloads/lumen-notes.md")
                .with_body("lumen launcher design notes")
                .with_mtime(20),
            IndexDocument::file(3, "/Users/me/Projects/search/src/lib.rs")
                .with_body("pub fn search_cancellable")
                .with_mtime(10),
            IndexDocument::file(4, "/Users/me/.hidden/secret.txt").with_mtime(40),
        ]))
    }

    #[test]
    fn name_and_body_lanes_return_typed_hits() {
        let mut session = fixture();
        let hits = session.search("report", Mode::All, 10).unwrap();
        assert_eq!(hits[0].id, 1);
        assert_eq!(hits[0].matched_by, "name");

        let hits = session.search("forecast", Mode::Text, 10).unwrap();
        assert_eq!(hits[0].id, 1);
        assert_eq!(hits[0].matched_by, "body");
        assert!(hits[0].snippet.as_deref().unwrap().contains("revenue"));

        assert!(
            session
                .search("forecast", Mode::Name, 10)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn every_query_term_must_match_and_hidden_paths_are_filtered() {
        let mut session = fixture();
        assert_eq!(
            session.search("lumen notes", Mode::All, 10).unwrap()[0].id,
            2
        );
        assert!(
            session
                .search("lumen report", Mode::All, 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            session
                .search("secret", Mode::All, 10)
                .unwrap()
                .iter()
                .all(|hit| hit.id != 4)
        );
    }

    #[test]
    fn empty_query_is_recent_first_and_scope_is_exact_directory_prefix() {
        let mut session = fixture();
        let hits = session.search("", Mode::All, 10).unwrap();
        assert_eq!(hits[0].id, 4);

        let request = SearchRequest::new("").with_scope("/Users/me/Documents");
        let hits = session
            .search_cancellable(&request, &CancelToken::new())
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, 1);
    }

    #[test]
    fn cancellation_is_observable_and_consistent() {
        let mut session = fixture();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert_eq!(
            session.search_cancellable(&SearchRequest::new("report"), &cancel),
            Err(CoreError::Cancelled)
        );
    }

    #[test]
    fn cloud_placeholders_are_never_passively_previewed() {
        let mut document = IndexDocument::file(9, "/cloud/report.pdf");
        document.availability = Availability::Placeholder;
        let hit = Hit {
            id: document.id,
            path: Some(document.path),
            display: document.display,
            subtitle: None,
            kind: document.kind,
            score: 1.0,
            matched_by: "name".into(),
            snippet: None,
            pdf_page: None,
            availability: document.availability,
        };
        assert!(!hit.passive_preview_allowed());
    }

    #[test]
    fn repeated_queries_are_deterministic() {
        let mut session = fixture();
        let first = session.search("lumen", Mode::All, 10).unwrap();
        let second = session.search("lumen", Mode::All, 10).unwrap();
        assert_eq!(
            first.iter().map(|hit| hit.id).collect::<Vec<_>>(),
            second.iter().map(|hit| hit.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn lowercase_expansion_never_slices_the_original_body_out_of_bounds() {
        let mut session = SearchSession::new(MemoryIndex::from_documents([IndexDocument::file(
            1,
            "/tmp/unicode.txt",
        )
        .with_body("İXYZ")]));
        let hits = session.search("xyz", Mode::All, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(
            hits[0]
                .snippet
                .as_deref()
                .is_some_and(|snippet| snippet.contains("xyz"))
        );
    }

    #[test]
    fn upsert_replaces_by_stable_id_without_duplicates() {
        let mut index = MemoryIndex::default();
        index
            .upsert(vec![
                IndexDocument::file(1, "/tmp/a.md"),
                IndexDocument::file(2, "/tmp/b.md"),
            ])
            .unwrap();
        let mut updated = IndexDocument::file(1, "/tmp/a.md");
        updated.display = "a-updated.md".into();
        index.upsert(vec![updated]).unwrap();
        assert_eq!(index.len(), 2);
        assert_eq!(index.documents()[0].display, "a-updated.md");
        index.remove(1).unwrap();
        assert_eq!(index.len(), 1);
        assert_eq!(index.documents()[0].id, 2);
    }
}
