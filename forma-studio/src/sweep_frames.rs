//! Transport a profile along sampled path stations using double reflection.
pub type Point = [f64; 3];
pub fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
pub fn add(a: Point, b: Point, k: f64) -> Point {
    std::array::from_fn(|i| a[i] + k * b[i])
}
pub fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: Point) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}
pub fn unit(a: Point) -> Point {
    let length = norm(a);
    if length > 0. {
        a.map(|v| v / length)
    } else {
        a
    }
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub origin: Point,
    pub t: Point,
    pub r: Point,
    pub s: Point,
}

pub fn frames(
    points: &[Point],
    initial: Point,
    closed: bool,
    start: Option<Point>,
    end: Option<Point>,
) -> Result<Vec<Frame>, &'static str> {
    if points.len() < 2 {
        return Err("The sweep path needs two distinct points.");
    }
    let directions: Vec<_> = points
        .windows(2)
        .map(|pair| unit(sub(pair[1], pair[0])))
        .collect();
    let last = directions.len() - 1;
    let seam = unit(add(directions[last], directions[0], 1.));
    let mut tangents = vec![start.unwrap_or(if closed { seam } else { directions[0] })];
    tangents.extend(directions.windows(2).map(|p| unit(add(p[0], p[1], 1.))));
    tangents.push(end.unwrap_or(if closed { seam } else { directions[last] }));
    let mut r = unit(add(initial, tangents[0], -dot(initial, tangents[0])));
    let mut out = Vec::with_capacity(points.len());
    for (i, (&origin, &t)) in points.iter().zip(&tangents).enumerate() {
        if i > 0 {
            let chord = sub(origin, points[i - 1]);
            let c1 = dot(chord, chord);
            if c1 == 0. {
                return Err("Coincident sweep stations");
            }
            let reflect = |v| add(v, chord, -2. * dot(chord, v) / c1);
            let reflected = reflect(r);
            let v2 = sub(t, reflect(tangents[i - 1]));
            let c2 = dot(v2, v2);
            r = unit(if c2 > 1e-30 {
                add(reflected, v2, -2. * dot(v2, reflected) / c2)
            } else {
                reflected
            });
        }
        out.push(Frame {
            origin,
            t,
            r,
            s: cross(t, r),
        });
    }
    Ok(out)
}

pub fn close_frames(frames: &mut [Frame]) {
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else {
        return;
    };
    let turn = dot(cross(last.r, first.r), first.t).atan2(dot(last.r, first.r));
    turn_frames(frames, turn);
}

/// Turns the profile axes about the path by `turn` radians in all, in proportion to the
/// distance travelled. A positive turn is right-handed about the path direction.
pub fn turn_frames(frames: &mut [Frame], turn: f64) {
    let Some(first) = frames.first() else {
        return;
    };
    let length: f64 = frames
        .windows(2)
        .map(|p| norm(sub(p[1].origin, p[0].origin)))
        .sum();
    if length == 0. {
        return;
    }
    let mut previous = first.origin;
    let mut distance = 0.;
    for f in frames {
        distance += norm(sub(f.origin, previous));
        previous = f.origin;
        let (s, c) = (turn * distance / length).sin_cos();
        f.r = add(f.r.map(|x| x * c), f.s, s);
        f.s = cross(f.t, f.r);
    }
}

/// Longest path step for a profile of `radius` turned by `turn` radians over `length`: the
/// straight wall between two stations then stays within `tolerance` of the turning point.
pub fn twist_step(turn: f64, length: f64, radius: f64, tolerance: f64) -> f64 {
    if turn == 0. || radius <= 0. {
        return f64::INFINITY;
    }
    // The sagitta r(1 - cos(a/2)) never exceeds r a²/8, so this angle errs on the safe side.
    let angle = (8. * tolerance / radius).sqrt();
    length * angle.min(std::f64::consts::FRAC_PI_4) / turn.abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_twist_turns_the_profile_in_proportion_to_the_distance_travelled() {
        let points: Vec<Point> = [0., 1., 4., 10.].map(|z| [0., 0., z]).to_vec();
        let mut basis = frames(&points, [1., 0., 0.], false, None, None).unwrap();
        turn_frames(&mut basis, std::f64::consts::PI);
        for (f, z) in basis.iter().zip([0., 1., 4., 10.]) {
            let (s, c) = (std::f64::consts::PI * z / 10.).sin_cos();
            assert!(norm(sub(f.r, [c, s, 0.])) < 1e-12);
            assert!(norm(sub(f.s, [-s, c, 0.])) < 1e-12);
        }
    }

    #[test]
    fn the_twist_step_keeps_the_wall_within_the_tolerance() {
        let (turn, length, radius, tolerance) = (6., 40., 3., 0.01);
        let angle = turn * twist_step(turn, length, radius, tolerance) / length;
        let sagitta = radius * (1. - (angle / 2.).cos());
        assert!(sagitta <= tolerance && sagitta > 0.99 * tolerance);
        assert!(twist_step(0., length, radius, tolerance).is_infinite());
    }
}

#[cfg(solid_palette_kernel)]
mod wasm {
    use super::*;
    use std::cell::RefCell;
    thread_local! {static BUFFER:RefCell<Vec<Point>>=const {RefCell::new(Vec::new())};}
    #[no_mangle]
    pub extern "C" fn reserve_sweep_stations(count: usize) -> *mut Point {
        BUFFER.with_borrow_mut(|v| {
            v.resize(count + 3, [0.; 3]);
            v.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn sweep_twist_step(
        turn: f64,
        length: f64,
        radius: f64,
        tolerance: f64,
    ) -> f64 {
        twist_step(turn, length, radius, tolerance)
    }
    #[no_mangle]
    pub extern "C" fn transport_sweep_stations(flags: u32, turn: f64) -> *const Point {
        BUFFER.with_borrow_mut(|v| {
            let result = frames(
                &v[3..],
                v[0],
                flags & 1 != 0,
                (flags & 2 != 0).then_some(v[1]),
                (flags & 4 != 0).then_some(v[2]),
            );
            let Ok(mut result) = result else {
                return std::ptr::null();
            };
            if flags & 8 != 0 {
                close_frames(&mut result);
            }
            if turn != 0. {
                turn_frames(&mut result, turn);
            }
            v.clear();
            for f in result {
                v.extend([f.origin, f.t, f.r, f.s]);
            }
            v.as_ptr()
        })
    }
}
