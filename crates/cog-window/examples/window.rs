//! cargo run --example window -- <url-or-path> <col> <row> <width> <height>
use cog_window::{Cog, FileSource, HttpSource, RangeSource, Window};

fn run<S: RangeSource>(src: S, w: Window) -> cog_window::Result<()> {
    let mut c = Cog::open(src)?;
    println!(
        "{:?} px, tiles {:?}, EPSG {:?}, transform {:?}",
        c.dimensions(),
        c.tile_size(),
        c.epsg(),
        c.geo_transform()
    );
    let r = c.read_window(w)?;
    let v = r.data.to_f64();
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    println!(
        "{} × {} × {} samples, mean {mean:.2}",
        r.width, r.height, r.samples
    );
    Ok(())
}

fn main() -> cog_window::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let n = |i: usize| a.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
    let w = Window::new(n(2), n(3), n(4).max(1) as usize, n(5).max(1) as usize);
    let target = a
        .get(1)
        .expect("usage: window <url-or-path> col row width height");
    if target.starts_with("http") {
        run(HttpSource::new(target), w)
    } else {
        run(FileSource::open(target)?, w)
    }
}
