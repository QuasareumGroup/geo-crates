//! Diagnostic: mean difference between the terrain height (DEM + geoid) and
//! the height of the annotated geolocation grid, and the resulting range shift.
//!
//!     cargo run --release --example terrain_shift -- <product-prefix> 30 699960 4938600
use sentinel1_grd::{catalog::ProductId, dem, MapGrid, Pol, Product};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let client = reqwest::blocking::Client::new();
    let grid = MapGrid {
        zone: a[2].parse()?,
        north: true,
        x0: a[3].parse()?,
        y0: a[4].parse()?,
        res: 20.0,
        width: 512,
        height: 512,
    };
    let h = dem::copernicus_heights(&client, &grid, 49.0)?;
    let p = Product::open(&client, ProductId::parse(&a[1]).unwrap(), &[Pol::VV])?;
    let m0 = p.mapping(&grid, &vec![0.0; h.len()]);
    let m1 = p.mapping(&grid, &h);
    let n = h.len() as f64;
    let dp: f64 = (0..h.len())
        .map(|i| (m1.pixel[i] - m0.pixel[i]) as f64)
        .sum::<f64>()
        / n;
    let hm: f64 = h.iter().map(|&x| x as f64).sum::<f64>() / n;
    let (l, px) = (
        m0.line[n as usize / 2] as f64,
        m0.pixel[n as usize / 2] as f64,
    );
    let s = p.annotation.grid.forward(l, px);
    println!("{:?}: mean DEM+geoid height {hm:.1} m, grid height {:.1} m, incidence {:.1}°, mean range shift {dp:.2} GRD pixels (10 m)", p.annotation.pass, s.height, s.incidence);
    Ok(())
}
