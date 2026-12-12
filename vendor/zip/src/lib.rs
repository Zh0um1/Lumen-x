//! Minimal ZIP reader/writer implementing the subset used by Lumen's OOXML
//! preview extractor and tests. Supports stored and deflated entries.

use std::borrow::Cow;
use std::fmt;
use std::io::{Cursor, Read, Seek, SeekFrom};

pub mod result {
    use std::fmt;
    use std::io;

    #[derive(Debug)]
    pub enum ZipError {
        FileNotFound,
        InvalidArchive(String),
        Io(io::Error),
    }

    impl fmt::Display for ZipError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::FileNotFound => f.write_str("file not found in archive"),
                Self::InvalidArchive(message) => write!(f, "invalid zip archive: {message}"),
                Self::Io(error) => write!(f, "zip I/O error: {error}"),
            }
        }
    }

    impl std::error::Error for ZipError {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            match self {
                Self::Io(error) => Some(error),
                _ => None,
            }
        }
    }

    impl From<io::Error> for ZipError {
        fn from(error: io::Error) -> Self {
            Self::Io(error)
        }
    }
}

pub use result::ZipError;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum CompressionMethod {
    #[default]
    Stored,
    Deflated,
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    method: CompressionMethod,
    compressed: Vec<u8>,
    size: u64,
}

pub struct ZipArchive<R> {
    entries: Vec<Entry>,
    _reader: R,
}

impl<R: Read + Seek> ZipArchive<R> {
    pub fn new(mut reader: R) -> Result<Self, ZipError> {
        let len = reader.seek(SeekFrom::End(0))?;
        if len < 22 {
            return Err(ZipError::InvalidArchive("too short".to_owned()));
        }
        let tail_len = len.min(65_557);
        reader.seek(SeekFrom::Start(len - tail_len))?;
        let mut tail = vec![0u8; tail_len as usize];
        reader.read_exact(&mut tail)?;
        let eocd = tail
            .windows(4)
            .rposition(|window| window == b"PK\x05\x06")
            .ok_or_else(|| ZipError::InvalidArchive("missing end of central directory".to_owned()))?;
        let eocd = &tail[eocd..];
        if eocd.len() < 22 {
            return Err(ZipError::InvalidArchive("truncated central directory".to_owned()));
        }
        let count = u16::from_le_bytes([eocd[10], eocd[11]]) as usize;
        let central_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as u64;
        let central_offset =
            u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;
        reader.seek(SeekFrom::Start(central_offset))?;
        let mut central = vec![0u8; central_size as usize];
        reader.read_exact(&mut central)?;
        let mut entries = Vec::with_capacity(count);
        let mut position = 0usize;
        for _ in 0..count {
            if central.len() < position + 46 || &central[position..position + 4] != b"PK\x01\x02" {
                return Err(ZipError::InvalidArchive("bad central header".to_owned()));
            }
            let method = match u16::from_le_bytes([central[position + 10], central[position + 11]]) {
                0 => CompressionMethod::Stored,
                8 => CompressionMethod::Deflated,
                _ => {
                    return Err(ZipError::InvalidArchive(
                        "unsupported compression method".to_owned(),
                    ))
                }
            };
            let compressed_size = u32::from_le_bytes([
                central[position + 20],
                central[position + 21],
                central[position + 22],
                central[position + 23],
            ]) as u64;
            let size = u32::from_le_bytes([
                central[position + 24],
                central[position + 25],
                central[position + 26],
                central[position + 27],
            ]) as u64;
            let name_len =
                u16::from_le_bytes([central[position + 28], central[position + 29]]) as usize;
            let extra_len =
                u16::from_le_bytes([central[position + 30], central[position + 31]]) as usize;
            let comment_len =
                u16::from_le_bytes([central[position + 32], central[position + 33]]) as usize;
            let local_offset = u32::from_le_bytes([
                central[position + 42],
                central[position + 43],
                central[position + 44],
                central[position + 45],
            ]) as u64;
            let name_start = position + 46;
            let name_end = name_start + name_len;
            if central.len() < name_end {
                return Err(ZipError::InvalidArchive("truncated entry name".to_owned()));
            }
            let name = String::from_utf8(central[name_start..name_end].to_vec())
                .map_err(|_| ZipError::InvalidArchive("entry name is not UTF-8".to_owned()))?;
            let compressed = read_entry_data(&mut reader, local_offset, compressed_size)?;
            entries.push(Entry {
                name,
                method,
                compressed,
                size,
            });
            position = name_end + extra_len + comment_len;
        }
        Ok(Self {
            entries,
            _reader: reader,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn index_for_name(&mut self, name: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.name == name)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn by_name(&mut self, name: &str) -> Result<ZipFile<'_, R>, ZipError> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .ok_or(ZipError::FileNotFound)?;
        let data = decompress(entry)?;
        Ok(ZipFile {
            name: entry.name.clone(),
            method: entry.method,
            size: entry.size,
            data: Cursor::new(data),
            _marker: std::marker::PhantomData,
        })
    }

    pub fn file_names(&self) -> impl Iterator<Item = Result<Cow<'_, str>, ZipError>> {
        self.entries
            .iter()
            .map(|entry| Ok(Cow::Borrowed(entry.name.as_str())))
    }
}

fn read_entry_data<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    compressed_size: u64,
) -> Result<Vec<u8>, ZipError> {
    reader.seek(SeekFrom::Start(offset))?;
    let mut header = [0u8; 30];
    reader.read_exact(&mut header)?;
    if &header[..4] != b"PK\x03\x04" {
        return Err(ZipError::InvalidArchive("bad local header".to_owned()));
    }
    let name_len = u16::from_le_bytes([header[26], header[27]]) as u64;
    let extra_len = u16::from_le_bytes([header[28], header[29]]) as u64;
    reader.seek(SeekFrom::Start(offset + 30 + name_len + extra_len))?;
    let mut data = vec![0u8; compressed_size as usize];
    reader.read_exact(&mut data)?;
    Ok(data)
}

fn decompress(entry: &Entry) -> Result<Vec<u8>, ZipError> {
    match entry.method {
        CompressionMethod::Stored => Ok(entry.compressed.clone()),
        CompressionMethod::Deflated => {
            let mut decoder = flate2::read::DeflateDecoder::new(entry.compressed.as_slice());
            let mut output = Vec::with_capacity(entry.size as usize);
            decoder.read_to_end(&mut output)?;
            Ok(output)
        }
    }
}

pub mod read {
    use super::{CompressionMethod, ZipError};
    use std::io::{Cursor, Read};

    pub struct ZipFile<'a, R> {
        pub(crate) name: String,
        pub(crate) method: CompressionMethod,
        pub(crate) size: u64,
        pub(crate) data: Cursor<Vec<u8>>,
        pub(crate) _marker: std::marker::PhantomData<&'a R>,
    }

    impl<R> ZipFile<'_, R> {
        pub fn is_file(&self) -> bool {
            !self.name.ends_with('/')
        }

        pub fn compression(&self) -> CompressionMethod {
            self.method
        }

        pub fn size(&self) -> u64 {
            self.size
        }

        pub fn name(&self) -> &str {
            &self.name
        }
    }

    impl<R> Read for ZipFile<'_, R> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.data.read(buffer)
        }
    }

    pub type ZipResult<T> = Result<T, ZipError>;
}

pub mod write {
    use super::{CompressionMethod, ZipError};
    use std::io::{self, Write};

    #[derive(Clone, Copy, Debug, Default)]
    pub struct SimpleFileOptions {
        pub compression_method: CompressionMethod,
    }

    impl SimpleFileOptions {
        pub fn compression_method(mut self, method: CompressionMethod) -> Self {
            self.compression_method = method;
            self
        }
    }

    pub struct ZipWriter<W> {
        inner: W,
        entries: Vec<(String, Vec<u8>)>,
        current: Option<(String, Vec<u8>)>,
    }

    impl<W: Write + io::Seek> ZipWriter<W> {
        pub fn new(inner: W) -> Self {
            Self {
                inner,
                entries: Vec::new(),
                current: None,
            }
        }

        pub fn start_file(
            &mut self,
            name: impl Into<String>,
            _options: SimpleFileOptions,
        ) -> Result<(), ZipError> {
            self.finish_current();
            self.current = Some((name.into(), Vec::new()));
            Ok(())
        }

        pub fn finish(mut self) -> Result<W, ZipError> {
            self.finish_current();
            let mut central = Vec::new();
            for (name, data) in &self.entries {
                let offset = self.inner.stream_position()?;
                write_local(&mut self.inner, name, data)?;
                write_central(&mut central, name, data, offset)?;
            }
            let central_offset = self.inner.stream_position()?;
            self.inner.write_all(&central)?;
            let central_size = central.len() as u32;
            let count = u16::try_from(self.entries.len())
                .map_err(|_| ZipError::InvalidArchive("too many entries".to_owned()))?;
            let mut eocd = Vec::with_capacity(22);
            eocd.extend_from_slice(b"PK\x05\x06");
            eocd.extend_from_slice(&0u16.to_le_bytes());
            eocd.extend_from_slice(&0u16.to_le_bytes());
            eocd.extend_from_slice(&count.to_le_bytes());
            eocd.extend_from_slice(&count.to_le_bytes());
            eocd.extend_from_slice(&central_size.to_le_bytes());
            eocd.extend_from_slice(&(central_offset as u32).to_le_bytes());
            eocd.extend_from_slice(&0u16.to_le_bytes());
            self.inner.write_all(&eocd)?;
            self.inner.flush()?;
            Ok(self.inner)
        }

        fn finish_current(&mut self) {
            if let Some(entry) = self.current.take() {
                self.entries.push(entry);
            }
        }
    }

    impl<W: Write + io::Seek> Write for ZipWriter<W> {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            match &mut self.current {
                Some((_, data)) => data.write(buffer),
                None => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "start_file must be called before writing",
                )),
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn write_local<W: Write>(writer: &mut W, name: &str, data: &[u8]) -> io::Result<()> {
        let crc = crc32(data);
        writer.write_all(b"PK\x03\x04")?;
        writer.write_all(&20u16.to_le_bytes())?;
        writer.write_all(&0u16.to_le_bytes())?;
        writer.write_all(&0u16.to_le_bytes())?;
        writer.write_all(&0u16.to_le_bytes())?;
        writer.write_all(&0u16.to_le_bytes())?;
        writer.write_all(&crc.to_le_bytes())?;
        writer.write_all(&(data.len() as u32).to_le_bytes())?;
        writer.write_all(&(data.len() as u32).to_le_bytes())?;
        writer.write_all(&(name.len() as u16).to_le_bytes())?;
        writer.write_all(&0u16.to_le_bytes())?;
        writer.write_all(name.as_bytes())?;
        writer.write_all(data)?;
        Ok(())
    }

    fn write_central(
        central: &mut Vec<u8>,
        name: &str,
        data: &[u8],
        offset: u64,
    ) -> io::Result<()> {
        let crc = crc32(data);
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&(offset as u32).to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        Ok(())
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in data {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb88320 & mask);
            }
        }
        !crc
    }
}

pub use read::ZipFile;
pub use write::{SimpleFileOptions, ZipWriter};

impl fmt::Debug for CompressionMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stored => f.write_str("Stored"),
            Self::Deflated => f.write_str("Deflated"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn writer_and_reader_round_trip_stored_entries() {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            writer
                .start_file("a.txt", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"hello").unwrap();
            writer.finish().unwrap();
        }
        let bytes = cursor.into_inner();
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(archive.len(), 1);
        let mut file = archive.by_name("a.txt").unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "hello");
        assert!(matches!(
            archive.by_name("missing"),
            Err(ZipError::FileNotFound)
        ));
    }
}
