//! Read pixel windows from Cloud Optimized GeoTIFFs (COG), in pure Rust.
//!
//! Only the header and the internal tiles that intersect the requested window
//! are fetched: a small window of a 218 MB Sentinel-2 band costs two HTTP
//! requests and about 1.3 MB (the header and one internal tile). Works over
//! HTTP range requests (feature `http`, on by default), on local files, and
//! on any [`RangeSource`] you implement.
//!
//! Decoding (DEFLATE, LZW, predictors…) is done by the [`tiff`] crate.
//! The API is blocking: parallelise with threads or `rayon`.
//!
//! ```no_run
//! use cog_window::{Cog, HttpSource, Window};
//!
//! let url = "https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/\
//!            30/T/XQ/2022/8/S2B_30TXQ_20220806_0_L2A/B08.tif";
//! let mut cog = Cog::open(HttpSource::new(url))?;
//! let r = cog.read_window(Window::new(5000, 5000, 64, 64))?;
//! let nir = r.data.to_f64();
//! println!("{} × {}, EPSG {:?}", r.width, r.height, cog.epsg());
//! # Ok::<(), cog_window::Error>(())
//! ```
//!
//! Limits: chunky (pixel-interleaved) or single-band images; tiled TIFFs only
//! (every COG is tiled); planar multi-band files are rejected.

mod source;

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

#[cfg(feature = "http")]
pub use source::HttpSource;
pub use source::{FileSource, RangeSource};
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;

/// Size of the first request (the header of a COG is at the start of the file).
const HEADER_FETCH: u64 = 16 * 1024;

/// Errors returned by this crate.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Tiff(tiff::TiffError),
    /// The file is not tiled (striped TIFF): not a COG.
    NotTiled,
    /// The overview level does not exist.
    NoSuchLevel(usize),
    Unsupported(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::Tiff(e) => write!(f, "TIFF error: {e}"),
            Error::NotTiled => write!(f, "not a tiled TIFF (COGs are tiled)"),
            Error::NoSuchLevel(l) => write!(f, "overview level {l} does not exist"),
            Error::Unsupported(s) => write!(f, "unsupported: {s}"),
        }
    }
}

impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<tiff::TiffError> for Error {
    fn from(e: tiff::TiffError) -> Self {
        Error::Tiff(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A rectangle of pixels: column and row of the top-left corner (may be
/// negative or outside the image), width and height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub col: i64,
    pub row: i64,
    pub width: usize,
    pub height: usize,
}

impl Window {
    pub fn new(col: i64, row: i64, width: usize, height: usize) -> Self {
        Self {
            col,
            row,
            width,
            height,
        }
    }
}

/// Pixel values, row-major, samples interleaved (`[r, g, b, r, g, b, …]`).
#[derive(Debug, Clone, PartialEq)]
pub enum Pixels {
    U8(Vec<u8>),
    U16(Vec<u16>),
    U32(Vec<u32>),
    U64(Vec<u64>),
    I8(Vec<i8>),
    I16(Vec<i16>),
    I32(Vec<i32>),
    I64(Vec<i64>),
    F32(Vec<f32>),
    F64(Vec<f64>),
}

macro_rules! each {
    ($p:expr, $v:ident => $e:expr) => {
        match $p {
            Pixels::U8($v) => $e,
            Pixels::U16($v) => $e,
            Pixels::U32($v) => $e,
            Pixels::U64($v) => $e,
            Pixels::I8($v) => $e,
            Pixels::I16($v) => $e,
            Pixels::I32($v) => $e,
            Pixels::I64($v) => $e,
            Pixels::F32($v) => $e,
            Pixels::F64($v) => $e,
        }
    };
}

impl Pixels {
    pub fn len(&self) -> usize {
        each!(self, v => v.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// All values converted to `f64`.
    #[allow(clippy::unnecessary_cast)]
    pub fn to_f64(&self) -> Vec<f64> {
        each!(self, v => v.iter().map(|&x| x as f64).collect())
    }
    fn zeros_like(r: &DecodingResult, n: usize) -> Pixels {
        match r {
            DecodingResult::U8(_) => Pixels::U8(vec![0; n]),
            DecodingResult::U16(_) => Pixels::U16(vec![0; n]),
            DecodingResult::U32(_) => Pixels::U32(vec![0; n]),
            DecodingResult::U64(_) => Pixels::U64(vec![0; n]),
            DecodingResult::I8(_) => Pixels::I8(vec![0; n]),
            DecodingResult::I16(_) => Pixels::I16(vec![0; n]),
            DecodingResult::I32(_) => Pixels::I32(vec![0; n]),
            DecodingResult::I64(_) => Pixels::I64(vec![0; n]),
            DecodingResult::F32(_) => Pixels::F32(vec![0.0; n]),
            DecodingResult::F64(_) => Pixels::F64(vec![0.0; n]),
        }
    }
}

/// A window read from a COG.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    /// Samples per pixel (1 for a single band, 3 for RGB…).
    pub samples: usize,
    pub data: Pixels,
}

// ---------------------------------------------------------------------------
// Cached range reader handed to the TIFF decoder.

#[derive(Default)]
struct Cache {
    ranges: Vec<(u64, Vec<u8>)>,
}

impl Cache {
    fn find(&self, pos: u64) -> Option<&[u8]> {
        self.ranges
            .iter()
            .find(|(s, b)| pos >= *s && pos < *s + b.len() as u64)
            .map(|(s, b)| &b[(pos - s) as usize..])
    }
}

struct Shared<S> {
    source: S,
    cache: Mutex<Cache>,
}

impl<S: RangeSource> Shared<S> {
    fn ensure(&self, start: u64, len: u64) -> io::Result<()> {
        if len == 0 {
            return Ok(());
        }
        if let Some(b) = self.cache.lock().unwrap().find(start) {
            if b.len() as u64 >= len {
                return Ok(());
            }
        }
        let bytes = self.source.read_range(start, len)?;
        self.cache.lock().unwrap().ranges.push((start, bytes));
        Ok(())
    }
}

struct Reader<S> {
    shared: Arc<Shared<S>>,
    pos: u64,
}

impl<S: RangeSource> Read for Reader<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.shared.cache.lock().unwrap().find(self.pos).is_none() {
            self.shared
                .ensure(self.pos, HEADER_FETCH.max(buf.len() as u64))?;
        }
        let c = self.shared.cache.lock().unwrap();
        let avail = c.find(self.pos).unwrap_or(&[]);
        let n = avail.len().min(buf.len());
        buf[..n].copy_from_slice(&avail[..n]);
        drop(c);
        self.pos += n as u64;
        Ok(n)
    }
}

impl<S: RangeSource> Seek for Reader<S> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.pos = match pos {
            SeekFrom::Start(p) => p,
            SeekFrom::Current(d) => self
                .pos
                .checked_add_signed(d)
                .ok_or_else(|| io::Error::other("seek before start"))?,
            SeekFrom::End(_) => return Err(io::Error::other("SeekFrom::End is not supported")),
        };
        Ok(self.pos)
    }
}

// ---------------------------------------------------------------------------

/// An open COG, positioned on one resolution level (0 = full resolution).
pub struct Cog<S: RangeSource> {
    shared: Arc<Shared<S>>,
    decoder: Decoder<Reader<S>>,
    level: usize,
    width: u32,
    height: u32,
    tile: (u32, u32),
    samples: usize,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    transform: Option<[f64; 6]>,
    epsg: Option<u32>,
    nodata: Option<f64>,
}

impl<S: RangeSource> Cog<S> {
    /// Opens the full-resolution image.
    pub fn open(source: S) -> Result<Self> {
        Self::open_level(source, 0)
    }

    /// Opens overview `level` (0 = full resolution, 1 = first overview…).
    pub fn open_level(source: S, level: usize) -> Result<Self> {
        let shared = Arc::new(Shared {
            source,
            cache: Mutex::new(Cache::default()),
        });
        let mut decoder = Decoder::new(Reader {
            shared: shared.clone(),
            pos: 0,
        })?
        .with_limits(Limits::unlimited());
        // Georeferencing lives on the full-resolution image.
        let transform = geo_transform(&mut decoder);
        let epsg = epsg(&mut decoder);
        let nodata = decoder
            .get_tag_ascii_string(Tag::GdalNodata)
            .ok()
            .and_then(|s| s.trim_matches(char::from(0)).trim().parse().ok());
        let (w0, _) = decoder.dimensions()?;
        if level > 0 {
            decoder
                .seek_to_image(level)
                .map_err(|_| Error::NoSuchLevel(level))?;
        }
        if decoder.find_tag(Tag::TileWidth)?.is_none() {
            return Err(Error::NotTiled);
        }
        if decoder
            .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)?
            .unwrap_or(1)
            == 2
        {
            let spp = decoder
                .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)?
                .unwrap_or(1);
            if spp > 1 {
                return Err(Error::Unsupported(
                    "planar (band-interleaved) multi-band TIFF".into(),
                ));
            }
        }
        let (width, height) = decoder.dimensions()?;
        let tile = decoder.chunk_dimensions();
        let samples = decoder
            .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)?
            .unwrap_or(1) as usize;
        let offsets = decoder.get_tag_u64_vec(Tag::TileOffsets)?;
        let counts = decoder.get_tag_u64_vec(Tag::TileByteCounts)?;
        // Overviews share the extent: scale the pixel size.
        let transform = transform.map(|t| {
            let k = w0 as f64 / width as f64;
            [t[0], t[1] * k, t[2] * k, t[3], t[4] * k, t[5] * k]
        });
        Ok(Self {
            shared,
            decoder,
            level,
            width,
            height,
            tile,
            samples,
            offsets,
            counts,
            transform,
            epsg,
            nodata,
        })
    }

    /// (width, height) in pixels of the current level.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    /// (width, height) of the internal tiles.
    pub fn tile_size(&self) -> (u32, u32) {
        self.tile
    }
    pub fn samples_per_pixel(&self) -> usize {
        self.samples
    }
    pub fn level(&self) -> usize {
        self.level
    }
    /// GDAL-style geotransform `[x0, dx, rx, y0, ry, dy]` of the current
    /// level, from the GeoTIFF tags (pixel corner convention).
    pub fn geo_transform(&self) -> Option<[f64; 6]> {
        self.transform
    }
    /// EPSG code of the projected or geographic CRS, when declared.
    pub fn epsg(&self) -> Option<u32> {
        self.epsg
    }
    /// The GDAL nodata value, when declared.
    pub fn nodata(&self) -> Option<f64> {
        self.nodata
    }

    /// Reads a window. Pixels outside the image (and empty tiles) are zero.
    pub fn read_window(&mut self, w: Window) -> Result<Raster> {
        let spp = self.samples;
        let (tw, th) = (self.tile.0 as i64, self.tile.1 as i64);
        let tiles_x = (self.width as i64 + tw - 1) / tw;
        let (x0, y0) = (w.col.max(0), w.row.max(0));
        let (x1, y1) = (
            (w.col + w.width as i64).min(self.width as i64),
            (w.row + w.height as i64).min(self.height as i64),
        );
        let mut out: Option<Pixels> = None;
        let n = w.width * w.height * spp;
        if x0 < x1 && y0 < y1 {
            for ty in (y0 / th)..=((y1 - 1) / th) {
                for tx in (x0 / tw)..=((x1 - 1) / tw) {
                    let idx = (ty * tiles_x + tx) as usize;
                    let (off, len) = (self.offsets[idx], self.counts[idx]);
                    if len == 0 {
                        continue; // sparse tile: all zero
                    }
                    self.shared.ensure(off, len)?;
                    let (cw, ch) = self.decoder.chunk_data_dimensions(idx as u32);
                    let chunk = self.decoder.read_chunk(idx as u32)?;
                    let o = out.get_or_insert_with(|| Pixels::zeros_like(&chunk, n));
                    let (ox, oy) = (tx * tw, ty * th);
                    copy_chunk(
                        o,
                        &chunk,
                        cw as usize,
                        (ox, oy),
                        (
                            x0.max(ox),
                            y0.max(oy),
                            x1.min(ox + cw as i64),
                            y1.min(oy + ch as i64),
                        ),
                        &w,
                        spp,
                    )?;
                }
            }
        }
        let data = match out {
            Some(p) => p,
            None => self.empty_like(n)?,
        };
        Ok(Raster {
            width: w.width,
            height: w.height,
            samples: spp,
            data,
        })
    }

    fn empty_like(&mut self, n: usize) -> Result<Pixels> {
        let bits = self
            .decoder
            .find_tag_unsigned::<u16>(Tag::BitsPerSample)?
            .unwrap_or(8);
        let fmt = self
            .decoder
            .find_tag_unsigned::<u16>(Tag::SampleFormat)?
            .unwrap_or(1);
        Ok(match (fmt, bits) {
            (3, 32) => Pixels::F32(vec![0.0; n]),
            (3, _) => Pixels::F64(vec![0.0; n]),
            (2, 8) => Pixels::I8(vec![0; n]),
            (2, 16) => Pixels::I16(vec![0; n]),
            (2, 32) => Pixels::I32(vec![0; n]),
            (2, _) => Pixels::I64(vec![0; n]),
            (_, 8) => Pixels::U8(vec![0; n]),
            (_, 16) => Pixels::U16(vec![0; n]),
            (_, 32) => Pixels::U32(vec![0; n]),
            _ => Pixels::U64(vec![0; n]),
        })
    }
}

fn copy_chunk(
    out: &mut Pixels,
    chunk: &DecodingResult,
    cw: usize,
    (ox, oy): (i64, i64),
    (xa, ya, xb, yb): (i64, i64, i64, i64),
    w: &Window,
    spp: usize,
) -> Result<()> {
    macro_rules! copy {
        ($dst:expr, $src:expr) => {{
            for y in ya..yb {
                let s = ((y - oy) as usize * cw + (xa - ox) as usize) * spp;
                let d = ((y - w.row) as usize * w.width + (xa - w.col) as usize) * spp;
                let k = (xb - xa) as usize * spp;
                $dst[d..d + k].copy_from_slice(&$src[s..s + k]);
            }
        }};
    }
    match (out, chunk) {
        (Pixels::U8(d), DecodingResult::U8(s)) => copy!(d, s),
        (Pixels::U16(d), DecodingResult::U16(s)) => copy!(d, s),
        (Pixels::U32(d), DecodingResult::U32(s)) => copy!(d, s),
        (Pixels::U64(d), DecodingResult::U64(s)) => copy!(d, s),
        (Pixels::I8(d), DecodingResult::I8(s)) => copy!(d, s),
        (Pixels::I16(d), DecodingResult::I16(s)) => copy!(d, s),
        (Pixels::I32(d), DecodingResult::I32(s)) => copy!(d, s),
        (Pixels::I64(d), DecodingResult::I64(s)) => copy!(d, s),
        (Pixels::F32(d), DecodingResult::F32(s)) => copy!(d, s),
        (Pixels::F64(d), DecodingResult::F64(s)) => copy!(d, s),
        _ => {
            return Err(Error::Unsupported(
                "tiles with different sample types".into(),
            ))
        }
    }
    Ok(())
}

fn geo_transform<R: Read + Seek>(d: &mut Decoder<R>) -> Option<[f64; 6]> {
    if let Ok(m) = d.get_tag_f64_vec(Tag::ModelTransformationTag) {
        if m.len() >= 8 {
            return Some([m[3], m[0], m[1], m[7], m[4], m[5]]);
        }
    }
    let s = d.get_tag_f64_vec(Tag::ModelPixelScaleTag).ok()?;
    let t = d.get_tag_f64_vec(Tag::ModelTiepointTag).ok()?;
    if s.len() < 2 || t.len() < 6 {
        return None;
    }
    Some([
        t[3] - t[0] * s[0],
        s[0],
        0.0,
        t[4] + t[1] * s[1],
        0.0,
        -s[1],
    ])
}

fn epsg<R: Read + Seek>(d: &mut Decoder<R>) -> Option<u32> {
    let k = d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).ok()?;
    let n = *k.get(3)? as usize;
    let mut geographic = None;
    for e in k.get(4..4 + 4 * n)?.chunks_exact(4) {
        // ProjectedCSTypeGeoKey (3072) wins over GeographicTypeGeoKey (2048).
        match (e[0], e[1]) {
            (3072, 0) if e[3] != 0 && e[3] != 32767 => return Some(e[3] as u32),
            (2048, 0) if e[3] != 0 && e[3] != 32767 => geographic = Some(e[3] as u32),
            _ => {}
        }
    }
    geographic
}
