//! The lens found from synthetic photos of a chessboard.
use super::*;

/// Photo of a printed board on a grey textured table.
fn board_photo(lens: &Calibration, pose: &Pose, columns: usize, rows: usize, seed: u64) -> Image {
    let mut rng = Rng(seed);
    let to_world = crate::math::tr(pose.rotation);
    let center = pose.center();
    let shade = |x: f64, y: f64| {
        let ray = lens.unproject_pixel([x, y]).unwrap();
        let ray = mv(to_world, [ray[0], ray[1], 1.]);
        let t = -center[2] / ray[2];
        let (u, v) = (center[0] + t * ray[0], center[1] + t * ray[1]);
        let (i, j) = (u.floor() as i64, v.floor() as i64);
        let inside = i >= -1 && j >= -1 && i < columns as i64 && j < rows as i64;
        // Light falls off across the board.
        let light = 1. - 0.03 * u;
        if inside {
            light * if (i + j) % 2 == 0 { 0.12 } else { 0.9 }
        } else if u > -1.6 && v > -1.6 && u < columns as f64 + 0.6 && v < rows as f64 + 0.6 {
            light * 0.9
        } else {
            0.35 + 0.2 * wall(1, u / 3., v / 3.)
        }
    };
    let mut rgb = Vec::with_capacity(lens.width * lens.height * 3);
    for y in 0..lens.height {
        for x in 0..lens.width {
            let mean: f64 = (0..9)
                .map(|k| {
                    let (dx, dy) = ((k % 3) as f64 / 3. - 1. / 3., (k / 3) as f64 / 3. - 1. / 3.);
                    shade(x as f64 + dx, y as f64 + dy) / 9.
                })
                .sum();
            let value = 255. * mean + 2. * rng.gauss();
            rgb.extend([value.clamp(0., 255.) as u8; 3]);
        }
    }
    Image {
        width: lens.width,
        height: lens.height,
        rgb,
        focal: 500.,
    }
}

#[test]
fn photos_of_a_chessboard_calibrate_the_lens() {
    use crate::calibration::{ChessboardPattern, calibrate_chessboard, detect_chessboard};
    let lens = truth();
    let pattern = ChessboardPattern {
        columns: 8,
        rows: 6,
        square: 1.,
    };
    let views: Vec<_> = (0..8)
        .map(|i| {
            let a = i as f64 * 0.9;
            let tilt = 4.5 + 0.5 * (i % 2) as f64;
            let center = [3.5 + tilt * a.cos(), 2.5 + tilt * a.sin(), -11.5];
            let z = unit(sub([3.5, 2.5, 0.], center));
            let x = unit(cross([0.2 * a.sin(), 1., 0.], z));
            let pose = Pose {
                rotation: [x, cross(z, x), z],
                translation: [0.; 3],
            };
            let pose = with_center(pose, center);
            let image = board_photo(&lens, &pose, 8, 6, 40 + i);
            let corners = detect_chessboard(&image, &pattern)
                .unwrap_or_else(|| panic!("view {i} has no board"));
            // Every corner of the board is found once, to a small part of a pixel.
            let mut squared = 0.;
            for p in pattern.points() {
                let q = project_calibrated(&lens, &pose, p).unwrap();
                let near = corners
                    .iter()
                    .map(|c| (c[0] - q[0]).hypot(c[1] - q[1]))
                    .fold(f64::INFINITY, f64::min);
                squared += near * near;
            }
            let rms = (squared / corners.len() as f64).sqrt();
            assert!(rms < 0.2, "view {i}: {rms}");
            corners
        })
        .collect();
    let result = calibrate_chessboard(&pattern, &views, 640, 480, &Default::default()).unwrap();
    let c = &result.calibration;
    assert!(result.rms < 0.2, "{}", result.rms);
    assert!(
        (c.fx - lens.fx).abs() < 3. && (c.fy - lens.fy).abs() < 3.,
        "{c:?}"
    );
    assert!(
        (c.cx - lens.cx).abs() < 3. && (c.cy - lens.cy).abs() < 3.,
        "{c:?}"
    );
    assert!((c.k1 - lens.k1).abs() < 0.02, "{c:?}");
}

#[test]
fn a_photo_without_the_whole_board_has_no_corners() {
    use crate::calibration::{ChessboardPattern, detect_chessboard};
    let lens = round();
    let pose = with_center(
        Pose {
            rotation: crate::math::ID,
            translation: [0.; 3],
        },
        [3.5, 2.5, -11.],
    );
    let image = board_photo(&lens, &pose, 8, 6, 3);
    let find = |columns, rows| {
        detect_chessboard(
            &image,
            &ChessboardPattern {
                columns,
                rows,
                square: 1.,
            },
        )
    };
    assert_eq!(find(8, 6).unwrap().len(), 48);
    // The board turned on its side is the same board.
    assert_eq!(find(6, 8).unwrap().len(), 48);
    assert!(find(7, 6).is_none() && find(9, 6).is_none());
    let blank = Image {
        rgb: vec![128; image.rgb.len()],
        ..image
    };
    assert!(
        detect_chessboard(
            &blank,
            &ChessboardPattern {
                columns: 8,
                rows: 6,
                square: 1.
            }
        )
        .is_none()
    );
}
