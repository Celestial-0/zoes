//! The sky behind a worktree being made: a silver galaxy among stars at night, a sun over blue sky and clouds by day,
//! ordered-dithered with one cell per two points.

const BAYER: [u8; 64] = [
    0, 48, 12, 60, 3, 51, 15, 63, 32, 16, 44, 28, 35, 19, 47, 31, 8, 56, 4, 52, 11, 59, 7, 55, 40, 24, 36, 20, 43, 27, 39, 23, 2, 50, 14, 62, 1, 49, 13, 61,
    34, 18, 46, 30, 33, 17, 45, 29, 10, 58, 6, 54, 9, 57, 5, 53, 42, 26, 38, 22, 41, 25, 37, 21,
];
/// The design's canvas opacity, by night and by day.
const OPACITY: (f64, f64) = (0.97, 0.85);

fn clamp(n: f64) -> f64 {
    n.clamp(0., 1.)
}

/// One channel as a canvas stores it.
fn byte(v: f64) -> u8 {
    if v.is_nan() { 0 } else { v.clamp(0., 255.).round_ties_even() as u8 }
}

fn galaxy(x: f64, y: f64, threshold: f64, grain: f64) -> [f64; 4] {
    let u = x * 0.91 - y * 0.415;
    let v = (x * 0.415 + y * 0.91) * 2.45;
    let radius = (u * u + v * v).sqrt();
    let theta = v.atan2(u) + 3.8 * (1. + radius * 11.).ln();
    let arm = (2. * theta + 0.25 * (u * 45. + v * 20.).sin()).cos();
    let core = (-radius * 18.).exp();
    let light = (-radius * 4.4).exp() * (0.54 + 0.41 * arm + 0.18 * (4. * theta).cos() + grain * 0.7) + core;
    let level = (clamp(light) * 5. + threshold).floor() / 5.;
    let core_light = (-radius * 11.).exp();
    let silver = 135. + 94. * core_light + 20. * arm;
    [silver + 30. * core_light, silver, silver - 39. * core_light, 215. * level]
}

fn cloud_line(x: f64, layer: usize, aspect: f64) -> f64 {
    let layer = layer as f64;
    let edge = (x - 0.5).abs() * 2.;
    let mut top = 1_f64;
    for k in -2..26 {
        let k = f64::from(k);
        let cx = (k + layer * 0.35) / 23.;
        let radius = 0.055 + 0.105 * (0.5 + 0.5 * (8.34 * k + layer * 5.3).sin());
        let h = radius.powi(2) - ((x - cx) * aspect).powi(2);
        if h > 0. {
            top = top.min(0.86 + layer * 0.095 - edge * edge * 0.25 + 0.04 * (15. * cx + layer * 3.).sin() - h.sqrt());
        }
    }
    top
}

/// The sky `width` × `height` cells, as straight RGBA rows.
pub(super) fn cells(width: usize, height: usize, day: bool) -> Vec<u8> {
    let mut data = vec![0_u8; width * height * 4];
    let (w, h) = (width as f64, height as f64);
    let aspect = w / h;
    let scale = aspect.min(1.);
    let mut seed: u64 = 45;
    let mut random = || {
        seed = seed * 16807 % 2_147_483_647;
        seed as f64 / 2_147_483_647.
    };
    let set = |data: &mut [u8], at: usize, rgba: [f64; 4]| {
        if let Some(px) = data.get_mut(at * 4..at * 4 + 4) {
            px.copy_from_slice(&rgba.map(byte));
        }
    };
    for i in 0..width {
        let x = i as f64 / w;
        let clouds: Vec<f64> = if day { (0..4).map(|layer| cloud_line(x, layer, aspect)).collect() } else { Vec::new() };
        let dx = (x - 0.78) * aspect / scale;
        for j in 0..height {
            let y = j as f64 / h;
            let dy = (y - 0.225) / scale;
            let threshold = (f64::from(BAYER[(j % 8) * 8 + i % 8]) + 0.5) / 64.;
            let fade = clamp(7. * (x - 0.5).powi(2) + 9. * (y - 0.5).powi(2) - 0.15);
            let at = j * width + i;
            if day {
                let r = (dx * dx + dy * dy).sqrt();
                if let Some(layer) = clouds.iter().rposition(|top| y > *top) {
                    let shade = (2. * clamp((y - clouds[layer]) * 7.) + threshold).floor() * 2.;
                    set(&mut data, at, [255. - 15. * shade, 255. - 9. * shade, 255. - 2. * shade, 205.]);
                } else if r < 0.055 {
                    set(&mut data, at, [255., 197. + threshold * 30., 110. + threshold * 52., 250.]);
                } else {
                    let glow = (-r * 10.).exp();
                    let blue = (3. * clamp(0.92 - y * 1.35 - glow) + threshold).floor() * 2.;
                    set(&mut data, at, [87., 168., 246., 29. * blue + 40. * fade]);
                }
            } else {
                let mut rgba = galaxy(dx, dy, threshold, random() - 0.5);
                let nebula = 0.24 * (-7. * x - 28. * (y - 0.83 + 0.09 * (x * 13.).sin()).powi(2)).exp();
                if nebula > threshold {
                    set(&mut data, at, [167., 167., 167., 75.]);
                    continue;
                }
                rgba[3] *= fade;
                if random() < 0.005 * fade + rgba[3] * 0.00024 {
                    set(&mut data, at, [235., 235., 235., 75. + random() * 180.]);
                } else {
                    set(&mut data, at, rgba);
                }
            }
        }
    }
    if !day {
        for _ in 0..width.div_ceil(40) {
            let x = (random() * (w - 8.)).floor() as usize + 4;
            let y = (random() * (h - 8.)).floor() as usize + 4;
            if (x as f64 / w - 0.5).abs() < 0.23 && (y as f64 / h - 0.5).abs() < 0.28 {
                continue;
            }
            for d in -3_isize..=3 {
                let pixel = [245., 245., 245., 255. / (1. + (d * d) as f64)];
                set(&mut data, (y * width + x).wrapping_add_signed(d), pixel);
                set(&mut data, (y.wrapping_add_signed(d)) * width + x, pixel);
            }
        }
    }
    data
}

/// The sky `cols` × `rows` cells, each `cell` pixels square, as straight BGRA for a `RenderImage`, faded as the design's canvas is.
pub(super) fn image(cols: usize, rows: usize, cell: usize, day: bool) -> image::RgbaImage {
    let sky = cells(cols, rows, day);
    let (sky, _) = sky.as_chunks::<4>();
    let opacity = if day { OPACITY.1 } else { OPACITY.0 };
    let (width, height) = (cols * cell, rows * cell);
    let mut out = vec![0_u8; width * height * 4];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let [r, g, b, a] = sky[(i / width / cell) * cols + i % width / cell];
        *px = [b, g, r, byte(f64::from(a) * opacity)];
    }
    image::RgbaImage::from_raw(width as u32, height as u32, out).expect("buffer matches its size")
}

#[cfg(test)]
mod tests {
    use super::{cells, image};

    fn sum(data: &[u8]) -> u64 {
        data.iter().enumerate().map(|(i, b)| (i as u64 % 9973 + 1) * u64::from(*b)).sum()
    }

    /// Read off the design's own `paint` in `dither.js` on a 381 × 482 canvas.
    #[test]
    fn the_night_sky_matches_the_design_pixel_for_pixel() {
        assert_eq!(sum(&cells(381, 482, false)), NIGHT);
    }

    #[test]
    fn the_day_sky_matches_the_design_pixel_for_pixel() {
        assert_eq!(sum(&cells(381, 482, true)), DAY);
    }

    #[test]
    fn the_night_sky_stays_neutral_or_warm() {
        for px in cells(381, 482, false).as_chunks::<4>().0.iter().filter(|p| p[3] > 0) {
            assert!(px[0] >= px[1] && px[1] >= px[2], "{px:?}");
        }
    }

    #[test]
    fn each_cell_fills_its_square_in_bgra() {
        let sky = cells(4, 3, true);
        let img = image(4, 3, 2, true);
        assert_eq!(img.dimensions(), (8, 6));
        let (cell, px) = (&sky[5 * 4..5 * 4 + 4], img.get_pixel(3, 3).0);
        assert_eq!([px[0], px[1], px[2]], [cell[2], cell[1], cell[0]]);
        assert_eq!(img.get_pixel(2, 2), img.get_pixel(3, 3));
    }

    const NIGHT: u64 = 385_282_644_160;
    const DAY: u64 = 666_602_195_386;
}
