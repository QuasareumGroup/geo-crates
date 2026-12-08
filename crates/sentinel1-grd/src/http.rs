use reqwest::blocking::Client;
use reqwest::StatusCode;

use crate::{Error, Result};

/// GET with retries; 404 → `Error::NotFound`.
pub(crate) fn get_bytes(client: &Client, url: &str) -> Result<Vec<u8>> {
    let mut last = None;
    for attempt in 0..5u64 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(400 * attempt * attempt));
        }
        match client.get(url).send() {
            Ok(r) if r.status() == StatusCode::NOT_FOUND => {
                return Err(Error::NotFound(url.to_string()))
            }
            Ok(r) => match r.error_for_status().and_then(|r| r.bytes()) {
                Ok(b) => return Ok(b.to_vec()),
                Err(e) => last = Some(e),
            },
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap().into())
}

pub(crate) fn get_text(client: &Client, url: &str) -> Result<String> {
    let b = get_bytes(client, url)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}
