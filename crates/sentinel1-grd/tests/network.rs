//! Network tests against the open bucket: `cargo test -p sentinel1-grd -- --ignored`.
#![cfg(feature = "http")]

use sentinel1_grd::{catalog, catalog::ProductId, dem, MapGrid, Pol, Product};

const LANDES: &str =
    "GRD/2022/7/8/IW/DV/S1A_IW_GRDH_1SDV_20220708T060856_20220708T060921_044005_0540AF_E670";

fn grid() -> MapGrid {
    // 5 km x 5 km of pine forest in the Landes de Gascogne (UTM 30N).
    MapGrid {
        zone: 30,
        north: true,
        x0: 699_960.0,
        y0: 4_938_600.0,
        res: 20.0,
        width: 256,
        height: 256,
    }
}

#[test]
#[ignore]
fn lists_a_day() {
    let c = reqwest::blocking::Client::new();
    let v = catalog::list_day(&c, 2022, 7, 8).unwrap();
    assert!(v.len() > 100, "{} products", v.len());
    assert!(v.iter().any(|p| p.prefix == LANDES));
}

#[test]
#[ignore]
fn forest_backscatter_is_plausible() {
    let c = reqwest::blocking::Client::new();
    let g = grid();
    let h = dem::copernicus_heights(&c, &g, 49.0).unwrap();
    assert!(
        h.iter().all(|&z| (60.0..250.0).contains(&z)),
        "DEM + geoid out of range"
    );
    let p = Product::open(&c, ProductId::parse(LANDES).unwrap(), &[Pol::VV, Pol::VH]).unwrap();
    assert_eq!(p.id.relative_orbit(), Some(8));
    assert!(p.coverage(&g) > 0.99);
    let b = p.geocode(&g, &h).unwrap();
    let med = |v: &[f32]| {
        let mut d: Vec<f32> = v
            .iter()
            .filter(|x| x.is_finite())
            .map(|x| 10.0 * x.log10())
            .collect();
        d.sort_by(f32::total_cmp);
        d[d.len() / 2]
    };
    // Summer C-band γ⁰ of a pine forest: VV around -8 dB, VH around -15 dB.
    let (vv, vh) = (med(&b[0]), med(&b[1]));
    assert!((-11.0..-5.0).contains(&vv), "VV {vv}");
    assert!((-19.0..-12.0).contains(&vh), "VH {vh}");
}
