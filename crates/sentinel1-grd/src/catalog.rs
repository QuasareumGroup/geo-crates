//! Finding products in the open bucket `sentinel-s1-l1c`.
//!
//! Layout: `GRD/{year}/{month}/{day}/{mode}/{polarisation}/{product}/`, with
//! unpadded month and day. Each product folder holds `productInfo.json`
//! (footprint), `manifest.safe`, `annotation/` and `measurement/`.
//! Listing is plain S3 `ListObjectsV2`: no catalogue API is needed.

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};

use crate::http::{get_bytes, get_text};
use crate::{Error, Result};

pub const BUCKET: &str = "https://sentinel-s1-l1c.s3.eu-central-1.amazonaws.com";

/// A product folder of the bucket, e.g.
/// `GRD/2022/7/1/IW/DV/S1A_IW_GRDH_1SDV_20220701T004659_20220701T004728_043900_053D9E_9394`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProductId {
    pub prefix: String,
}

impl ProductId {
    /// From a bucket prefix (trailing slash optional). `None` if the folder
    /// name is not a Sentinel-1 product name.
    pub fn parse(prefix: &str) -> Option<Self> {
        let prefix = prefix.trim_end_matches('/').to_string();
        let id = ProductId { prefix };
        let n = id.name();
        let ok = n.len() >= 67
            && n.starts_with("S1")
            && n.as_bytes()[16] == b'_'
            && n.as_bytes()[41] == b'T'
            && n[49..55].bytes().all(|b| b.is_ascii_digit());
        ok.then_some(id)
    }
    /// Product name, e.g. `S1A_IW_GRDH_1SDV_20220701T004659_…`.
    pub fn name(&self) -> &str {
        self.prefix.rsplit('/').next().unwrap_or("")
    }
    /// `S1A`, `S1B`, `S1C`, `S1D`.
    pub fn mission(&self) -> &str {
        &self.name()[..3]
    }
    /// Sensing start, `YYYYMMDDTHHMMSS` (UTC).
    pub fn start(&self) -> &str {
        &self.name()[17..32]
    }
    /// Sensing stop, `YYYYMMDDTHHMMSS` (UTC).
    pub fn stop(&self) -> &str {
        &self.name()[33..48]
    }
    /// `YYYY-MM-DD` of the sensing start.
    pub fn date(&self) -> String {
        let s = self.start();
        format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..8])
    }
    /// Seconds since 00:00 UTC of the sensing start.
    pub fn start_seconds_of_day(&self) -> u32 {
        let s = &self.start()[9..];
        let p = |a: usize| s[a..a + 2].parse::<u32>().unwrap_or(0);
        p(0) * 3600 + p(2) * 60 + p(4)
    }
    pub fn absolute_orbit(&self) -> u32 {
        self.name()[49..55].parse().unwrap_or(0)
    }
    /// Relative orbit (track), 1-175, from the absolute orbit for S1A and
    /// S1B. `None` for other units: use [`relative_orbit_from_manifest`].
    pub fn relative_orbit(&self) -> Option<u32> {
        let a = self.absolute_orbit() as i64;
        let off = match self.mission() {
            "S1A" => 73,
            "S1B" => 27,
            _ => return None,
        };
        Some(((a - off).rem_euclid(175) + 1) as u32)
    }
    /// URL of a file of the product, e.g. `annotation/iw-vv.xml`.
    pub fn url(&self, path: &str) -> String {
        format!("{BUCKET}/{}/{path}", self.prefix)
    }
}

/// Products of one day, for a mode (`IW`) and polarisation (`DV` = VV+VH).
pub fn list_day_mode(
    client: &Client,
    year: i32,
    month: u32,
    day: u32,
    mode: &str,
    pol: &str,
) -> Result<Vec<ProductId>> {
    let prefix = format!("GRD/{year}/{month}/{day}/{mode}/{pol}/");
    let mut out = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut url = format!("{BUCKET}/?list-type=2&delimiter=/&prefix={prefix}");
        if let Some(t) = &token {
            url.push_str("&continuation-token=");
            url.push_str(&encode(t));
        }
        let xml = get_text(client, &url)?;
        let doc = roxmltree::Document::parse(&xml)?;
        for n in doc
            .descendants()
            .filter(|n| n.has_tag_name("CommonPrefixes"))
        {
            if let Some(p) = n
                .children()
                .find(|c| c.has_tag_name("Prefix"))
                .and_then(|c| c.text())
            {
                if let Some(id) = ProductId::parse(p) {
                    out.push(id);
                }
            }
        }
        token = doc
            .descendants()
            .find(|n| n.has_tag_name("NextContinuationToken"))
            .and_then(|n| n.text())
            .map(str::to_string);
        if token.is_none() {
            return Ok(out);
        }
    }
}

/// Interferometric Wide swath, dual polarisation VV+VH: the default
/// acquisition mode over land.
pub fn list_day(client: &Client, year: i32, month: u32, day: u32) -> Result<Vec<ProductId>> {
    list_day_mode(client, year, month, day, "IW", "DV")
}

/// Footprint (outer ring, `(lon, lat)`), from `productInfo.json`.
pub fn footprint(client: &Client, id: &ProductId) -> Result<Vec<(f64, f64)>> {
    let v: serde_json::Value =
        serde_json::from_slice(&get_bytes(client, &id.url("productInfo.json"))?)?;
    let fp = &v["footprint"];
    let ring = match fp["type"].as_str() {
        Some("MultiPolygon") => &fp["coordinates"][0][0],
        _ => &fp["coordinates"][0],
    };
    let pts: Vec<(f64, f64)> = ring
        .as_array()
        .ok_or_else(|| Error::Annotation("footprint".into()))?
        .iter()
        .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
        .collect();
    Ok(pts)
}

/// Relative orbit read from `manifest.safe` (works for every unit).
pub fn relative_orbit_from_manifest(client: &Client, id: &ProductId) -> Result<u32> {
    let t = get_text(client, &id.url("manifest.safe"))?;
    let k = t
        .find("relativeOrbitNumber")
        .ok_or_else(|| Error::Annotation("relativeOrbitNumber".into()))?;
    let rest = &t[k..];
    let a = rest.find('>').map(|i| i + 1).unwrap_or(0);
    let b = rest[a..].find('<').unwrap_or(0);
    rest[a..a + b]
        .trim()
        .parse()
        .map_err(|_| Error::Annotation("relativeOrbitNumber".into()))
}

/// Ray casting point-in-polygon on `(lon, lat)`.
pub fn contains(ring: &[(f64, f64)], lon: f64, lat: f64) -> bool {
    let mut inside = false;
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = ring[i];
        let (xj, yj) = ring[j];
        if ((yi > lat) != (yj > lat)) && (lon < (xj - xi) * (lat - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_name() {
        let id = ProductId::parse(
            "GRD/2022/7/1/IW/DV/S1A_IW_GRDH_1SDV_20220701T004659_20220701T004728_043900_053D9E_9394/",
        )
        .unwrap();
        assert_eq!(id.mission(), "S1A");
        assert_eq!(id.date(), "2022-07-01");
        assert_eq!(id.absolute_orbit(), 43900);
        assert_eq!(id.relative_orbit(), Some(78));
        assert_eq!(id.start_seconds_of_day(), 46 * 60 + 59);
        // S1B, orbit 30000 → track (30000 - 27) mod 175 + 1
        let b = ProductId::parse("GRD/2021/12/1/IW/DV/S1B_IW_GRDH_1SDV_20211201T060000_20211201T060025_030000_0393B4_ABCD").unwrap();
        assert_eq!(b.relative_orbit(), Some((30000 - 27) % 175 + 1));
        assert!(ProductId::parse("GRD/2021/12/1/IW/DV/README").is_none());
    }

    #[test]
    fn polygon() {
        let sq = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)];
        assert!(contains(&sq, 0.5, 0.5));
        assert!(!contains(&sq, 1.5, 0.5));
    }
}
