// Signed distances are expressed in the coordinate system of the sketch.
pub type Vector = [f64; 3];
pub const MIN_HEIGHT: f64 = 1e-5;

#[derive(Clone, Copy)]
pub struct SketchPlane {
    pub origin: Vector,
    pub u: Vector,
    pub v: Vector,
}

impl SketchPlane {
    #[cfg(not(solid_palette_kernel))]
    pub const XY: Self = Self {
        origin: [0.; 3],
        u: [1., 0., 0.],
        v: [0., 1., 0.],
    };
    fn normal(self) -> Option<Vector> {
        let [a, b, c] = self.u;
        let [d, e, f] = self.v;
        unit([b * f - c * e, c * d - a * f, a * e - b * d])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u8)]
pub enum Error {
    Body = 1,
    Height,
    Normal,
    Parallel,
    Unreachable,
    Coincident,
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: Vector) -> Option<Vector> {
    let len = v[0].hypot(v[1]).hypot(v[2]);
    (len.is_finite() && len > 0.).then(|| v.map(|x| x / len))
}
pub fn to_body(
    plane: SketchPlane,
    offset: f64,
    positions: &[f64],
    far: bool,
) -> Result<f64, Error> {
    let n = plane.normal().ok_or(Error::Body)?;
    if positions.len() < 3 {
        return Err(Error::Body);
    }
    let base = dot(plane.origin, n) + offset;
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in positions.chunks_exact(3) {
        let height = dot([p[0], p[1], p[2]], n) - base;
        lo = lo.min(height);
        hi = hi.max(height);
    }
    let eps = 1e-7;
    let height = if hi <= eps && lo < -eps {
        if far {
            lo
        } else {
            hi
        }
    } else if lo >= -eps && !far {
        lo
    } else {
        hi
    };
    if height.is_finite() && height.abs() >= MIN_HEIGHT {
        Ok(height)
    } else {
        Err(Error::Height)
    }
}

pub fn to_plane(
    plane: SketchPlane,
    offset: f64,
    origin: Vector,
    normal: Vector,
) -> Result<f64, Error> {
    let n = plane.normal().ok_or(Error::Normal)?;
    let m = unit(normal).ok_or(Error::Normal)?;
    if !offset.is_finite() {
        return Err(Error::Normal);
    }
    let direction = dot(n, m);
    if direction.abs() < 1e-9 {
        return Err(Error::Parallel);
    }
    let displacement = std::array::from_fn(|i| origin[i] - (plane.origin[i] + offset * n[i]));
    let height = dot(displacement, m) / direction;
    if !height.is_finite() {
        return Err(Error::Unreachable);
    }
    if height.abs() < MIN_HEIGHT {
        return Err(Error::Coincident);
    }
    Ok(height)
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use super::*;
    use std::cell::RefCell;
    thread_local! {static NUMBERS:RefCell<Vec<f64>>=const {RefCell::new(Vec::new())};}
    #[no_mangle]
    pub extern "C" fn reserve_extrusion(count: usize) -> *mut f64 {
        NUMBERS.with_borrow_mut(|v| {
            v.resize(count, 0.);
            v.as_mut_ptr()
        })
    }
    // Buffer: result, sketch origin, U, V, offset, followed by vertices or target plane.
    #[no_mangle]
    pub extern "C" fn extrusion_distance(kind: u32) -> u8 {
        NUMBERS.with_borrow_mut(|v| {
            if v.len() < 11 {
                return Error::Normal as u8;
            }
            let vector = |i: usize| [v[i], v[i + 1], v[i + 2]];
            let plane = SketchPlane {
                origin: vector(1),
                u: vector(4),
                v: vector(7),
            };
            let result = match kind {
                0 | 1 => to_body(plane, v[10], &v[11..], kind == 1),
                2 if v.len() == 17 => to_plane(plane, v[10], vector(11), vector(14)),
                _ => Err(Error::Normal),
            };
            match result {
                Ok(h) => {
                    v[0] = h;
                    0
                }
                Err(e) => e as u8,
            }
        })
    }
}
