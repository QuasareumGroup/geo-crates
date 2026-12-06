//! Byte sources: where the COG bytes come from.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

/// Anything that can return a byte range of a file.
///
/// Implement it to read COGs from object stores, caches or custom transports.
pub trait RangeSource: Send + Sync {
    /// Returns the bytes `[start, start + len)`. May return fewer bytes at end of file.
    fn read_range(&self, start: u64, len: u64) -> io::Result<Vec<u8>>;
    /// A human-readable name (path or URL), used in error messages.
    fn name(&self) -> &str;
}

/// A local file.
pub struct FileSource {
    path: String,
    file: Mutex<File>,
}

impl FileSource {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Ok(Self {
            path: path.as_ref().display().to_string(),
            file: Mutex::new(File::open(path)?),
        })
    }
}

impl RangeSource for FileSource {
    fn read_range(&self, start: u64, len: u64) -> io::Result<Vec<u8>> {
        let mut f = self.file.lock().unwrap_or_else(|e| e.into_inner());
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::with_capacity(len as usize);
        f.by_ref().take(len).read_to_end(&mut buf)?;
        Ok(buf)
    }
    fn name(&self) -> &str {
        &self.path
    }
}

/// A remote file read with HTTP `Range` requests (S3, GCS, Azure, any static server).
#[cfg(feature = "http")]
pub struct HttpSource {
    client: reqwest::blocking::Client,
    url: String,
    retries: u32,
}

#[cfg(feature = "http")]
impl HttpSource {
    /// Uses a new client. Prefer [`HttpSource::with_client`] to share connections.
    pub fn new(url: impl Into<String>) -> Self {
        Self::with_client(reqwest::blocking::Client::new(), url)
    }
    /// Shares an existing client (connection pool, proxy and TLS settings).
    pub fn with_client(client: reqwest::blocking::Client, url: impl Into<String>) -> Self {
        Self {
            client,
            url: url.into(),
            retries: 3,
        }
    }
    /// Number of retries on network errors (default 3, with linear back-off).
    pub fn retries(mut self, n: u32) -> Self {
        self.retries = n;
        self
    }
}

#[cfg(feature = "http")]
impl RangeSource for HttpSource {
    fn read_range(&self, start: u64, len: u64) -> io::Result<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut last = String::new();
        for attempt in 0..=self.retries {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(500 * attempt as u64));
            }
            let r = self
                .client
                .get(&self.url)
                .header(
                    reqwest::header::RANGE,
                    format!("bytes={}-{}", start, start + len - 1),
                )
                .send()
                .and_then(|r| r.error_for_status());
            match r {
                Ok(resp) => {
                    let full = resp.status() == reqwest::StatusCode::OK;
                    match resp.bytes() {
                        // A server that ignores Range returns the whole file.
                        Ok(b) if full => {
                            let s = (start as usize).min(b.len());
                            let e = ((start + len) as usize).min(b.len());
                            return Ok(b[s..e].to_vec());
                        }
                        Ok(b) => return Ok(b.to_vec()),
                        Err(e) => last = e.to_string(),
                    }
                }
                Err(e) if e.status().is_some_and(|s| s.is_client_error()) => {
                    return Err(io::Error::other(format!("{}: {e}", self.url)));
                }
                Err(e) => last = e.to_string(),
            }
        }
        Err(io::Error::other(format!("{}: {last}", self.url)))
    }
    fn name(&self) -> &str {
        &self.url
    }
}
