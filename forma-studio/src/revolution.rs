/// Coordinate on the radial side of a sketch axis (Y uses X as its radius).
pub fn profile_side(points: &[[f64; 2]], radial: usize, offset: f64) -> Option<f64> {
    let mut side = None;
    for point in points {
        let distance = point[radial] - offset;
        if distance.abs() > 1e-7 {
            let sign = distance.signum();
            if side.is_some_and(|s| s != sign) {
                return None;
            }
            side = Some(sign);
        }
    }
    Some(side.unwrap_or(1.))
}

pub fn radial_profile(points: &mut [[f64; 2]], radial: usize, offset: f64) {
    for p in points.iter_mut() {
        *p = [(p[radial] - offset).abs(), p[1 - radial]];
    }
    let area: f64 = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(p, q)| p[0] * q[1] - q[0] * p[1])
        .sum();
    if area < 0. {
        points.reverse();
    }
}

#[cfg(not(solid_palette_kernel))]
pub fn tool_source(
    points: &[[f64; 2]],
    axis: &str,
    offset: f64,
    angle: f64,
    segments: u64,
) -> Result<String, String> {
    use serde_json::json;
    let radial = match axis {
        "y" => 0,
        "x" => 1,
        _ => return Err("Unknown sketch axis".into()),
    };
    let s = profile_side(points, radial, offset).ok_or("Контур пересекает ось вращения")?;
    let matrix = if radial == 0 {
        json!([[s, 0, 0, offset], [0, 0, 1, 0], [0, -s, 0, 0], [0, 0, 0, 1]])
    } else {
        json!([[0, 0, 1, 0], [s, 0, 0, offset], [0, s, 0, 0], [0, 0, 0, 1]])
    };
    let mut profile = points.to_vec();
    radial_profile(&mut profile, radial, offset);
    Ok(format!(
        "multmatrix({matrix}) rotate_extrude(angle={angle},$fn={segments}) polygon({});",
        json!(profile)
    ))
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use std::cell::RefCell;
    thread_local! {static POINTS:RefCell<Vec<[f64;2]>>=const {RefCell::new(Vec::new())};}
    #[no_mangle]
    pub extern "C" fn reserve_revolve(count: usize) -> *mut [f64; 2] {
        POINTS.with_borrow_mut(|p| {
            p.resize(count, [0.; 2]);
            p.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn revolve_profile_side(radial: usize, offset: f64) -> f64 {
        POINTS.with_borrow(|p| super::profile_side(p, radial, offset).unwrap_or(0.))
    }
    #[no_mangle]
    pub extern "C" fn revolve_radial_profile(radial: usize, offset: f64) {
        POINTS.with_borrow_mut(|p| super::radial_profile(p, radial, offset))
    }
}
