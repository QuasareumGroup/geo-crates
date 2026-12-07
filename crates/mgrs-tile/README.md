# mgrs-tile

[![crates.io](https://img.shields.io/crates/v/mgrs-tile.svg)](https://crates.io/crates/mgrs-tile)
[![docs.rs](https://docs.rs/mgrs-tile/badge.svg)](https://docs.rs/mgrs-tile)
[![CI](https://github.com/QuasareumGroup/geo-crates/actions/workflows/ci.yml/badge.svg)](https://github.com/QuasareumGroup/geo-crates/actions/workflows/ci.yml)

MGRS 100 km grid square of a WGS84 point, e.g. `"30TXQ"`: the identifier of
the **Sentinel-2 tile** to fetch for a longitude/latitude. Pure Rust, one
small dependency.

```console
cargo add mgrs-tile
```

```rust
assert_eq!(mgrs_tile::tile_id(2.35, 48.85).unwrap(), "31UDQ"); // Paris
let t = mgrs_tile::Tile::from_lon_lat(151.21, -33.87).unwrap(); // Sydney
assert_eq!(t.to_string(), "56HLH");
assert_eq!(t.utm_epsg(), 32756);
```

Handles the UTM zone exceptions (Norway, Svalbard) and both hemispheres.
Checked against 60 reference points computed with GeoTrans (Python `mgrs`).
Polar regions (UPS) are out of scope. Sentinel-2 tiles overlap by about
10 km, so a point near an edge is also covered by the neighbouring tile.

To go on and read the pixels of that tile, pair it with
[`cog-window`](https://crates.io/crates/cog-window): see the
[`point_to_pixels`](https://github.com/QuasareumGroup/geo-crates/blob/main/crates/cog-window/examples/point_to_pixels.rs)
example.

## License

Licensed under either of Apache License, Version 2.0 or MIT license at your
option.
