//! MGRS 100 km grid square of a WGS84 point, e.g. `"30TXQ"`.
//!
//! This is the identifier of the Sentinel-2 tiles (Sentinel-2 L1C/L2A
//! products are cut on the MGRS 100 km grid), so it tells you which tile to
//! fetch for a given longitude/latitude.
//!
//! ```
//! assert_eq!(mgrs_tile::tile_id(2.35, 48.85).unwrap(), "31UDQ"); // Paris
//! let t = mgrs_tile::Tile::from_lon_lat(-0.5, 44.5).unwrap();
//! assert_eq!((t.zone, t.band, t.column, t.row), (30, 'T', 'X', 'Q'));
//! assert_eq!(t.utm_epsg(), 32630);
//! ```
//!
//! UTM zone exceptions (south-west Norway, Svalbard) are handled. Polar
//! regions (UPS, latitude below −80° or above 84°) are out of scope.
//! Sentinel-2 tiles overlap their neighbours by about 10 km: a point near a
//! tile edge is also covered by the adjacent tile.

use std::fmt;

const BANDS: &[u8] = b"CDEFGHJKLMNPQRSTUVWX";
const COLUMNS: [&[u8]; 3] = [b"ABCDEFGH", b"JKLMNPQR", b"STUVWXYZ"];
const ROWS: &[u8] = b"ABCDEFGHJKLMNPQRSTUV";

/// Error for points outside the UTM/MGRS domain or with invalid coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// Latitude outside [−80°, 84°] (polar UPS grid not supported).
    LatitudeOutOfRange(f64),
    /// Longitude outside [−180°, 180°] or not finite.
    InvalidLongitude(f64),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::LatitudeOutOfRange(l) => {
                write!(f, "latitude {l} outside the MGRS/UTM range [-80, 84]")
            }
            Error::InvalidLongitude(l) => write!(f, "invalid longitude {l}"),
        }
    }
}

impl std::error::Error for Error {}

/// An MGRS 100 km grid square.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
    /// UTM zone, 1 to 60.
    pub zone: u8,
    /// Latitude band letter, C to X.
    pub band: char,
    /// 100 km column letter.
    pub column: char,
    /// 100 km row letter.
    pub row: char,
}

impl Tile {
    /// The grid square containing the point (longitude, latitude in degrees, WGS84).
    pub fn from_lon_lat(lon: f64, lat: f64) -> Result<Self, Error> {
        if !lat.is_finite() || !(-80.0..=84.0).contains(&lat) {
            return Err(Error::LatitudeOutOfRange(lat));
        }
        if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
            return Err(Error::InvalidLongitude(lon));
        }
        let lon = if lon == 180.0 { -180.0 } else { lon };
        let zone = utm::lat_lon_to_zone_number(lat, lon);
        let band = BANDS[(((lat + 80.0) / 8.0).floor() as usize).min(BANDS.len() - 1)] as char;
        let (mut northing, easting, _) = utm::to_utm_wgs84(lat, lon, zone);
        // The `utm` crate adds the southern false northing at latitude 0 too.
        if lat >= 0.0 && northing >= 10_000_000.0 {
            northing -= 10_000_000.0;
        }
        let set = (zone as usize - 1) % 3;
        let column = COLUMNS[set][((easting / 100_000.0).floor() as usize).clamp(1, 8) - 1] as char;
        let offset = if zone % 2 == 0 { 5 } else { 0 };
        let row = ROWS[((northing / 100_000.0).floor() as usize + offset) % 20] as char;
        Ok(Tile {
            zone,
            band,
            column,
            row,
        })
    }

    /// EPSG code of the UTM zone of this square (WGS84 / UTM, 326xx north, 327xx south).
    pub fn utm_epsg(&self) -> u32 {
        let north = self.band >= 'N';
        (if north { 32600 } else { 32700 }) + self.zone as u32
    }
}

impl fmt::Display for Tile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:02}{}{}{}",
            self.zone, self.band, self.column, self.row
        )
    }
}

/// Shortcut for `Tile::from_lon_lat(lon, lat)?.to_string()`.
pub fn tile_id(lon: f64, lat: f64) -> Result<String, Error> {
    Tile::from_lon_lat(lon, lat).map(|t| t.to_string())
}
