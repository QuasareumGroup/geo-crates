//! From map coordinates to radar (line, pixel) positions.

use crate::annotation::GeoGridPoints;

/// A north-up UTM grid (WGS84). `(x0, y0)` is the upper-left corner of the
/// upper-left pixel; `res` is the pixel size in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapGrid {
    pub zone: u8,
    pub north: bool,
    pub x0: f64,
    pub y0: f64,
    pub res: f64,
    pub width: usize,
    pub height: usize,
}

impl MapGrid {
    /// `(lon, lat)` in degrees of a position in pixel units (pixel centres
    /// are at `col + 0.5`, `row + 0.5`).
    pub fn lonlat(&self, col: f64, row: f64) -> (f64, f64) {
        let e = self.x0 + col * self.res;
        let n = self.y0 - row * self.res;
        let letter = if self.north { 'N' } else { 'C' };
        let (lat, lon) =
            utm::wsg84_utm_to_lat_lon(e, n, self.zone, letter).unwrap_or((f64::NAN, f64::NAN));
        (lon, lat)
    }
    /// `(lon_min, lat_min, lon_max, lat_max)` of the grid.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let mut b = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        let (w, h) = (self.width as f64, self.height as f64);
        for k in 0..=8 {
            let t = k as f64 / 8.0;
            for (c, r) in [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)] {
                let (lon, lat) = self.lonlat(c, r);
                b = (b.0.min(lon), b.1.min(lat), b.2.max(lon), b.3.max(lat));
            }
        }
        b
    }
}

/// Values interpolated from the geolocation grid at a radar position.
#[derive(Debug, Clone, Copy)]
pub struct GridSample {
    pub lat: f64,
    pub lon: f64,
    pub height: f64,
    pub incidence: f64,
}

impl GeoGridPoints {
    fn cell(v: &[f64], x: f64) -> (usize, f64) {
        let n = v.len();
        let k = v.partition_point(|&a| a <= x).clamp(1, n - 1) - 1;
        (k, (x - v[k]) / (v[k + 1] - v[k]))
    }

    /// Bilinear interpolation (linear extrapolation outside the grid).
    pub fn forward(&self, line: f64, pixel: f64) -> GridSample {
        let np = self.pixels.len();
        let (i, u) = Self::cell(&self.lines, line);
        let (j, v) = Self::cell(&self.pixels, pixel);
        let f = |a: &[f64]| {
            let (p00, p01) = (a[i * np + j], a[i * np + j + 1]);
            let (p10, p11) = (a[(i + 1) * np + j], a[(i + 1) * np + j + 1]);
            (1.0 - u) * ((1.0 - v) * p00 + v * p01) + u * ((1.0 - v) * p10 + v * p11)
        };
        GridSample {
            lat: f(&self.lat),
            lon: f(&self.lon),
            height: f(&self.height),
            incidence: f(&self.incidence),
        }
    }

    /// Radar position `(line, pixel)` of `(lon, lat)` on the grid surface,
    /// by Newton iterations from `guess` (or from the grid centre).
    pub fn inverse(&self, lon: f64, lat: f64, guess: Option<(f64, f64)>) -> Option<(f64, f64)> {
        let (mut l, mut p) = guess.unwrap_or((
            0.5 * (self.lines[0] + self.lines[self.lines.len() - 1]),
            0.5 * (self.pixels[0] + self.pixels[self.pixels.len() - 1]),
        ));
        let (dl, dp) = (1.0, 1.0);
        for _ in 0..30 {
            let s = self.forward(l, p);
            let (ex, ey) = (lon - s.lon, lat - s.lat);
            let sl = self.forward(l + dl, p);
            let sp = self.forward(l, p + dp);
            // Jacobian d(lon, lat) / d(line, pixel)
            let (a, b) = ((sl.lon - s.lon) / dl, (sp.lon - s.lon) / dp);
            let (c, d) = ((sl.lat - s.lat) / dl, (sp.lat - s.lat) / dp);
            let det = a * d - b * c;
            if det == 0.0 || !det.is_finite() {
                return None;
            }
            let step_l = (d * ex - b * ey) / det;
            let step_p = (-c * ex + a * ey) / det;
            l += step_l;
            p += step_p;
            if step_l.abs() < 1e-3 && step_p.abs() < 1e-3 {
                return Some((l, p));
            }
        }
        None
    }
}

/// Radar positions of every pixel of a map grid, with terrain correction.
#[derive(Debug, Clone)]
pub struct Mapping {
    /// Row-major, `NaN` where the inversion failed.
    pub line: Vec<f32>,
    pub pixel: Vec<f32>,
}

/// Lattice step (map pixels) of the exact inversion; positions in between are
/// bilinearly interpolated (the mapping is smooth at this scale).
const STEP: usize = 8;

/// Maps every pixel of `grid` to (line, pixel), shifting in range by
/// `(h − h_grid) / (tan θ · range_spacing)` for the terrain height `h`
/// (ellipsoidal, metres; `heights` is row-major on `grid`). Elevated
/// terrain is seen closer to the sensor, i.e. at a smaller pixel index.
pub fn map_grid(g: &GeoGridPoints, grid: &MapGrid, heights: &[f32], range_spacing: f64) -> Mapping {
    let (w, h) = (grid.width, grid.height);
    let (lw, lh) = (w.div_ceil(STEP) + 1, h.div_ceil(STEP) + 1);
    let mut lat_nodes = vec![[f64::NAN; 4]; lw * lh];
    let mut guess = None;
    for r in 0..lh {
        for c in 0..lw {
            let (col, row) = (((c * STEP).min(w)) as f64, ((r * STEP).min(h)) as f64);
            // Grid node at pixel corners; we sample pixel centres below.
            let (lon, lat) = grid.lonlat(col, row);
            if let Some((l, p)) = g.inverse(lon, lat, guess) {
                let s = g.forward(l, p);
                lat_nodes[r * lw + c] = [l, p, s.height, s.incidence.to_radians().tan()];
                guess = Some((l, p));
            }
        }
    }
    let mut line = vec![f32::NAN; w * h];
    let mut pixel = vec![f32::NAN; w * h];
    for row in 0..h {
        let fr = (row as f64 + 0.5) / STEP as f64;
        let r0 = (fr.floor() as usize).min(lh - 2);
        let v = fr - r0 as f64;
        for col in 0..w {
            let fc = (col as f64 + 0.5) / STEP as f64;
            let c0 = (fc.floor() as usize).min(lw - 2);
            let u = fc - c0 as f64;
            let n00 = lat_nodes[r0 * lw + c0];
            let n01 = lat_nodes[r0 * lw + c0 + 1];
            let n10 = lat_nodes[(r0 + 1) * lw + c0];
            let n11 = lat_nodes[(r0 + 1) * lw + c0 + 1];
            let f = |k: usize| {
                (1.0 - v) * ((1.0 - u) * n00[k] + u * n01[k])
                    + v * ((1.0 - u) * n10[k] + u * n11[k])
            };
            let (l, p, hg, tan_inc) = (f(0), f(1), f(2), f(3));
            if !l.is_finite() || !p.is_finite() {
                continue;
            }
            let i = row * w + col;
            let dh = heights.get(i).map(|&x| x as f64 - hg).unwrap_or(0.0);
            line[i] = l as f32;
            pixel[i] = (p - dh / (tan_inc * range_spacing)) as f32;
        }
    }
    Mapping { line, pixel }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> GeoGridPoints {
        // An affine toy grid: lon = 0.001 p, lat = 1 - 0.001 l, height 0, incidence 45°.
        let lines = vec![0.0, 100.0, 200.0];
        let pixels = vec![0.0, 100.0, 200.0];
        let mut lat = vec![];
        let mut lon = vec![];
        for &l in &lines {
            for &p in &pixels {
                lat.push(1.0 - 0.001 * l);
                lon.push(0.001 * p);
            }
        }
        GeoGridPoints {
            lines,
            pixels,
            lat,
            lon,
            height: vec![0.0; 9],
            incidence: vec![45.0; 9],
        }
    }

    #[test]
    fn inverse_is_exact_on_affine_grid() {
        let g = grid();
        let (l, p) = g.inverse(0.0123, 0.9, None).unwrap();
        assert!((l - 100.0).abs() < 1e-6 && (p - 12.3).abs() < 1e-6);
    }
}
