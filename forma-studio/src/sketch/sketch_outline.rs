#[derive(Clone, Copy)]
pub enum Outline {
    Rectangle,
    Circle,
    Semicircle,
}

pub fn points(shape: Outline, a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    if matches!(shape, Outline::Rectangle) {
        return vec![a, [b[0], a[1]], b, [a[0], b[1]]];
    }
    let radius = (b[0] - a[0]).hypot(b[1] - a[1]);
    let count = if matches!(shape, Outline::Circle) {
        64
    } else {
        33
    };
    (0..count)
        .map(|i| {
            let angle = i as f64 * std::f64::consts::PI / 32.;
            let (sin, cos) = angle.sin_cos();
            [a[0] + radius * cos, a[1] + radius * sin]
        })
        .collect()
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn sketch_outline(kind: u32, ax: f64, ay: f64, bx: f64, by: f64) -> *const [f64; 2] {
    let shape = match kind {
        0 => Outline::Rectangle,
        1 => Outline::Circle,
        2 => Outline::Semicircle,
        _ => return std::ptr::null(),
    };
    publish(points(shape, [ax, ay], [bx, by]))
}

#[cfg(solid_palette_kernel)]
thread_local! { static OUTPUT: std::cell::RefCell<Vec<[f64; 2]>> = const { std::cell::RefCell::new(Vec::new()) }; }

#[cfg(solid_palette_kernel)]
fn publish(points: Vec<[f64; 2]>) -> *const [f64; 2] {
    OUTPUT.with_borrow_mut(|output| {
        *output = points;
        output.as_ptr()
    })
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn sketch_point_count() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

// The standalone WASM kernel also runs before the larger geometry bridge initializes.
#[cfg(solid_palette_kernel)]
#[path = "../../../crates/planar-geometry/src/sketch_curve_sampling.rs"]
mod sampling;

#[cfg(not(solid_palette_kernel))]
use planar_geometry::sketch_shapes as sampling;

pub fn sample_curve(
    center: [f64; 2],
    radius: f64,
    start: f64,
    sweep: f64,
    circle: bool,
) -> Option<Vec<[f64; 2]>> {
    let kind = if circle {
        sampling::CurveKind::Circle
    } else {
        sampling::CurveKind::Arc
    };
    sampling::sample(kind, center, radius, start, sweep).ok()
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn sample_sketch_curve(
    cx: f64,
    cy: f64,
    radius: f64,
    start: f64,
    sweep: f64,
    circle: u32,
) -> *const [f64; 2] {
    sample_curve([cx, cy], radius, start, sweep, circle != 0).map_or(std::ptr::null(), publish)
}

#[cfg(solid_palette_kernel)]
#[no_mangle]
pub extern "C" fn sample_slot(ax: f64, ay: f64, bx: f64, by: f64, width: f64) -> *const [f64; 2] {
    sampling::slot([ax, ay], [bx, by], width).map_or(std::ptr::null(), publish)
}
