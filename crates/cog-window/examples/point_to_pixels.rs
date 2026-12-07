//! From a longitude/latitude to Sentinel-2 pixels, with `mgrs-tile` and
//! `cog-window`: NDVI of a pine stand burnt by the Landiras wildfire (July
//! 2022, Gironde, France) next to an intact one, three weeks after the fire.
//!
//! cargo run -p cog-window --example point_to_pixels
use cog_window::{Cog, HttpSource, Window};

const SCENE: &str = "S2B_30TXQ_20220806_0_L2A"; // 6 August 2022
const HALF: i64 = 5; // 11 × 11 pixels of 10 m around the point

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for (name, lon, lat) in [
        ("burnt (Landiras fire)", -0.5249, 44.5603),
        ("intact pine forest", -0.5400, 44.5898),
    ] {
        // 1. Which Sentinel-2 tile covers the point? "30TXQ"
        let tile = mgrs_tile::Tile::from_lon_lat(lon, lat)?;
        let base = format!(
            "https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/{}/{}/{}{}/2022/8/{SCENE}",
            tile.zone, tile.band, tile.column, tile.row
        );

        // 2. Project the point into the tile's UTM zone, then into pixels.
        let (northing, easting, _) = utm::to_utm_wgs84(lat, lon, tile.zone);
        let mut red = Cog::open(HttpSource::new(format!("{base}/B04.tif")))?;
        let mut nir = Cog::open(HttpSource::new(format!("{base}/B08.tif")))?;
        assert_eq!(red.epsg(), Some(tile.utm_epsg()));
        let [x0, dx, _, y0, _, dy] = red.geo_transform().expect("georeferenced");
        let col = ((easting - x0) / dx).floor() as i64;
        let row = ((northing - y0) / dy).floor() as i64;

        // 3. Fetch only the tiles of the COGs that cover an 11 × 11 window.
        let w = Window::new(col - HALF, row - HALF, 11, 11);
        let (r, n) = (
            red.read_window(w)?.data.to_f64(),
            nir.read_window(w)?.data.to_f64(),
        );
        let ndvi: Vec<f64> = r
            .iter()
            .zip(&n)
            .filter(|(r, n)| **r > 0.0 && **n > 0.0) // 0 is nodata
            .map(|(r, n)| (n - r) / (n + r))
            .collect();
        let mean = ndvi.iter().sum::<f64>() / ndvi.len().max(1) as f64;
        println!(
            "{tile} {name:<22} mean NDVI {mean:.2} over {} px",
            ndvi.len()
        );
    }
    Ok(())
}
