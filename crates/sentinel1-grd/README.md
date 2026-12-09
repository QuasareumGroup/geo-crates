# sentinel1-grd

Read **Sentinel-1 GRD radar backscatter** in pure Rust: thermal-noise
corrected, calibrated to γ⁰ and terrain-geocoded onto a UTM grid of your
choice. No GDAL, no SNAP, no account.

Data come from the open AWS bucket `sentinel-s1-l1c` (eu-central-1), which
holds every Sentinel-1 GRD product since 2014 in its original SAFE layout and
is still updated (Sentinel-1A, 1C and 1D in late 2026). Its measurement
GeoTIFFs are tiled, so only the tiles that cover your area are downloaded,
through [`cog-window`](https://crates.io/crates/cog-window). A 5 km × 5 km
area costs a few megabytes and a few seconds per product.

```rust,no_run
use sentinel1_grd::{catalog, dem, MapGrid, Pol, Product};

fn main() -> Result<(), sentinel1_grd::Error> {
    let client = reqwest::blocking::Client::new();
    // 5 km x 5 km at 20 m in UTM 30N (Landes forest, France).
    let grid = MapGrid { zone: 30, north: true, x0: 699_960.0, y0: 4_938_600.0,
                         res: 20.0, width: 256, height: 256 };
    let heights = dem::copernicus_heights(&client, &grid, 49.0)?; // DEM + geoid (m)
    let (lon, lat) = grid.lonlat(128.0, 128.0);
    for id in catalog::list_day(&client, 2022, 7, 8)? {
        if !catalog::contains(&catalog::footprint(&client, &id)?, lon, lat) {
            continue;
        }
        let p = Product::open(&client, id, &[Pol::VV, Pol::VH])?;
        // γ⁰ in linear power, one Vec per polarisation, NaN outside the swath.
        let bands = p.geocode(&grid, &heights)?;
        println!("{} {:?}: {} pixels", p.id.name(), p.annotation.pass, bands[1].len());
    }
    Ok(())
}
```

## What it does

Per product and polarisation:

1. **Catalogue** by S3 listing: products of a day (IW, dual polarisation),
   footprints (`productInfo.json`), absolute and relative orbit.
2. **Thermal noise removal** with the range × azimuth noise vectors
   (IPF ≥ 2.9), or the single range vector list of older products.
3. **Radiometric calibration** to γ⁰ from the calibration LUT (σ⁰ and β⁰ LUTs
   are parsed too).
4. **Multilooking** to the output resolution (box filter in linear power).
5. **Geocoding** onto the UTM grid: Newton inversion of the annotated
   geolocation grid, then a range shift `(h − h_grid) / tan θ` for the terrain
   height `h` of each output pixel, from the Copernicus DEM GLO-30 (open AWS
   bucket `copernicus-dem-30m`). This is the usual approximation of
   range-Doppler terrain correction.

Each step is also available on its own (`annotation`, `geocode`, `dem`
modules) if you want to plug in your own DEM or grid.

## Without HTTP: WebAssembly and async runtimes

The default `http` feature reads the buckets with a blocking `reqwest`
client. Turn it off and the crate does no I/O at all, so it builds for
`wasm32-unknown-unknown` (Cloudflare Workers, browsers) and fits any async
runtime. You fetch the bytes, the crate does the rest:

```toml
sentinel1-grd = { version = "0.2", default-features = false }
```

- catalogue: `catalog::listing_url` + `catalog::parse_listing`,
  `catalog::parse_footprint` (`productInfo.json`),
  `catalog::parse_relative_orbit` (`manifest.safe`);
- product: `xml_paths` gives the XML files to fetch, `Product::from_xml`
  parses them;
- pixels: `Product::geocode_from` and `dem::heights_from` read GeoTIFF
  windows through a `cog_window::RangeSource` that you open for each URL
  (for example an in-memory cache filled by your async client: run, note the
  missing byte range, fetch it, run again).

## Accuracy and limits

- Geolocation: compared with Sentinel-2 over French forests, a residual shift
  of about one 20 m pixel in range remains, in opposite directions for
  ascending and descending orbits. The DEM is a surface model (tree tops),
  and no precise orbit files are used. For pixel-level fusion with optical
  data, co-register each relative orbit once (a correlation with an optical
  index is enough).
- No radiometric terrain flattening (RTC). For change detection that compares
  each pixel with its own history from the same relative orbit, the terrain
  term cancels out; for mapping across orbits in steep terrain, it does not.
- The `http` feature is blocking: parallelise across products with threads
  or `rayon`, or turn it off and bring your own async client (see above).
- Only IW GRD products. SLC, EW and SM modes are not read.

## Used for

Near-real-time forest disturbance alerts (clear-cuts, windthrow, fires) that
combine Sentinel-1 and Sentinel-2, in the spirit of the RADD method (Reiche et
al. 2021). In that study over three French regions, the radar alone was very
precise but slower than optical data. It helped most where optical images are
scarce and several orbits overlap.

## Tests

```bash
cargo test -p sentinel1-grd                 # offline
cargo test -p sentinel1-grd -- --ignored    # reads a real product and the DEM (network)
cargo run --release -p sentinel1-grd --example quicklook -- 2022-07-08 30 699960 4938600 20 256 out/
```

## Data credits

Contains modified Copernicus Sentinel data, processed from the AWS Open Data
bucket maintained by Sinergise. Copernicus DEM © DLR e.V. 2010-2014 and ©
Airbus Defence and Space GmbH 2014-2018, provided under COPERNICUS by the
European Union and ESA.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
