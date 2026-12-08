//! Product annotations: image size, geolocation grid, calibration and noise
//! look-up tables (Sentinel-1 Level-1 product specification, S1-RS-MDA-52-7441).

use roxmltree::{Document, Node};

use crate::{Error, Result};

fn child<'a>(n: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(tag))
}

fn find<'a>(doc: &'a Document, tag: &str) -> Result<Node<'a, 'a>> {
    doc.descendants()
        .find(|n| n.has_tag_name(tag))
        .ok_or_else(|| Error::Annotation(format!("<{tag}> missing")))
}

fn num(n: Node, tag: &str) -> Result<f64> {
    child(n, tag)
        .and_then(|c| c.text())
        .and_then(|t| t.trim().parse().ok())
        .ok_or_else(|| Error::Annotation(format!("<{tag}> missing or not a number")))
}

fn list(n: Node, tag: &str) -> Result<Vec<f64>> {
    let t = child(n, tag)
        .and_then(|c| c.text())
        .ok_or_else(|| Error::Annotation(format!("<{tag}> missing")))?;
    t.split_whitespace()
        .map(|s| {
            s.parse()
                .map_err(|_| Error::Annotation(format!("<{tag}>: {s}")))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Ascending,
    Descending,
}

/// Geolocation grid: lat, lon, height and incidence angle on a regular grid
/// of (line, pixel) positions.
#[derive(Debug, Clone)]
pub struct GeoGridPoints {
    pub lines: Vec<f64>,
    pub pixels: Vec<f64>,
    /// Row-major `lines.len() × pixels.len()`.
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    pub height: Vec<f64>,
    pub incidence: Vec<f64>,
}

/// The main annotation of one polarisation.
#[derive(Debug, Clone)]
pub struct Annotation {
    pub pass: Pass,
    pub lines: usize,
    pub samples: usize,
    pub range_spacing: f64,
    pub azimuth_spacing: f64,
    pub grid: GeoGridPoints,
}

impl Annotation {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = Document::parse(xml)?;
        let pass = match find(&doc, "pass")?.text().map(str::trim) {
            Some("Ascending") => Pass::Ascending,
            _ => Pass::Descending,
        };
        let info = find(&doc, "imageInformation")?;
        let mut pts: Vec<[f64; 6]> = Vec::new();
        for p in doc
            .descendants()
            .filter(|n| n.has_tag_name("geolocationGridPoint"))
        {
            pts.push([
                num(p, "line")?,
                num(p, "pixel")?,
                num(p, "latitude")?,
                num(p, "longitude")?,
                num(p, "height")?,
                num(p, "incidenceAngle")?,
            ]);
        }
        let mut lines: Vec<f64> = pts.iter().map(|p| p[0]).collect();
        let mut pixels: Vec<f64> = pts.iter().map(|p| p[1]).collect();
        for v in [&mut lines, &mut pixels] {
            v.sort_by(f64::total_cmp);
            v.dedup();
        }
        let (nl, np) = (lines.len(), pixels.len());
        if nl < 2 || np < 2 || nl * np != pts.len() {
            return Err(Error::Annotation(format!(
                "irregular geolocation grid ({} points, {nl} lines × {np} pixels)",
                pts.len()
            )));
        }
        let mut g = GeoGridPoints {
            lat: vec![f64::NAN; nl * np],
            lon: vec![f64::NAN; nl * np],
            height: vec![f64::NAN; nl * np],
            incidence: vec![f64::NAN; nl * np],
            lines,
            pixels,
        };
        for p in &pts {
            let i = g.lines.partition_point(|&l| l < p[0]);
            let j = g.pixels.partition_point(|&x| x < p[1]);
            let k = i * np + j;
            g.lat[k] = p[2];
            g.lon[k] = p[3];
            g.height[k] = p[4];
            g.incidence[k] = p[5];
        }
        Ok(Annotation {
            pass,
            lines: num(info, "numberOfLines")? as usize,
            samples: num(info, "numberOfSamples")? as usize,
            range_spacing: num(info, "rangePixelSpacing")?,
            azimuth_spacing: num(info, "azimuthPixelSpacing")?,
            grid: g,
        })
    }
}

/// A look-up table given as vectors along range at a few lines, bilinearly
/// interpolated (calibration and range noise vectors).
#[derive(Debug, Clone, Default)]
pub struct Lut {
    pub lines: Vec<f64>,
    pub pixels: Vec<Vec<f64>>,
    pub values: Vec<Vec<f64>>,
}

fn interp1(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    let n = xs.len().min(ys.len());
    if n == 0 {
        return f64::NAN;
    }
    if n == 1 || x <= xs[0] {
        return ys[0];
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    let k = xs[..n].partition_point(|&v| v <= x).max(1) - 1;
    let t = (x - xs[k]) / (xs[k + 1] - xs[k]);
    ys[k] + t * (ys[k + 1] - ys[k])
}

impl Lut {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    /// Value at (line, pixel), clamped at the edges.
    pub fn eval(&self, line: f64, pixel: f64) -> f64 {
        let n = self.lines.len();
        if n == 0 {
            return f64::NAN;
        }
        if n == 1 || line <= self.lines[0] {
            return interp1(&self.pixels[0], &self.values[0], pixel);
        }
        if line >= self.lines[n - 1] {
            return interp1(&self.pixels[n - 1], &self.values[n - 1], pixel);
        }
        let k = self.lines.partition_point(|&v| v <= line).max(1) - 1;
        let t = (line - self.lines[k]) / (self.lines[k + 1] - self.lines[k]);
        let a = interp1(&self.pixels[k], &self.values[k], pixel);
        let b = interp1(&self.pixels[k + 1], &self.values[k + 1], pixel);
        a + t * (b - a)
    }
    /// Values of one line for pixels `pix0 .. pix0 + out.len()`.
    pub fn fill_row(&self, line: f64, pix0: usize, out: &mut [f64]) {
        let n = self.lines.len();
        if n == 0 {
            out.fill(f64::NAN);
            return;
        }
        let (k, t) = if n == 1 || line <= self.lines[0] {
            (0, 0.0)
        } else if line >= self.lines[n - 1] {
            (n - 1, 0.0)
        } else {
            let k = self.lines.partition_point(|&v| v <= line).max(1) - 1;
            (
                k,
                (line - self.lines[k]) / (self.lines[k + 1] - self.lines[k]),
            )
        };
        let k2 = (k + 1).min(n - 1);
        for (i, o) in out.iter_mut().enumerate() {
            let p = (pix0 + i) as f64;
            let a = interp1(&self.pixels[k], &self.values[k], p);
            *o = if t == 0.0 {
                a
            } else {
                a + t * (interp1(&self.pixels[k2], &self.values[k2], p) - a)
            };
        }
    }
}

/// Calibration LUTs of one polarisation. `X⁰ = |DN|² / A_X²`.
#[derive(Debug, Clone)]
pub struct Calibration {
    pub sigma: Lut,
    pub beta: Lut,
    pub gamma: Lut,
}

impl Calibration {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = Document::parse(xml)?;
        let (mut s, mut b, mut g) = (Lut::default(), Lut::default(), Lut::default());
        for v in doc
            .descendants()
            .filter(|n| n.has_tag_name("calibrationVector"))
        {
            let line = num(v, "line")?;
            let pix = list(v, "pixel")?;
            for (lut, tag) in [
                (&mut s, "sigmaNought"),
                (&mut b, "betaNought"),
                (&mut g, "gamma"),
            ] {
                lut.lines.push(line);
                lut.pixels.push(pix.clone());
                lut.values.push(list(v, tag)?);
            }
        }
        if g.is_empty() {
            return Err(Error::Annotation("no calibration vector".into()));
        }
        Ok(Calibration {
            sigma: s,
            beta: b,
            gamma: g,
        })
    }
}

/// One azimuth noise block (IPF ≥ 2.9): a vector along azimuth valid for a
/// rectangle of the image.
#[derive(Debug, Clone)]
pub struct AzimuthNoise {
    pub first_line: usize,
    pub last_line: usize,
    pub first_sample: usize,
    pub last_sample: usize,
    pub lines: Vec<f64>,
    pub values: Vec<f64>,
}

/// Thermal noise of one polarisation, in DN² units: `N = range(l, p) × azimuth(l, p)`.
#[derive(Debug, Clone, Default)]
pub struct Noise {
    pub range: Lut,
    pub azimuth: Vec<AzimuthNoise>,
}

impl Noise {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = Document::parse(xml)?;
        let mut range = Lut::default();
        // IPF ≥ 2.9: noiseRangeVector/noiseRangeLut; before: noiseVector/noiseLut.
        for (vtag, ltag) in [
            ("noiseRangeVector", "noiseRangeLut"),
            ("noiseVector", "noiseLut"),
        ] {
            for v in doc.descendants().filter(|n| n.has_tag_name(vtag)) {
                range.lines.push(num(v, "line")?);
                range.pixels.push(list(v, "pixel")?);
                range.values.push(list(v, ltag)?);
            }
            if !range.is_empty() {
                break;
            }
        }
        let mut azimuth = Vec::new();
        for v in doc
            .descendants()
            .filter(|n| n.has_tag_name("noiseAzimuthVector"))
        {
            azimuth.push(AzimuthNoise {
                first_line: num(v, "firstAzimuthLine")? as usize,
                last_line: num(v, "lastAzimuthLine")? as usize,
                first_sample: num(v, "firstRangeSample")? as usize,
                last_sample: num(v, "lastRangeSample")? as usize,
                lines: list(v, "line")?,
                values: list(v, "noiseAzimuthLut")?,
            });
        }
        Ok(Noise { range, azimuth })
    }

    /// Noise of one line for pixels `pix0 .. pix0 + out.len()`.
    pub fn fill_row(&self, line: usize, pix0: usize, out: &mut [f64]) {
        if self.range.is_empty() {
            out.fill(0.0);
            return;
        }
        self.range.fill_row(line as f64, pix0, out);
        for b in &self.azimuth {
            if line < b.first_line || line > b.last_line {
                continue;
            }
            let f = interp1(&b.lines, &b.values, line as f64);
            let a = b.first_sample.max(pix0);
            let z = (b.last_sample + 1).min(pix0 + out.len());
            for p in a..z {
                out[p - pix0] *= f;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_bilinear() {
        let l = Lut {
            lines: vec![0.0, 10.0],
            pixels: vec![vec![0.0, 10.0], vec![0.0, 10.0]],
            values: vec![vec![0.0, 10.0], vec![10.0, 20.0]],
        };
        assert!((l.eval(5.0, 5.0) - 10.0).abs() < 1e-12);
        let mut r = [0.0; 3];
        l.fill_row(5.0, 4, &mut r);
        assert!((r[0] - 9.0).abs() < 1e-12 && (r[2] - 11.0).abs() < 1e-12);
        assert_eq!(l.eval(-3.0, 20.0), 10.0);
    }
}
