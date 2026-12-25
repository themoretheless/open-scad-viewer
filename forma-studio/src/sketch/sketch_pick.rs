pub fn nearest(points: &[[f64; 2]], closed: bool, p: [f64; 2]) -> Option<(usize, f64, f64)> {
    let count = points.len();
    if count < 2 {
        return None;
    }
    let mut best = None;
    for edge in 0..(if closed { count } else { count - 1 }) {
        let [ax, ay] = points[edge];
        let [bx, by] = points[(edge + 1) % count];
        let (dx, dy) = (bx - ax, by - ay);
        let len = dx * dx + dy * dy;
        if len == 0. {
            continue;
        }
        let t = (((p[0] - ax) * dx + (p[1] - ay) * dy) / len).clamp(0., 1.);
        let distance = (p[0] - ax - t * dx).hypot(p[1] - ay - t * dy);
        if distance.is_finite() && best.is_none_or(|(_, _, d)| distance < d) {
            best = Some((edge, t, distance));
        }
    }
    best
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    thread_local! {
        static POINTS:RefCell<Vec<[f64;2]>>=const {RefCell::new(Vec::new())};
        static HIT:RefCell<[f64;3]>=const {RefCell::new([0.;3])};
    }
    #[no_mangle]
    pub extern "C" fn reserve_pick_points(count: usize) -> *mut [f64; 2] {
        POINTS.with_borrow_mut(|p| {
            p.resize(count, [0.; 2]);
            p.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn nearest_sketch_edge(closed: u32, x: f64, y: f64) -> *const f64 {
        let result = POINTS.with_borrow(|p| super::nearest(p, closed != 0, [x, y]));
        result.map_or(std::ptr::null(), |(edge, t, distance)| {
            HIT.with_borrow_mut(|hit| {
                *hit = [edge as f64, t, distance];
                hit.as_ptr()
            })
        })
    }
}
