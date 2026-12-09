#![allow(clippy::needless_range_loop)]
#[cfg(feature = "http")]
use cog_window::HttpSource;
use cog_window::{Cog, Pixels, RangeSource, Window};
#[cfg(feature = "http")]
use reqwest::blocking::Client;

use crate::annotation::{Annotation, Calibration, Noise};
use crate::catalog::ProductId;
use crate::geocode::{map_grid, Mapping};
#[cfg(feature = "http")]
use crate::http::get_text;
use crate::{Error, MapGrid, Result};

/// Polarisation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pol {
    VV,
    VH,
    HH,
    HV,
}

impl Pol {
    /// `vv`, `vh`, `hh` or `hv`, as in the SAFE file names.
    pub fn lower(self) -> &'static str {
        match self {
            Pol::VV => "vv",
            Pol::VH => "vh",
            Pol::HH => "hh",
            Pol::HV => "hv",
        }
    }
}

struct Band {
    pol: Pol,
    calibration: Calibration,
    noise: Noise,
}

/// An opened GRD product: annotations loaded, pixels read on demand.
pub struct Product {
    pub id: ProductId,
    pub annotation: Annotation,
    #[cfg(feature = "http")]
    client: Option<Client>,
    bands: Vec<Band>,
    /// Remove thermal noise before calibration (default: true).
    pub denoise: bool,
}

/// Paths, inside the product folder, of the XML files that
/// [`Product::from_xml`] needs: `(annotation, [(pol, calibration, noise)])`.
/// Fetch them with [`ProductId::url`]. A missing noise file (very old
/// products) means no noise removal.
pub fn xml_paths(id: &ProductId, pols: &[Pol]) -> (String, Vec<(Pol, String, String)>) {
    let mode = id.name()[4..6].to_ascii_lowercase();
    let first = pols.first().copied().unwrap_or(Pol::VV);
    let ann = format!("annotation/{mode}-{}.xml", first.lower());
    let bands = pols
        .iter()
        .map(|&pol| {
            let p = pol.lower();
            (
                pol,
                format!("annotation/calibration/calibration-{mode}-{p}.xml"),
                format!("annotation/calibration/noise-{mode}-{p}.xml"),
            )
        })
        .collect();
    (ann, bands)
}

impl Product {
    /// A product from the text of its XML files (see [`xml_paths`]), without
    /// any I/O: `bands` gives, per polarisation, the calibration file and
    /// the noise file (`None` if absent).
    pub fn from_xml(
        id: ProductId,
        annotation: &str,
        bands: &[(Pol, &str, Option<&str>)],
    ) -> Result<Self> {
        if bands.is_empty() {
            return Err(Error::Annotation("no polarisation".into()));
        }
        let mut out = Vec::with_capacity(bands.len());
        for &(pol, cal, noise) in bands {
            out.push(Band {
                pol,
                calibration: Calibration::parse(cal)?,
                noise: match noise {
                    Some(t) => Noise::parse(t)?,
                    None => Noise::default(),
                },
            });
        }
        Ok(Product {
            id,
            annotation: Annotation::parse(annotation)?,
            #[cfg(feature = "http")]
            client: None,
            bands: out,
            denoise: true,
        })
    }

    /// Polarisations of the product, in the order of the bands returned by
    /// the geocoding functions.
    pub fn pols(&self) -> Vec<Pol> {
        self.bands.iter().map(|b| b.pol).collect()
    }

    /// Loads the annotation, calibration and noise files (≈ 5 MB in all for
    /// two polarisations) of the requested polarisations.
    #[cfg(feature = "http")]
    pub fn open(client: &Client, id: ProductId, pols: &[Pol]) -> Result<Self> {
        if pols.is_empty() {
            return Err(Error::Annotation("no polarisation".into()));
        }
        let (ann_path, paths) = xml_paths(&id, pols);
        let ann = Annotation::parse(&get_text(client, &id.url(&ann_path))?)?;
        let mut bands = Vec::new();
        for (pol, cal, noi) in paths {
            let calibration = Calibration::parse(&get_text(client, &id.url(&cal))?)?;
            let noise = match get_text(client, &id.url(&noi)) {
                Ok(t) => Noise::parse(&t)?,
                Err(Error::NotFound(_)) => Noise::default(),
                Err(e) => return Err(e),
            };
            bands.push(Band {
                pol,
                calibration,
                noise,
            });
        }
        Ok(Product {
            id,
            annotation: ann,
            client: Some(client.clone()),
            bands,
            denoise: true,
        })
    }

    /// Share (0-1) of the grid that falls inside the image, from a 9 × 9
    /// sample of the grid (terrain ignored).
    pub fn coverage(&self, grid: &MapGrid) -> f64 {
        let g = &self.annotation.grid;
        let (nl, ns) = (self.annotation.lines as f64, self.annotation.samples as f64);
        let mut n = 0;
        let mut guess = None;
        for i in 0..9 {
            for j in 0..9 {
                let (lon, lat) = grid.lonlat(
                    (j as f64 + 0.5) / 9.0 * grid.width as f64,
                    (i as f64 + 0.5) / 9.0 * grid.height as f64,
                );
                if let Some((l, p)) = g.inverse(lon, lat, guess) {
                    guess = Some((l, p));
                    if l >= 0.0 && l < nl && p >= 0.0 && p < ns {
                        n += 1;
                    }
                }
            }
        }
        n as f64 / 81.0
    }

    /// Radar positions of the grid pixels (terrain-corrected with `heights`).
    pub fn mapping(&self, grid: &MapGrid, heights: &[f32]) -> Mapping {
        map_grid(
            &self.annotation.grid,
            grid,
            heights,
            self.annotation.range_spacing,
        )
    }

    /// γ⁰ (linear power) of each opened polarisation on `grid`, `NaN` outside
    /// the image. Multilooked by a box filter of about the grid resolution.
    /// `heights`: ellipsoidal terrain heights of the grid pixels (see
    /// [`crate::dem`]); pass zeros to ignore terrain.
    #[cfg(feature = "http")]
    pub fn geocode(&self, grid: &MapGrid, heights: &[f32]) -> Result<Vec<Vec<f32>>> {
        let m = self.mapping(grid, heights);
        self.geocode_with(grid, &m)
    }

    /// Same as [`Product::geocode`], with a mapping computed beforehand.
    /// Products made by [`Product::from_xml`] have no HTTP client: use
    /// [`Product::geocode_from`].
    #[cfg(feature = "http")]
    pub fn geocode_with(&self, grid: &MapGrid, m: &Mapping) -> Result<Vec<Vec<f32>>> {
        let client = self
            .client
            .clone()
            .ok_or_else(|| Error::Annotation("no HTTP client: use geocode_from".into()))?;
        self.geocode_from(grid, m, |url| {
            HttpSource::with_client(client.clone(), url.to_string())
        })
    }

    /// Same as [`Product::geocode_with`], reading the measurement GeoTIFFs
    /// through sources that `open` returns for their URLs (sans-IO: an
    /// in-memory cache, an async bridge…). Only the window that covers the
    /// grid is read.
    pub fn geocode_from<S: RangeSource>(
        &self,
        grid: &MapGrid,
        m: &Mapping,
        open: impl Fn(&str) -> S,
    ) -> Result<Vec<Vec<f32>>> {
        let a = &self.annotation;
        let n = grid.width * grid.height;
        let look = (grid.res / a.range_spacing).round().max(1.0) as i64;
        let (mut l0, mut l1, mut p0, mut p1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for i in 0..n {
            if m.line[i].is_finite() {
                l0 = l0.min(m.line[i]);
                l1 = l1.max(m.line[i]);
                p0 = p0.min(m.pixel[i]);
                p1 = p1.max(m.pixel[i]);
            }
        }
        let empty = || vec![vec![f32::NAN; n]; self.bands.len()];
        if l0 > l1 {
            return Ok(empty());
        }
        let margin = look + 2;
        let wl0 = (l0.floor() as i64 - margin).max(0);
        let wl1 = (l1.ceil() as i64 + margin).min(a.lines as i64 - 1);
        let wp0 = (p0.floor() as i64 - margin).max(0);
        let wp1 = (p1.ceil() as i64 + margin).min(a.samples as i64 - 1);
        if wl0 > wl1 || wp0 > wp1 {
            return Ok(empty());
        }
        let (ww, wh) = ((wp1 - wp0 + 1) as usize, (wl1 - wl0 + 1) as usize);
        let mode = self.id.name()[4..6].to_ascii_lowercase();
        let mut out = Vec::with_capacity(self.bands.len());
        for b in &self.bands {
            let url = self
                .id
                .url(&format!("measurement/{mode}-{}.tiff", b.pol.lower()));
            let mut cog = Cog::open(open(&url))?;
            let ras = cog.read_window(Window::new(wp0, wl0, ww, wh))?;
            let dn: Vec<f64> = match ras.data {
                Pixels::U16(v) => v.into_iter().map(f64::from).collect(),
                p => p.to_f64(),
            };
            // Calibration and noise removal, row by row.
            let mut img = vec![f32::NAN; ww * wh];
            let mut cal = vec![0.0; ww];
            let mut noi = vec![0.0; ww];
            for r in 0..wh {
                let line = wl0 as usize + r;
                b.calibration
                    .gamma
                    .fill_row(line as f64, wp0 as usize, &mut cal);
                if self.denoise {
                    b.noise.fill_row(line, wp0 as usize, &mut noi);
                } else {
                    noi.fill(0.0);
                }
                for c in 0..ww {
                    let d = dn[r * ww + c];
                    if d > 0.0 {
                        let v = ((d * d - noi[c]) / (cal[c] * cal[c])).max(1e-5);
                        img[r * ww + c] = v as f32;
                    }
                }
            }
            let img = box_filter(&img, ww, wh, look as usize);
            let mut g = vec![f32::NAN; n];
            for i in 0..n {
                if !m.line[i].is_finite() {
                    continue;
                }
                let y = m.line[i] as f64 - wl0 as f64;
                let x = m.pixel[i] as f64 - wp0 as f64;
                g[i] = bilinear(&img, ww, wh, x, y);
            }
            out.push(g);
        }
        Ok(out)
    }
}

/// NaN-aware box mean of size `k` (centred; even sizes lean to the top-left).
fn box_filter(img: &[f32], w: usize, h: usize, k: usize) -> Vec<f32> {
    if k <= 1 {
        return img.to_vec();
    }
    let lo = (k as i64 - 1) / 2;
    let hi = k as i64 / 2;
    // Separable: rows then columns, with sums and counts.
    let mut s1 = vec![0f32; w * h];
    let mut c1 = vec![0u16; w * h];
    for r in 0..h {
        for c in 0..w {
            let (mut s, mut n) = (0f32, 0u16);
            for d in -lo..=hi {
                let x = c as i64 + d;
                if x >= 0 && (x as usize) < w {
                    let v = img[r * w + x as usize];
                    if v.is_finite() {
                        s += v;
                        n += 1;
                    }
                }
            }
            s1[r * w + c] = s;
            c1[r * w + c] = n;
        }
    }
    let mut out = vec![f32::NAN; w * h];
    for r in 0..h {
        for c in 0..w {
            let (mut s, mut n) = (0f32, 0u16);
            for d in -lo..=hi {
                let y = r as i64 + d;
                if y >= 0 && (y as usize) < h {
                    s += s1[y as usize * w + c];
                    n += c1[y as usize * w + c];
                }
            }
            if n as usize * 2 >= k * k {
                out[r * w + c] = s / n as f32;
            }
        }
    }
    out
}

/// Bilinear sample at pixel-centre coordinates `(x, y)`; NaN neighbours are
/// skipped (weights renormalised).
fn bilinear(img: &[f32], w: usize, h: usize, x: f64, y: f64) -> f32 {
    if x < -0.5 || y < -0.5 || x > w as f64 - 0.5 || y > h as f64 - 0.5 {
        return f32::NAN;
    }
    let (x, y) = (x.clamp(0.0, (w - 1) as f64), y.clamp(0.0, (h - 1) as f64));
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (u, v) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let mut s = 0f32;
    let mut ws = 0f32;
    for (xx, yy, wt) in [
        (x0, y0, (1.0 - u) * (1.0 - v)),
        (x1, y0, u * (1.0 - v)),
        (x0, y1, (1.0 - u) * v),
        (x1, y1, u * v),
    ] {
        let val = img[yy * w + xx];
        if val.is_finite() && wt > 0.0 {
            s += wt * val;
            ws += wt;
        }
    }
    if ws > 0.25 {
        s / ws
    } else {
        f32::NAN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_and_bilinear() {
        let img = vec![1.0, 1.0, 3.0, 3.0, 1.0, 1.0, 3.0, 3.0];
        let b = box_filter(&img, 4, 2, 2);
        assert_eq!(b[0], 1.0);
        assert_eq!(b[1], 2.0);
        assert_eq!(bilinear(&img, 4, 2, 1.5, 0.0), 2.0);
        assert!(bilinear(&img, 4, 2, 5.0, 0.0).is_nan());
    }
}
