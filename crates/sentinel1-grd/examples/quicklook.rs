//! Quick look: VH γ⁰ (dB) of every product covering a UTM window on a day,
//! written as PGM images.
//!
//!     cargo run --release --example quicklook -- 2022-07-20 30 699960 4938600 20 512 out/
use sentinel1_grd::{catalog, dem, MapGrid, Pol, Product};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let d: Vec<u32> = a[1].split('-').map(|s| s.parse().unwrap()).collect();
    let grid = MapGrid {
        zone: a[2].parse()?,
        north: true,
        x0: a[3].parse()?,
        y0: a[4].parse()?,
        res: a[5].parse()?,
        width: a[6].parse()?,
        height: a[6].parse()?,
    };
    let out = std::path::PathBuf::from(&a[7]);
    std::fs::create_dir_all(&out)?;
    let client = reqwest::blocking::Client::new();
    let t = std::time::Instant::now();
    let heights = dem::copernicus_heights(&client, &grid, 49.0)?;
    let (hmin, hmax) = heights
        .iter()
        .fold((f32::MAX, f32::MIN), |m, &h| (m.0.min(h), m.1.max(h)));
    println!(
        "DEM {hmin:.0}-{hmax:.0} m ({:.1} s)",
        t.elapsed().as_secs_f64()
    );
    let (lon, lat) = grid.lonlat(grid.width as f64 / 2.0, grid.height as f64 / 2.0);
    for id in catalog::list_day(&client, d[0] as i32, d[1], d[2])? {
        let fp = catalog::footprint(&client, &id)?;
        if !catalog::contains(&fp, lon, lat) {
            continue;
        }
        let t = std::time::Instant::now();
        let p = Product::open(&client, id.clone(), &[Pol::VV, Pol::VH])?;
        let cov = p.coverage(&grid);
        let b = p.geocode(&grid, &heights)?;
        let db: Vec<f32> = b[1].iter().map(|v| 10.0 * v.log10()).collect();
        let mut s: Vec<f32> = db.iter().copied().filter(|v| v.is_finite()).collect();
        s.sort_by(f32::total_cmp);
        let med = s.get(s.len() / 2).copied().unwrap_or(f32::NAN);
        println!(
            "{} orbit {:?} {:?} coverage {cov:.2} VH median {med:.1} dB ({:.1} s)",
            id.name(),
            id.relative_orbit(),
            p.annotation.pass,
            t.elapsed().as_secs_f64()
        );
        let px: Vec<u8> = db
            .iter()
            .map(|v| {
                if v.is_finite() {
                    ((v + 25.0) / 20.0 * 255.0).clamp(0.0, 255.0) as u8
                } else {
                    0
                }
            })
            .collect();
        let mut f = format!("P5\n{} {}\n255\n", grid.width, grid.height).into_bytes();
        f.extend(px);
        std::fs::write(out.join(format!("{}.pgm", id.name())), f)?;
    }
    Ok(())
}
