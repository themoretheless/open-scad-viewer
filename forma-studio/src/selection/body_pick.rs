use crate::orbit_projection::OrbitProjection;

/// Screen-space barycentric coordinates give depth along the orthographic picking ray.
fn distance(camera: OrbitProjection, [x, y]: [f64; 2], triangle: [[f64; 3]; 3]) -> Option<f64> {
    let [a, b, c] = triangle.map(|p| camera.point(p));
    let det = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if det.abs() < 1e-10 {
        return None;
    }
    let u = ((x - a[0]) * (c[1] - a[1]) - (y - a[1]) * (c[0] - a[0])) / det;
    let v = ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) / det;
    let d = 1e6 - (a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]));
    (u >= 0. && v >= 0. && u + v <= 1. && d >= 0. && d.is_finite()).then_some(d)
}

pub fn nearest(
    triangles: impl Iterator<Item = [[f64; 3]; 3]>,
    yaw: f64,
    pitch: f64,
    point: [f64; 2],
) -> Option<(usize, f64)> {
    let projection = OrbitProjection::new(yaw, pitch);
    triangles
        .enumerate()
        .filter_map(|(i, t)| distance(projection, point, t).map(|d| (i, d)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    const LIMIT: usize = 256;
    thread_local! { static BUFFER:RefCell<[f64;9*LIMIT]>=const{RefCell::new([0.;9*LIMIT])}; }
    #[no_mangle]
    pub extern "C" fn pick_triangles_buffer() -> *mut f64 {
        BUFFER.with_borrow_mut(|b| b.as_mut_ptr())
    }
    #[no_mangle]
    pub extern "C" fn pick_triangles(count: usize, yaw: f64, pitch: f64, x: f64, y: f64) -> i32 {
        BUFFER.with_borrow_mut(|b| {
            let tris = b[..count.min(LIMIT) * 9]
                .as_chunks::<9>()
                .0
                .iter()
                .map(|t| *t.as_chunks::<3>().0.first_chunk::<3>().unwrap());
            if let Some((i, d)) = super::nearest(tris, yaw, pitch, [x, y]) {
                b[0] = d;
                i as i32
            } else {
                -1
            }
        })
    }
}
