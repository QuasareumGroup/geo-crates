//! Sentinel-1 GRD radar backscatter, calibrated and terrain-geocoded onto a
//! map grid, in pure Rust.
//!
//! Data: the open AWS bucket `sentinel-s1-l1c` (Sinergise / AWS Open Data,
//! eu-central-1), which holds every Sentinel-1 GRD product since 2014 in its
//! original SAFE layout. Its measurement GeoTIFFs are tiled (1024 × 1024,
//! DEFLATE), so a small area costs a few megabytes, read with HTTP range
//! requests through [`cog_window`]. No account, no GDAL, no SNAP.
//!
//! Processing chain, per product and polarisation:
//!
//! 1. thermal noise removal (range × azimuth noise vectors, IPF ≥ 2.9; older
//!    products use their single noise vector list);
//! 2. radiometric calibration to γ⁰ (ellipsoid), from the calibration LUT;
//! 3. multilooking to the output resolution (box filter in linear power);
//! 4. geocoding onto a UTM grid: inversion of the annotated geolocation grid,
//!    then a range shift `(h − h_grid) / tan θ` for the terrain height `h`
//!    of each output pixel (Copernicus DEM GLO-30, see [`dem`]). This is the
//!    usual approximation of range-Doppler terrain correction, accurate to a
//!    fraction of a pixel for moderate relief.
//!
//! ## Without HTTP (WebAssembly, async runtimes)
//!
//! With `default-features = false` the crate does no I/O. Every step that
//! needs bytes from the buckets takes them from you: XML files as `&str`
//! ([`Product::from_xml`], [`catalog::parse_listing`],
//! [`catalog::parse_footprint`], [`catalog::parse_relative_orbit`]) and
//! GeoTIFF windows through a [`cog_window::RangeSource`] that you open for a
//! URL ([`Product::geocode_from`], [`dem::heights_from`]). The `http`
//! feature (default) wraps the same code with a blocking `reqwest` client.
//!
//! Not done: radiometric terrain flattening (γ⁰ "RTC"). For change detection
//! that compares each pixel with its own history *from the same relative
//! orbit*, the terrain term cancels out.
//!
//! ```no_run
//! use sentinel1_grd::{catalog, dem, MapGrid, Pol, Product};
//! let client = reqwest::blocking::Client::new();
//! let day = catalog::list_day(&client, 2022, 7, 20)?;
//! let grid = MapGrid { zone: 30, north: true, x0: 680_000.0, y0: 4_940_000.0, res: 20.0, width: 256, height: 256 };
//! let heights = dem::copernicus_heights(&client, &grid, 49.0)?;
//! for id in day {
//!     let p = Product::open(&client, id, &[Pol::VV, Pol::VH])?;
//!     if p.coverage(&grid) > 0.5 {
//!         let bands = p.geocode(&grid, &heights)?; // γ⁰, linear
//!     }
//! }
//! # Ok::<(), sentinel1_grd::Error>(())
//! ```

pub mod annotation;
pub mod catalog;
pub mod dem;
pub mod geocode;
#[cfg(feature = "http")]
mod http;
mod product;

pub use geocode::MapGrid;
pub use product::{xml_paths, Pol, Product};

/// Errors returned by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[cfg(feature = "http")]
    #[error("HTTP: {0}")]
    Http(#[from] reqwest::Error),
    #[error("COG: {0}")]
    Cog(#[from] cog_window::Error),
    #[error("XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("annotation: {0}")]
    Annotation(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type Result<T> = std::result::Result<T, Error>;

// Compile the README example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
