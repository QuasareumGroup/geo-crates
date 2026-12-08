# geo-crates

Small, pure-Rust building blocks for satellite imagery work, extracted from
Quasareum's forest-monitoring tooling (Sentinel-2 change detection for
reforestation and carbon projects).

| Crate | What it does |
|---|---|
| [`cog-window`](crates/cog-window) | Read a pixel window from a Cloud Optimized GeoTIFF over HTTP range requests or from a local file, without GDAL. Overviews, geotransform, EPSG, nodata. |
| [`mgrs-tile`](crates/mgrs-tile) | MGRS 100 km grid square of a WGS84 point, i.e. the Sentinel-2 tile id (`"30TXQ"`), with the Norway/Svalbard UTM exceptions. |
| [`sentinel1-grd`](crates/sentinel1-grd) | Sentinel-1 GRD radar backscatter from AWS Open Data: thermal noise removal, γ⁰ calibration and terrain geocoding onto a UTM grid. No GDAL or SNAP. |

Together they let you go from a longitude/latitude to Sentinel-2 L2A pixels
on AWS Open Data in a few lines and a few hundred kilobytes of download.

## Development

```bash
cargo test --workspace                   # offline tests
cargo test -p cog-window -- --ignored    # reads a real Sentinel-2 band (network)
cargo test -p sentinel1-grd -- --ignored # reads a real Sentinel-1 product and the DEM (network)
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
