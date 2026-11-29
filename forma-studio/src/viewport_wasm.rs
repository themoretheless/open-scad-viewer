use crate::orbit_projection::OrbitProjection;
use std::cell::Cell;

thread_local! {
    static BASIS: Cell<[f64;4]> = const {Cell::new([0.;4])};
    static POINT: Cell<[f64;3]> = const {Cell::new([0.;3])};
}

#[no_mangle]
pub extern "C" fn orbit_basis(yaw: f64, pitch: f64) -> *const f64 {
    let p = OrbitProjection::new(yaw, pitch);
    BASIS.with(|b| {
        b.set([p.yaw_cos, p.yaw_sin, p.pitch_cos, p.pitch_sin]);
        b.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn orbit_point(
    yaw_cos: f64,
    yaw_sin: f64,
    pitch_cos: f64,
    pitch_sin: f64,
    x: f64,
    y: f64,
    z: f64,
) -> *const f64 {
    let p = OrbitProjection {
        yaw_cos,
        yaw_sin,
        pitch_cos,
        pitch_sin,
    };
    POINT.with(|v| {
        v.set(p.point([x, y, z]));
        v.as_ptr().cast()
    })
}

#[no_mangle]
pub extern "C" fn orbit_face_shade(x: f64, y: f64, depth: f64) -> f64 {
    crate::orbit_projection::face_shade([x, y, depth])
}

#[no_mangle]
pub extern "C" fn orbit_drag(yaw: f64, pitch: f64, dx: f64, dy: f64) -> *const f64 {
    let [next_yaw, next_pitch] = crate::orbit_projection::drag_angles(yaw, pitch, dx, dy);
    POINT.with(|p| {
        p.set([next_yaw, next_pitch, 0.]);
        p.as_ptr().cast()
    })
}
