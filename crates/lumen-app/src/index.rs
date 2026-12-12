//! Startup checks for reusing the legacy Lumen index in place.

use crate::paths::DataPaths;
use lumen_core::{IndexCompatibility, IndexHeader, IndexHeaderError, read_index_header};
use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexPreparation {
    pub header: Option<IndexHeader>,
    pub backup: Option<PathBuf>,
    pub legacy_migration_required: bool,
}

#[derive(Debug)]
pub enum IndexPrepareError {
    Header(IndexHeaderError),
    Unsupported(IndexHeader),
    Backup(io::Error),
}

impl fmt::Display for IndexPrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header(error) => write!(f, "{error}"),
            Self::Unsupported(header) => write!(
                f,
                "not a supported Lumen index (application_id={:#x}, schema={}); no changes made",
                header.application_id, header.user_version
            ),
            Self::Backup(error) => write!(f, "cannot back up the existing index: {error}"),
        }
    }
}

impl std::error::Error for IndexPrepareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Header(error) => Some(error),
            Self::Backup(error) => Some(error),
            Self::Unsupported(_) => None,
        }
    }
}

/// Validates an existing index before the first Lumen-x write, then creates a
/// one-time backup. Unsupported databases are never modified or copied over.
pub fn prepare_index(paths: &DataPaths) -> Result<IndexPreparation, IndexPrepareError> {
    let index = paths.index_database();
    if !index.is_file() {
        return Ok(IndexPreparation::default());
    }
    if std::fs::metadata(&index).is_ok_and(|metadata| metadata.len() == 0) {
        return Ok(IndexPreparation::default());
    }
    let header = read_index_header(&index).map_err(IndexPrepareError::Header)?;
    if !header.page_size_is_valid() || !header.text_encoding_is_valid() {
        return Err(IndexPrepareError::Unsupported(header));
    }
    match header.compatibility() {
        IndexCompatibility::Current | IndexCompatibility::LegacyMigrationRequired => {}
        IndexCompatibility::Uninitialized => {
            return Ok(IndexPreparation {
                header: Some(header),
                backup: None,
                legacy_migration_required: false,
            });
        }
        IndexCompatibility::Unsupported => {
            return Err(IndexPrepareError::Unsupported(header));
        }
    }
    let backup = paths
        .backup_index_once()
        .map_err(IndexPrepareError::Backup)?;
    Ok(IndexPreparation {
        legacy_migration_required: header.compatibility()
            == IndexCompatibility::LegacyMigrationRequired,
        header: Some(header),
        backup,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::{DATABASE_APPLICATION_ID, SCHEMA_VERSION};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "lumen-x-index-{}-{}-{name}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn header(application: i32, schema: i32) -> Vec<u8> {
        let mut bytes = vec![0u8; 100];
        bytes[..16].copy_from_slice(b"SQLite format 3\0");
        bytes[16..18].copy_from_slice(&4096u16.to_be_bytes());
        bytes[18] = 1;
        bytes[19] = 1;
        bytes[65..69].copy_from_slice(&1u32.to_be_bytes());
        bytes[69..73].copy_from_slice(&schema.to_be_bytes());
        bytes[73..77].copy_from_slice(&application.to_be_bytes());
        bytes
    }

    #[test]
    fn current_index_is_backed_up_once() {
        let root = root("current");
        let paths = DataPaths::from_root(&root);
        fs::write(
            paths.index_database(),
            header(DATABASE_APPLICATION_ID as i32, SCHEMA_VERSION as i32),
        )
        .unwrap();
        let prepared = prepare_index(&paths).unwrap();
        assert!(prepared.backup.is_some());
        assert!(!prepared.legacy_migration_required);
        let backup = prepared.backup.unwrap();
        assert!(backup.is_file());
        let second = prepare_index(&paths).unwrap();
        assert_eq!(second.backup.as_deref(), Some(backup.as_path()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unsupported_index_is_rejected_without_a_backup() {
        let root = root("unsupported");
        let paths = DataPaths::from_root(&root);
        fs::write(paths.index_database(), header(0x1234, 9)).unwrap();
        assert!(matches!(
            prepare_index(&paths),
            Err(IndexPrepareError::Unsupported(_))
        ));
        assert!(!paths.index_backup().exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_schema_is_flagged_before_migration() {
        let root = root("legacy");
        let paths = DataPaths::from_root(&root);
        fs::write(
            paths.index_database(),
            header(DATABASE_APPLICATION_ID as i32, 4),
        )
        .unwrap();
        let prepared = prepare_index(&paths).unwrap();
        assert!(prepared.legacy_migration_required);
        fs::remove_dir_all(root).unwrap();
    }
}
