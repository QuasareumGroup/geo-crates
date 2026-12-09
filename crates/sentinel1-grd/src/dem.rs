//! Terrain heights from the Copernicus DEM GLO-30 (open AWS bucket
//! `copernicus-dem-30m`, 1° × 1° Cloud Optimized GeoTIFFs).
//!
//! The DEM gives heights above the EGM2008 geoid; Sentinel-1 annotations use
//! the WGS84 ellipsoid. Pass the local geoid undulation `N` (≈ 44-55 m over
//! France, 49 m is within ±6 m everywhere there) so that `h = H + N`. An error
//! of 6 m moves a pixel by about 0.8 m / tan θ per metre, i.e. well under one
//! 10 m pixel.

#[cfg(feature = "http")]
use cog_window::HttpSource;
use cog_window::{Cog, Pixels, RangeSource, Window};
#[cfg(feature = "http")]
use reqwest::blocking::Client;

use crate::{MapGrid, Result};

pub const BUCKET: &str = "https://copernicus-dem-30m.s3.amazonaws.com";

fn tile_name(lat: i32, lon: i32) -> String {
    let ns = if lat >= 0 { 'N' } else { 'S' };
    let ew = if lon >= 0 { 'E' } else { 'W' };
    format!(
        "Copernicus_DSM_COG_10_{ns}{:02}_00_{ew}{:03}_00_DEM",
        lat.abs(),
        lon.abs()
    )
}

/// Ellipsoidal heights (metres) of the pixel centres of `grid`, bilinear.
/// Sea tiles (absent from the bucket) give `geoid_undulation`.
#[cfg(feature = "http")]
pub fn copernicus_heights(
    client: &Client,
    grid: &MapGrid,
    geoid_undulation: f32,
) -> Result<Vec<f32>> {
    heights_from(grid, geoid_undulation, |url| {
        HttpSource::with_client(client.clone(), url.to_string())
    })
}

/// URLs of the DEM tiles that cover `grid` (some may not exist: sea).
pub fn tile_urls(grid: &MapGrid) -> Vec<String> {
    let (lon0, lat0, lon1, lat1) = grid.bounds();
    let mut out = vec![];
    for tlat in lat0.floor() as i32..=lat1.floor() as i32 {
        for tlon in lon0.floor() as i32..=lon1.floor() as i32 {
            let name = tile_name(tlat, tlon);
            out.push(format!("{BUCKET}/{name}/{name}.tif"));
        }
    }
    out
}

/// Same as [`copernicus_heights`], reading the DEM tiles through sources
/// that `open` returns for their URLs (sans-IO). A tile whose header cannot
/// be read counts as sea: a source that fails for another reason must be
/// told apart by the caller.
pub fn heights_from<S: RangeSource>(
    grid: &MapGrid,
    geoid_undulation: f32,
    open: impl Fn(&str) -> S,
) -> Result<Vec<f32>> {
    let (w, h) = (grid.width, grid.height);
    let mut ll = Vec::with_capacity(w * h);
    for r in 0..h {
        for c in 0..w {
            ll.push(grid.lonlat(c as f64 + 0.5, r as f64 + 0.5));
        }
    }
    let mut out = vec![0f32; w * h];
    let (lon0, lat0, lon1, lat1) = grid.bounds();
    for tlat in lat0.floor() as i32..=lat1.floor() as i32 {
        for tlon in lon0.floor() as i32..=lon1.floor() as i32 {
            let name = tile_name(tlat, tlon);
            let url = format!("{BUCKET}/{name}/{name}.tif");
            let mut cog = match Cog::open(open(&url)) {
                Ok(c) => c,
                Err(_) => continue, // sea: no tile
            };
            let Some(gt) = cog.geo_transform() else {
                continue;
            };
            // Window of the tile covering the grid (+1 pixel margin).
            let inside: Vec<usize> = (0..ll.len())
                .filter(|&i| ll[i].1.floor() as i32 == tlat && ll[i].0.floor() as i32 == tlon)
                .collect();
            if inside.is_empty() {
                continue;
            }
            let to_px =
                |lon: f64, lat: f64| ((lon - gt[0]) / gt[1] - 0.5, (lat - gt[3]) / gt[5] - 0.5);
            let (mut c0, mut r0, mut c1, mut r1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for &i in &inside {
                let (c, r) = to_px(ll[i].0, ll[i].1);
                c0 = c0.min(c);
                r0 = r0.min(r);
                c1 = c1.max(c);
                r1 = r1.max(r);
            }
            let (wc, wr) = (c0.floor() as i64 - 1, r0.floor() as i64 - 1);
            let (ww, wh) = (
                (c1.ceil() as i64 - wc + 2) as usize,
                (r1.ceil() as i64 - wr + 2) as usize,
            );
            let ras = cog.read_window(Window::new(wc, wr, ww, wh))?;
            let v: Vec<f32> = match ras.data {
                Pixels::F32(v) => v,
                p => p.to_f64().into_iter().map(|x| x as f32).collect(),
            };
            for &i in &inside {
                let (c, r) = to_px(ll[i].0, ll[i].1);
                let (x, y) = (c - wc as f64, r - wr as f64);
                let (xi, yi) = (x.floor() as usize, y.floor() as usize);
                let (u, t) = ((x - xi as f64) as f32, (y - yi as f64) as f32);
                let at = |a: usize, b: usize| v[(b.min(wh - 1)) * ww + a.min(ww - 1)];
                let z = (1.0 - t) * ((1.0 - u) * at(xi, yi) + u * at(xi + 1, yi))
                    + t * ((1.0 - u) * at(xi, yi + 1) + u * at(xi + 1, yi + 1));
                out[i] = z;
            }
        }
    }
    for z in &mut out {
        *z += geoid_undulation;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(
            super::tile_name(44, -1),
            "Copernicus_DSM_COG_10_N44_00_W001_00_DEM"
        );
        assert_eq!(
            super::tile_name(48, 6),
            "Copernicus_DSM_COG_10_N48_00_E006_00_DEM"
        );
    }
}
