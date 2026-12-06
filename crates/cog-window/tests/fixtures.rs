//! Tests on small COGs written by GDAL (see `data/generate_fixtures.py`).

use cog_window::{Cog, FileSource, Pixels, Window};

fn open(name: &str) -> Cog<FileSource> {
    Cog::open(
        FileSource::open(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap(),
    )
    .unwrap()
}

/// Value written at (row, col) in u16_gray.tif.
fn gray(r: usize, c: usize) -> u16 {
    if r < 64 && (192..256).contains(&c) {
        0
    } else {
        ((r * 300 + c) % 65521) as u16
    }
}

#[test]
fn metadata() {
    let c = open("u16_gray.tif");
    assert_eq!(c.dimensions(), (300, 200));
    assert_eq!(c.tile_size(), (64, 64));
    assert_eq!(c.samples_per_pixel(), 1);
    assert_eq!(c.epsg(), Some(32630));
    assert_eq!(
        c.geo_transform(),
        Some([600000.0, 10.0, 0.0, 5000040.0, 0.0, -10.0])
    );
}

#[test]
fn window_across_tiles_matches_gdal() {
    let mut c = open("u16_gray.tif");
    let r = c.read_window(Window::new(50, 40, 100, 70)).unwrap();
    let Pixels::U16(v) = r.data else {
        panic!("expected u16")
    };
    for y in 0..70 {
        for x in 0..100 {
            assert_eq!(v[y * 100 + x], gray(40 + y, 50 + x), "pixel ({y},{x})");
        }
    }
}

#[test]
fn partial_edge_tiles() {
    let mut c = open("u16_gray.tif");
    // 300 and 200 are not multiples of 64: partial edge tiles.
    let r = c.read_window(Window::new(290, 190, 10, 10)).unwrap();
    let Pixels::U16(v) = r.data else { panic!() };
    assert_eq!(v[99], gray(199, 299));
}

#[test]
fn outside_the_image_is_zero() {
    let mut c = open("u16_gray.tif");
    let r = c.read_window(Window::new(-5, -5, 10, 10)).unwrap();
    let Pixels::U16(v) = r.data else { panic!() };
    assert_eq!(v[0], 0);
    assert_eq!(v[5 * 10 + 5], gray(0, 0));
    assert_eq!(v[9 * 10 + 9], gray(4, 4));
    let r = c.read_window(Window::new(1000, 1000, 4, 4)).unwrap();
    assert_eq!(r.data, Pixels::U16(vec![0; 16]));
}

#[test]
fn sparse_tile_reads_as_zero() {
    let mut c = open("u16_gray.tif");
    let r = c.read_window(Window::new(200, 10, 20, 20)).unwrap();
    assert!(r.data.to_f64().iter().all(|&x| x == 0.0));
}

#[test]
fn overview_levels() {
    let src = FileSource::open(format!(
        "{}/tests/data/u16_gray.tif",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut c = Cog::open_level(src, 1).unwrap();
    assert_eq!(c.dimensions(), (150, 100));
    assert_eq!(c.geo_transform().unwrap()[1], 20.0);
    let r = c.read_window(Window::new(100, 50, 1, 1)).unwrap();
    // Nearest-neighbour overview: one of the full-resolution pixels.
    let v = r.data.to_f64()[0] as u16;
    assert!(
        (0..2).any(|dy| (0..2).any(|dx| v == gray(100 + dy, 200 + dx))),
        "value {v}"
    );
    let src = FileSource::open(format!(
        "{}/tests/data/u16_gray.tif",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert!(matches!(
        Cog::open_level(src, 9),
        Err(cog_window::Error::NoSuchLevel(9))
    ));
}

#[test]
fn rgb_pixel_interleaved() {
    let mut c = open("u8_rgb.tif");
    assert_eq!(c.samples_per_pixel(), 3);
    assert_eq!(c.epsg(), Some(4326));
    let r = c.read_window(Window::new(70, 70, 3, 2)).unwrap();
    let Pixels::U8(v) = r.data else { panic!() };
    for (i, k) in [1usize, 3, 7].into_iter().enumerate() {
        let idx = 70 * 300 + 71;
        assert_eq!(v[3 + i] as usize, idx * k % 251);
    }
}

#[test]
fn float_lzw_with_nodata() {
    let mut c = open("f32.tif");
    assert_eq!(c.epsg(), Some(2154));
    assert_eq!(c.nodata(), Some(-9999.0));
    let r = c.read_window(Window::new(0, 0, 300, 200)).unwrap();
    let Pixels::F32(v) = r.data else {
        panic!("expected f32")
    };
    assert_eq!(v[0], -1.0);
    assert_eq!(v[v.len() - 1], 1.0);
    assert!(v.windows(2).all(|p| p[0] <= p[1]));
}
