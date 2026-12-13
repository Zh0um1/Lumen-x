//! Bounded filesystem ingestion for the in-process index.

use crate::{Availability, HitKind, IndexDocument};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanOptions {
    pub max_files: usize,
    pub max_depth: usize,
    pub max_body_bytes: u64,
    pub max_total_body_bytes: u64,
    pub include_hidden: bool,
    pub follow_symlinks: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            max_files: 250_000,
            max_depth: 32,
            max_body_bytes: 2 * 1024 * 1024,
            max_total_body_bytes: 256 * 1024 * 1024,
            include_hidden: false,
            follow_symlinks: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub visited: u64,
    pub indexed: u64,
    pub skipped: u64,
    pub unreadable: u64,
    pub bodies: u64,
    pub body_bytes: u64,
    pub truncated: bool,
}

/// Walks `root` depth-first and returns bounded index documents.
///
/// Symlinks are skipped by default. Cloud placeholders cannot be identified
/// portably from std alone, so callers that own the platform layer should
/// downgrade them to [`Availability::Placeholder`] before indexing.
pub fn scan_directory(root: &Path, options: &ScanOptions) -> (Vec<IndexDocument>, ScanStats) {
    let mut documents = Vec::new();
    let mut stats = ScanStats::default();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > options.max_depth {
            stats.skipped += 1;
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => {
                stats.unreadable += 1;
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    stats.unreadable += 1;
                    continue;
                }
            };
            stats.visited += 1;
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !options.include_hidden && name.starts_with('.') {
                stats.skipped += 1;
                continue;
            }
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    stats.unreadable += 1;
                    continue;
                }
            };
            if metadata.file_type().is_symlink() && !options.follow_symlinks {
                stats.skipped += 1;
                continue;
            }
            if metadata.is_dir() {
                if documents.len() >= options.max_files {
                    stats.truncated = true;
                    return (documents, stats);
                }
                documents.push(index_path(
                    &path,
                    &metadata,
                    body_budget(options, &stats),
                    &mut stats,
                ));
                if is_application_bundle(&path) {
                    continue;
                }
                stack.push((path, depth + 1));
                continue;
            }
            if !metadata.is_file() {
                stats.skipped += 1;
                continue;
            }
            if documents.len() >= options.max_files {
                stats.truncated = true;
                return (documents, stats);
            }
            documents.push(index_path(
                &path,
                &metadata,
                body_budget(options, &stats),
                &mut stats,
            ));
        }
    }
    (documents, stats)
}

fn body_budget(options: &ScanOptions, stats: &ScanStats) -> u64 {
    options.max_body_bytes.min(
        options
            .max_total_body_bytes
            .saturating_sub(stats.body_bytes),
    )
}

pub fn index_path(
    path: &Path,
    metadata: &fs::Metadata,
    max_body_bytes: u64,
    stats: &mut ScanStats,
) -> IndexDocument {
    let mut document = IndexDocument::file(stable_id(path), path);
    document.mtime = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    document.size = metadata.len();
    if metadata.is_dir() {
        document.kind = if is_application_bundle(path) {
            HitKind::Application
        } else {
            HitKind::Folder
        };
    } else if is_application_file(path) {
        document.kind = HitKind::Application;
    }
    if document.kind == HitKind::File
        && metadata.len() <= max_body_bytes
        && is_text_path(path)
        && let Ok(bytes) = fs::read(path)
    {
        match String::from_utf8(bytes) {
            Ok(body) => {
                stats.bodies += 1;
                stats.body_bytes += body.len() as u64;
                document.body = Some(body);
            }
            Err(_) => {
                stats.skipped += 1;
                document.availability = Availability::Unreadable;
            }
        }
    }
    stats.indexed += 1;
    document
}

pub fn stable_id(path: &Path) -> u64 {
    // FNV-1a keeps ids stable across processes and Rust releases.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn is_text_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "md" | "markdown"
            | "txt"
            | "log"
            | "rs"
            | "go"
            | "py"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "swift"
            | "kt"
            | "java"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "sh"
            | "zsh"
            | "fish"
            | "css"
            | "html"
            | "htm"
            | "csv"
            | "tsv"
    )
}

fn is_application_bundle(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
}

fn is_application_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "exe" | "lnk" | "msi"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "lumen-core-scan-{}-{}-{name}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn scanner_indexes_text_and_skips_hidden_and_symlinks() {
        let root = temp_dir("basic");
        fs::write(root.join("notes.md"), "lumen design notes").unwrap();
        fs::write(root.join("data.bin"), [0xff, 0x00]).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::write(root.join(".hidden/secret.txt"), "hidden").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("notes.md"), root.join("link.md")).unwrap();

        let (documents, stats) = scan_directory(&root, &ScanOptions::default());
        assert_eq!(stats.indexed, 2);
        assert!(documents.iter().any(|document| {
            document.display == "notes.md" && document.body.as_deref() == Some("lumen design notes")
        }));
        assert!(
            documents
                .iter()
                .all(|document| !document.display.starts_with('.'))
        );
        #[cfg(unix)]
        assert!(
            !documents
                .iter()
                .any(|document| document.display == "link.md")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn stable_ids_do_not_depend_on_process_state() {
        let path = Path::new("/Users/me/Documents/a.md");
        assert_eq!(stable_id(path), stable_id(path));
        assert_ne!(
            stable_id(path),
            stable_id(Path::new("/Users/me/Documents/b.md"))
        );
    }

    #[test]
    fn max_files_sets_truncated() {
        let root = temp_dir("limit");
        for index in 0..5 {
            fs::write(root.join(format!("{index}.txt")), "x").unwrap();
        }
        let options = ScanOptions {
            max_files: 2,
            ..ScanOptions::default()
        };
        let (documents, stats) = scan_directory(&root, &options);
        assert_eq!(documents.len(), 2);
        assert!(stats.truncated);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn aggregate_body_budget_bounds_total_indexed_text() {
        let root = temp_dir("body-budget");
        fs::write(root.join("a.txt"), "aaaa").unwrap();
        fs::write(root.join("b.txt"), "bbbb").unwrap();
        let options = ScanOptions {
            max_body_bytes: 8,
            max_total_body_bytes: 5,
            ..ScanOptions::default()
        };
        let (documents, stats) = scan_directory(&root, &options);
        assert_eq!(documents.len(), 2);
        assert_eq!(stats.bodies, 1);
        assert_eq!(stats.body_bytes, 4);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folders_and_application_bundles_are_indexed_as_typed_results() {
        let root = temp_dir("folders");
        fs::create_dir_all(root.join("Projects/nested")).unwrap();
        fs::write(root.join("Projects/nested/note.md"), "lumen").unwrap();
        fs::create_dir_all(root.join("Demo.app/Contents")).unwrap();
        fs::write(root.join("Demo.app/Contents/info.plist"), "bundle").unwrap();
        let (documents, _) = scan_directory(&root, &ScanOptions::default());
        assert!(documents.iter().any(|document| {
            document.display == "Projects" && document.kind == HitKind::Folder
        }));
        assert!(documents.iter().any(|document| {
            document.display == "Demo.app" && document.kind == HitKind::Application
        }));
        assert!(
            documents
                .iter()
                .all(|document| document.display != "info.plist")
        );
        fs::remove_dir_all(root).unwrap();
    }
}
