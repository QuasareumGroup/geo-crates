# mgrs-tile

MGRS 100 km grid square of a WGS84 point, e.g. `"30TXQ"`: the identifier of
the **Sentinel-2 tile** to fetch for a longitude/latitude.

```rust
assert_eq!(mgrs_tile::tile_id(2.35, 48.85).unwrap(), "31UDQ"); // Paris
let t = mgrs_tile::Tile::from_lon_lat(151.21, -33.87).unwrap(); // Sydney
assert_eq!(t.to_string(), "56HLH");
assert_eq!(t.utm_epsg(), 32756);
```

Handles the UTM zone exceptions (Norway, Svalbard) and both hemispheres.
Checked against 60 reference points computed with GeoTrans (Python `mgrs`).
Polar regions (UPS) are out of scope.

## License

Licensed under either of Apache License, Version 2.0 or MIT license at your
option.
