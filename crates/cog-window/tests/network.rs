//! Reads a real Sentinel-2 band on AWS Open Data.
//! Run with `cargo test -- --ignored` (network required).

#[cfg(feature = "http")]
#[test]
#[ignore]
fn sentinel2_red_band_window() {
    use cog_window::{Cog, HttpSource, Window};
    let url = "https://sentinel-cogs.s3.us-west-2.amazonaws.com/sentinel-s2-l2a-cogs/30/T/XQ/2022/8/S2B_30TXQ_20220806_0_L2A/B04.tif";
    let mut c = Cog::open(HttpSource::new(url)).unwrap();
    assert_eq!(c.dimensions(), (10980, 10980));
    assert_eq!(c.epsg(), Some(32630));
    let r = c.read_window(Window::new(1020, 1020, 10, 10)).unwrap();
    assert_eq!(r.data.len(), 100);
}
