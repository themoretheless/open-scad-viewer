use super::*;
use std::f64::consts::FRAC_1_SQRT_2;

const BAND: f64 = 1e-5;

/// Whole turns of a profile around Z, moved by a rotation and a shift. The profile is `[radius, height, weight]`.
fn turned(profile: &[[f64; 3]], knots: Vec<f64>, frame: [[f64; 3]; 3], shift: [f64; 3]) -> Surface {
    let ring = [[1., 0.], [1., 1.], [0., 1.], [-1., 1.], [-1., 0.], [-1., -1.], [0., -1.], [1., -1.], [1., 0.]];
    let weight = |i: usize| if i % 2 == 0 { 1. } else { FRAC_1_SQRT_2 };
    let point = |p: [f64; 3]| (0..3).map(|k| shift[k] + (0..3).map(|j| frame[j][k] * p[j]).sum::<f64>()).collect();
    Surface {
        degree_u: 2,
        degree_v: knots.len() - profile.len() - 1,
        knots_u: vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.],
        knots_v: knots,
        control_points: ring.iter().map(|[x, y]| profile.iter().map(|[r, z, _]| point([x * r, y * r, *z])).collect()).collect(),
        weights: (0..9).map(|i| profile.iter().map(|p| weight(i) * p[2]).collect()).collect(),
        periodic_u: false,
        periodic_v: false,
    }
}
fn ball(radius: f64, frame: [[f64; 3]; 3], shift: [f64; 3]) -> Surface {
    let half = FRAC_1_SQRT_2;
    let profile = [[0., -1., 1.], [1., -1., half], [1., 0., 1.], [1., 1., half], [0., 1., 1.]];
    turned(&profile.map(|[r, z, w]| [r * radius, z * radius, w]), vec![0., 0., 0., 1., 1., 2., 2., 2.], frame, shift)
}
/// A tube of radius 5 whose seam and knots lie along its axis.
fn tube(frame: [[f64; 3]; 3]) -> Surface {
    turned(&[[5., -10., 1.], [5., 10., 1.]], vec![0., 0., 1., 1.], frame, [0.; 3])
}
/// The axis of the turn along Y of the sheet, and the seam on the side of the viewer.
const LYING: [[f64; 3]; 3] = [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]];
const UPRIGHT: [[f64; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
/// Neither its poles nor its knots lie at special places of the sheet.
const TILTED: [[f64; 3]; 3] = [[2. / 3., -1. / 3., 2. / 3.], [2. / 3., 2. / 3., -1. / 3.], [-1. / 3., 2. / 3., 2. / 3.]];

fn asked(surface: &Occluder, at: [f64; 3]) -> Answer {
    surface.hides(at, BAND, 2048, |_| Ok(true)).unwrap()
}

#[test]
fn a_ball_hides_what_lies_inside_its_outline() {
    let (radius, center) = (7., [120., -45., 3.]);
    let surface = Occluder::new(&ball(radius, TILTED, center)).unwrap();
    let mut seed = 7u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut most = 0;
    for turn in 0..4000 {
        // Every other place lies near the outline, on either side of it.
        let from = if turn % 2 == 0 { radius * 1.2 * next().sqrt() } else { radius + (next() - 0.5) * 10f64.powi(-(turn % 7) - 1) };
        let angle = next() * std::f64::consts::TAU;
        let depth = (next() - 0.5) * 3. * radius;
        let at = [center[0] + from * angle.cos(), center[1] + from * angle.sin(), center[2] + depth];
        let answer = asked(&surface, at);
        let inside = radius - from;
        let top = (radius * radius - from * from).max(0.).sqrt() - depth;
        if inside < BAND || top < BAND {
            assert!(!answer.hides, "{at:?}: {inside} inside the outline, {top} below the ball");
        } else if inside > 8. * BAND && top > 0.02 {
            assert!(answer.hides, "{at:?}: {inside} inside the outline, {top} below the ball");
        }
        assert!(answer.cells < 700, "{at:?}: {inside} inside the outline took {} cells", answer.cells);
        most = most.max(answer.cells);
    }
    assert!(most > 1);
}
#[test]
fn each_layer_is_asked_and_the_place_is_named() {
    let source = ball(7., TILTED, [0.; 3]);
    let surface = Occluder::new(&source).unwrap();
    let at = [1.3, -2.2, -20.];
    let mut asked = vec![];
    let answer = surface.hides(at, BAND, 2048, |uv| {
        asked.push(uv);
        Ok(false)
    });
    assert!(!answer.unwrap().hides);
    // The near side first and then the far one, both of them right above the place.
    let depth = (49f64 - 1.3 * 1.3 - 2.2 * 2.2).sqrt();
    assert_eq!(asked.len(), 2);
    for (uv, z) in asked.iter().zip([depth, -depth]) {
        assert!(uv.iter().all(|[low, high]| low < high && high - low < 1e-4), "{uv:?}");
        let point = source.evaluate((uv[0][0] + uv[0][1]) / 2., (uv[1][0] + uv[1][1]) / 2.).unwrap().point;
        for (value, expected) in point.iter().zip([at[0], at[1], z]) {
            assert!((value - expected).abs() < 1e-3, "{point:?}");
        }
    }
    let same = |a: Rectangle, b: Rectangle| (0..2).all(|k| (a[k][0] - b[k][0]).abs() < 1e-3);
    let far = |depth: f64| surface.hides([at[0], at[1], depth], BAND, 2048, |uv| Ok(same(uv, asked[1]))).unwrap();
    assert!(far(-20.).hides && !far(0.).hides);
}
#[test]
fn the_band_around_a_place_has_to_be_covered() {
    let plate = |high: f64| Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![vec![vec![0., 0., high], vec![0., 9., high]], vec![vec![9., 0., high + 1.], vec![9., 9., high]]],
        weights: vec![vec![1., 2.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    let surface = Occluder::new(&plate(4.)).unwrap();
    assert_eq!(surface.bounds(), [[0., 9.], [0., 9.], [4., 5.]]);
    for (inside, expected) in [(-1., false), (-BAND, false), (0., false), (0.5 * BAND, false), (8. * BAND, true), (1., true)] {
        assert_eq!(asked(&surface, [inside, 4., 0.]).hides, expected, "{inside}");
        assert_eq!(asked(&surface, [4., 9. - inside, 0.]).hides, expected, "{inside}");
    }
    let level = Occluder::new(&Surface { weights: vec![vec![1.; 2]; 2], ..plate(4.) }).unwrap();
    // Bilinear: the height over the middle is 4.25.
    for (below, expected) in [(-1., false), (0., false), (0.5 * BAND, false), (BAND, false), (3. * BAND, true), (1., true)] {
        assert_eq!(asked(&level, [4.5, 4.5, 4.25 - below]).hides, expected, "{below}");
    }
}
#[test]
fn a_place_under_a_knot_or_a_seam_is_covered_from_both_sides() {
    let surface = Occluder::new(&tube(LYING)).unwrap();
    let mut asked = vec![];
    let answer = surface.hides([0., 1., -8.], BAND, 2048, |uv| {
        asked.push(uv);
        Ok(true)
    });
    assert!(answer.unwrap().hides);
    assert_eq!(asked.len(), 2);
    asked.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]));
    assert!(asked[0][0][0] == 0. && asked[0][0][1] < 1e-4 && asked[1][0][0] > 3.9999 && asked[1][0][1] == 4., "{asked:?}");
    // The far side has a knot there, and a face without the seam does not reach over it.
    let far = surface.hides([0., 1., -8.], BAND, 2048, |uv| Ok((uv[0][0] - 2.).abs() < 1e-4 || (uv[0][1] - 2.).abs() < 1e-4));
    assert!(far.unwrap().hides);
    let mut open = tube(LYING);
    open.weights[8] = vec![1.5; 2];
    let open = Occluder::new(&open).unwrap();
    assert!(!open.hides([0., 1., -8.], BAND, 2048, |uv| Ok(uv[0][0] < 1. || uv[0][1] > 3.)).unwrap().hides);
}
#[test]
fn a_wall_seen_edge_on_hides_nothing_and_ends_the_search() {
    let surface = Occluder::new(&tube(UPRIGHT)).unwrap();
    let mut most = 0;
    for turn in 0..200 {
        let angle = f64::from(turn) * 0.0317;
        for from in [5., 5. - 1e-9, 5. + 1e-6, 5. - 1e-4, 4.9] {
            let answer = asked(&surface, [from * angle.cos(), from * angle.sin(), -20.]);
            assert!(!answer.hides);
            most = most.max(answer.cells);
        }
    }
    assert!(most < 200, "{most}");
}
#[test]
fn a_search_without_cells_proves_nothing() {
    let surface = Occluder::new(&ball(7., TILTED, [0.; 3])).unwrap();
    let answer = surface.hides([1., 2., -20.], BAND, 3, |_| Ok(true)).unwrap();
    assert!(!answer.hides && answer.cells == 3);
    assert!(surface.hides([1., f64::NAN, 0.], BAND, 3, |_| Ok(true)).is_err());
    assert!(surface.hides([1., 2., 0.], 0., 3, |_| Ok(true)).is_err());
}
