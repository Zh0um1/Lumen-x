//! Read-only compatibility checks for the existing Lumen SQLite index.
//!
//! Lumen-x must be able to reuse the v0.12 index in place. This module parses
//! the SQLite database header (no linking, no network) so startup can refuse an
//! unsupported database before taking the writer lease or creating a backup.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

pub const DATABASE_APPLICATION_ID: i64 = 0x4c554d4e; // LUMN
pub const SCHEMA_VERSION: i64 = 5;
pub const LEGACY_SCHEMA_VERSIONS: std::ops::RangeInclusive<i64> = 1..=4;

const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexHeader {
    pub page_size: u32,
    pub write_version: u8,
    pub read_version: u8,
    pub text_encoding: u32,
    pub user_version: i64,
    pub application_id: i64,
    pub change_counter: u32,
}

impl IndexHeader {
    pub fn compatibility(self) -> IndexCompatibility {
        if self.application_id == 0 && self.user_version == 0 {
            return IndexCompatibility::Uninitialized;
        }
        if self.application_id != DATABASE_APPLICATION_ID {
            return IndexCompatibility::Unsupported;
        }
        if self.user_version == SCHEMA_VERSION {
            IndexCompatibility::Current
        } else if LEGACY_SCHEMA_VERSIONS.contains(&self.user_version) {
            IndexCompatibility::LegacyMigrationRequired
        } else {
            IndexCompatibility::Unsupported
        }
    }

    pub fn is_wal(self) -> bool {
        self.write_version == 2 && self.read_version == 2
    }

    pub fn page_size_is_valid(self) -> bool {
        self.page_size.is_power_of_two() && (512..=65_536).contains(&self.page_size)
    }

    pub fn text_encoding_is_valid(self) -> bool {
        matches!(self.text_encoding, 1..=3)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexCompatibility {
    Current,
    LegacyMigrationRequired,
    Uninitialized,
    Unsupported,
}

#[derive(Debug)]
pub enum IndexHeaderError {
    Io(io::Error),
    TooShort,
    NotSqlite,
}

impl fmt::Display for IndexHeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "cannot read index header: {error}"),
            Self::TooShort => f.write_str("index is shorter than a SQLite header"),
            Self::NotSqlite => f.write_str("index is not a SQLite 3 database"),
        }
    }
}

impl std::error::Error for IndexHeaderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for IndexHeaderError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn read_index_header(path: &Path) -> Result<IndexHeader, IndexHeaderError> {
    let mut file = fs::File::open(path)?;
    let mut header = [0u8; 100];
    match file.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            return Err(IndexHeaderError::TooShort);
        }
        Err(error) => return Err(IndexHeaderError::Io(error)),
    }
    if &header[..16] != SQLITE_MAGIC {
        return Err(IndexHeaderError::NotSqlite);
    }
    let page_size = match u16::from_be_bytes([header[16], header[17]]) {
        1 => 65_536,
        value => u32::from(value),
    };
    Ok(IndexHeader {
        page_size,
        write_version: header[18],
        read_version: header[19],
        change_counter: u32::from_be_bytes([header[33], header[34], header[35], header[36]]),
        text_encoding: u32::from_be_bytes([header[65], header[66], header[67], header[68]]),
        user_version: i64::from(i32::from_be_bytes([
            header[69], header[70], header[71], header[72],
        ])),
        application_id: i64::from(i32::from_be_bytes([
            header[73], header[74], header[75], header[76],
        ])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn header(application: i32, user: i32, wal: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 100];
        bytes[..16].copy_from_slice(SQLITE_MAGIC);
        bytes[16..18].copy_from_slice(&4096u16.to_be_bytes());
        bytes[18] = if wal { 2 } else { 1 };
        bytes[19] = if wal { 2 } else { 1 };
        bytes[65..69].copy_from_slice(&1u32.to_be_bytes());
        bytes[69..73].copy_from_slice(&user.to_be_bytes());
        bytes[73..77].copy_from_slice(&application.to_be_bytes());
        bytes
    }

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "lumen-x-sqlite-{}-{}-{name}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn recognizes_current_legacy_and_unsupported_indexes() {
        let current = temp("current");
        fs::write(&current, header(DATABASE_APPLICATION_ID as i32, 5, true)).unwrap();
        let parsed = read_index_header(&current).unwrap();
        assert_eq!(parsed.compatibility(), IndexCompatibility::Current);
        assert!(parsed.is_wal());
        assert!(parsed.page_size_is_valid());
        assert!(parsed.text_encoding_is_valid());
        fs::remove_file(current).unwrap();

        let legacy = temp("legacy");
        fs::write(&legacy, header(DATABASE_APPLICATION_ID as i32, 3, false)).unwrap();
        assert_eq!(
            read_index_header(&legacy).unwrap().compatibility(),
            IndexCompatibility::LegacyMigrationRequired
        );
        fs::remove_file(legacy).unwrap();

        let foreign = temp("foreign");
        fs::write(&foreign, header(0x1234, 5, false)).unwrap();
        assert_eq!(
            read_index_header(&foreign).unwrap().compatibility(),
            IndexCompatibility::Unsupported
        );
        fs::remove_file(foreign).unwrap();
    }

    #[test]
    fn rejects_non_sqlite_files() {
        let path = temp("garbage");
        fs::write(&path, b"not a database").unwrap();
        assert!(matches!(
            read_index_header(&path),
            Err(IndexHeaderError::TooShort)
        ));
        fs::write(&path, vec![0u8; 100]).unwrap();
        assert!(matches!(
            read_index_header(&path),
            Err(IndexHeaderError::NotSqlite)
        ));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reads_a_header_from_a_large_database_without_loading_the_body() {
        let path = temp("large");
        let mut bytes = header(DATABASE_APPLICATION_ID as i32, 5, true);
        bytes.resize(8 * 1024 * 1024, 0);
        fs::write(&path, bytes).unwrap();
        let parsed = read_index_header(&path).unwrap();
        assert_eq!(parsed.compatibility(), IndexCompatibility::Current);
        fs::remove_file(path).unwrap();
    }
}
