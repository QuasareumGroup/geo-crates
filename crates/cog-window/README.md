# cog-window

[![crates.io](https://img.shields.io/crates/v/cog-window.svg)](https://crates.io/crates/cog-window)
[![docs.rs](https://docs.rs/cog-window/badge.svg)](https://docs.rs/cog-window)
[![CI](https://github.com/QuasareumGroup/geo-crates/actions/workflows/ci.yml/badge.svg)](https://github.com/QuasareumGroup/geo-crates/actions/workflows/ci.yml)

Read pixel windows from **Cloud Optimized GeoTIFFs** in pure Rust, over HTTP
range requests or from local files. No GDAL, no C toolchain: it builds with a
plain `cargo build` and cross-compiles like any Rust crate.

Only the header and the internal tiles that intersect the window are fetched:
a small window of a 218 MB Sentinel-2 band costs two HTTP requests and about
1.3 MB.

```console
cargo add cog-window
```

```rust
use cog_window::{Cog, HttpSource, Window};

let url = "https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/\
           30/T/XQ/2022/8/S2B_30TXQ_20220806_0_L2A/B08.tif";
let mut cog = Cog::open(HttpSource::new(url))?;
let r = cog.read_window(Window::new(5000, 5000, 64, 64))?;
println!("{:?}, EPSG {:?}, {:?}", cog.dimensions(), cog.epsg(), cog.geo_transform());
let values: Vec<f64> = r.data.to_f64();
```

From a longitude/latitude instead of pixel coordinates: see the
[`point_to_pixels`](https://github.com/QuasareumGroup/geo-crates/blob/main/crates/cog-window/examples/point_to_pixels.rs)
example, which uses [`mgrs-tile`](https://crates.io/crates/mgrs-tile) to find
the Sentinel-2 tile and computes the NDVI of a burnt and an intact forest.

## Features

- Sources: `HttpSource` (feature `http`, default, blocking `reqwest` with
  retries), `FileSource`, or your own `RangeSource` (object store, cache…).
- All sample types decoded by the [`tiff`](https://crates.io/crates/tiff) crate
  (u8 to f64; DEFLATE, LZW, PackBits, predictors 2 and 3).
- Overview levels (`Cog::open_level`), geotransform, EPSG code, GDAL nodata.
- Windows can extend outside the image; missing pixels and sparse tiles are 0.
- Blocking API: parallelise with threads or `rayon`.

Not supported (yet): planar multi-band files, JPEG/WebP/ZSTD tiles beyond
what `tiff` decodes, async I/O (see
[`async-tiff`](https://crates.io/crates/async-tiff) for that).

Tested against COGs written by GDAL (`tests/data/generate_fixtures.py`) and
against Sentinel-2 L2A on AWS Open Data (`cargo test -- --ignored`).

## License

Licensed under either of Apache License, Version 2.0 or MIT license at your
option.
