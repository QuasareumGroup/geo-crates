# geo-crates

[![CI](https://github.com/QuasareumGroup/geo-crates/actions/workflows/ci.yml/badge.svg)](https://github.com/QuasareumGroup/geo-crates/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Small, pure-Rust building blocks for satellite imagery work, extracted from
Quasareum's forest-monitoring tooling (Sentinel-2 change detection for
reforestation and carbon projects). No GDAL, no C toolchain.

| Crate | Docs | What it does |
|---|---|---|
| [`cog-window`](crates/cog-window) | [![crates.io](https://img.shields.io/crates/v/cog-window.svg)](https://crates.io/crates/cog-window) [![docs.rs](https://docs.rs/cog-window/badge.svg)](https://docs.rs/cog-window) | Read a pixel window from a Cloud Optimized GeoTIFF over HTTP range requests or from a local file. Overviews, geotransform, EPSG, nodata. |
| [`mgrs-tile`](crates/mgrs-tile) | [![crates.io](https://img.shields.io/crates/v/mgrs-tile.svg)](https://crates.io/crates/mgrs-tile) [![docs.rs](https://docs.rs/mgrs-tile/badge.svg)](https://docs.rs/mgrs-tile) | MGRS 100 km grid square of a WGS84 point, i.e. the Sentinel-2 tile id (`"30TXQ"`), with the Norway/Svalbard UTM exceptions. |

## From a point to Sentinel-2 pixels

Together, the two crates take you from a longitude/latitude to Sentinel-2 L2A
pixels on [AWS Open Data](https://registry.opendata.aws/sentinel-2-l2a-cogs/),
downloading less than 1 % of each band file. The
[`point_to_pixels`](crates/cog-window/examples/point_to_pixels.rs) example
compares a pine stand burnt by the Landiras wildfire (Gironde, France, July
2022) with an intact one 3.5 km away, three weeks after the fire:

```console
$ cargo run -p cog-window --example point_to_pixels
30TXQ burnt (Landiras fire)  mean NDVI 0.28 over 121 px
30TXQ intact pine forest     mean NDVI 0.93 over 121 px
```

The core of it:

```rust
let tile = mgrs_tile::Tile::from_lon_lat(lon, lat)?;            // 30TXQ, EPSG:32630
let (northing, easting, _) = utm::to_utm_wgs84(lat, lon, tile.zone);
let mut nir = Cog::open(HttpSource::new(format!("{base}/B08.tif")))?;
let [x0, dx, _, y0, _, dy] = nir.geo_transform().unwrap();
let (col, row) = (((easting - x0) / dx) as i64, ((northing - y0) / dy) as i64);
let pixels = nir.read_window(Window::new(col - 5, row - 5, 11, 11))?;
```

## Development

```bash
cargo test --workspace                   # offline tests
cargo test -p cog-window -- --ignored    # reads a real Sentinel-2 band (network)
```

Test fixtures for `cog-window` are written by GDAL:
`crates/cog-window/tests/data/generate_fixtures.py`.

## Releasing

Releases go to crates.io through trusted publishing (no stored token): bump
`version` in the crate's `Cargo.toml`, then push a tag named
`<crate>-v<version>`, e.g. `mgrs-tile-v0.1.1`.

## Contributing

Issues and pull requests are welcome. Please run `cargo fmt`,
`cargo clippy --all-targets -- -D warnings` and the tests before opening a PR.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work
by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
