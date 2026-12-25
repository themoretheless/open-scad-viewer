//! World-space outline of Solid's axis-aligned cutting plane.
pub fn radius(points: &[[f64; 3]]) -> f64 {
    points
        .iter()
        .map(|p| p[0].hypot(p[1]).hypot(p[2]))
        .fold(0., f64::max)
}
pub fn corners(axis: usize, distance: f64, radius: f64) -> [[f64; 3]; 4] {
    let size = radius + 10.;
    [[-size, -size], [size, -size], [size, size], [-size, size]].map(|[u, v]| match axis {
        0 => [distance, -v, u],
        1 => [-v, distance, -u],
        _ => [-v, u, distance],
    })
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::{Cell, RefCell};
    const LIMIT: usize = 256;
    thread_local! {
        static POINTS: RefCell<[[f64;3];LIMIT]> = const {RefCell::new([[0.;3];LIMIT])};
        static CORNERS: Cell<[[f64;3];4]> = const {Cell::new([[0.;3];4])};
    }
    #[no_mangle]
    pub extern "C" fn split_points_buffer() -> *mut f64 {
        POINTS.with_borrow_mut(|p| p.as_mut_ptr().cast())
    }
    #[no_mangle]
    pub extern "C" fn split_radius(count: usize) -> f64 {
        POINTS.with_borrow(|p| super::radius(&p[..count.min(LIMIT)]))
    }
    #[no_mangle]
    pub extern "C" fn split_corners(axis: usize, distance: f64, radius: f64) -> *const f64 {
        CORNERS.with(|c| {
            c.set(super::corners(axis, distance, radius));
            c.as_ptr().cast()
        })
    }
}

#[cfg(not(solid_palette_kernel))]
pub fn draw_outline(
    shapes: &mut Vec<(Vec<[f64; 2]>, String)>,
    corners: [[f64; 2]; 4],
    center: [f64; 2],
    width: f64,
    height: f64,
) {
    shapes.push((corners.to_vec(), "#ffc9771f".into()));
    for i in 0..4 {
        let [x, y] = corners[i];
        let [a, b] = corners[(i + 1) % 4];
        let length = (a - x).hypot(b - y);
        if !length.is_finite() || length <= f64::EPSILON {
            continue;
        }
        let (dx, dy) = ((a - x) / length, (b - y) / length);
        // Bound the dash count to the visible rectangle, even for distant translated bodies.
        let (mut first, mut last) = (0_f64, length);
        for (origin, direction, limit) in [(x, dx, width), (y, dy, height)] {
            if direction.abs() > f64::EPSILON {
                let low = -origin / direction;
                let high = (limit - origin) / direction;
                first = first.max(low.min(high));
                last = last.min(high.max(low));
            } else if !(0. ..=limit).contains(&origin) {
                last = -1.;
            }
        }
        if first >= last {
            continue;
        }
        let start = [x + dx * first, y + dy * first];
        let mut phase = -first.rem_euclid(8.);
        while phase < last - first {
            let left = phase.max(0.);
            let right = (phase + 5.).min(last - first);
            if left < right {
                let point =
                    |t: f64, n: f64| [start[0] + dx * t - dy * n, start[1] + dy * t + dx * n];
                shapes.push((
                    vec![
                        point(left, 0.5),
                        point(right, 0.5),
                        point(right, -0.5),
                        point(left, -0.5),
                    ],
                    "#ffc977".into(),
                ));
            }
            phase += 8.;
        }
    }
    shapes.push((
        (0..16)
            .map(|i| {
                let (s, c) = (std::f64::consts::TAU * f64::from(i) / 16.).sin_cos();
                [center[0] + 5. * c, center[1] + 5. * s]
            })
            .collect(),
        "#ffc977".into(),
    ));
}
