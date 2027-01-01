use super::crossing::crossings;
use super::{check_closed, reduce_closed};
use crate::{dense::Surface, math::*};
use std::f64::consts::TAU;

/// Closed grid over two turns; `place` gives the position and may be any torus shape.
fn torus(nu: u32, nv: u32, place: impl Fn(f64, f64) -> V3) -> Surface {
    let mut s = Surface::default();
    for u in 0..nu {
        for v in 0..nv {
            s.positions.push(place(
                u as f64 / nu as f64 * TAU,
                v as f64 / nv as f64 * TAU,
            ));
            s.colors.push([(u % 256) as u8, (v % 256) as u8, 9]);
        }
    }
    for u in 0..nu {
        for v in 0..nv {
            let at = |u: u32, v: u32| (u % nu) * nv + v % nv;
            let (a, b, c, d) = (at(u, v), at(u + 1, v), at(u, v + 1), at(u + 1, v + 1));
            s.triangles.extend([[a, b, c], [b, d, c]]);
        }
    }
    s
}
fn ring(nu: u32, nv: u32, small: f64) -> Surface {
    torus(nu, nv, |a, b| {
        let r = 1. + small * b.cos();
        [r * a.cos(), r * a.sin(), small * b.sin()]
    })
}
/// Box with every side divided into `n` squares.
fn block(size: V3, n: usize) -> Surface {
    let mut s = Surface::default();
    let mut known = std::collections::HashMap::new();
    for axis in 0..3 {
        let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
        for end in [0, n] {
            for x in 0..n {
                for y in 0..n {
                    let mut corner = |dx: usize, dy: usize| {
                        let mut key = [0; 3];
                        (key[axis], key[i], key[j]) = (end, x + dx, y + dy);
                        *known.entry(key).or_insert_with(|| {
                            s.positions
                                .push(std::array::from_fn(|k| size[k] * key[k] as f64 / n as f64));
                            s.colors.push([50, 100, 150]);
                            s.positions.len() as u32 - 1
                        })
                    };
                    let (a, b, c, d) = (corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1));
                    if end == n {
                        s.triangles.extend([[a, b, c], [a, c, d]]);
                    } else {
                        s.triangles.extend([[a, c, b], [a, d, c]]);
                    }
                }
            }
        }
    }
    s
}
fn euler(s: &Surface) -> i64 {
    s.positions.len() as i64 - s.triangles.len() as i64 / 2
}
fn reduced(s: &Surface, limit: usize, change: f64) -> Surface {
    let out = reduce_closed(s, limit, |_, _, _| true).unwrap();
    assert_reduced(s, &out, limit, change);
    out
}
fn assert_reduced(s: &Surface, out: &Surface, limit: usize, change: f64) {
    assert!(out.triangles.len() <= limit);
    assert_eq!(euler(out), euler(s));
    let volume = check_closed(out).unwrap() / check_closed(s).unwrap();
    assert!((volume - 1.).abs() < change, "{volume}");
    assert!(crossings(&out.positions, &out.triangles).is_empty());
}

#[test]
fn bodies_keep_shape_handles_and_closure() {
    let mut both = block([3., 2., 1.], 24);
    for p in &mut both.positions {
        // Far from the origin nothing may change.
        p[0] += 5000.;
    }
    let out = reduced(&both, 300, 1e-9);
    for p in &out.positions {
        let inside = [p[0] - 5000., p[1], p[2]];
        let size = [3., 2., 1.];
        let off = (0..3).map(|k| inside[k].min(size[k] - inside[k]).abs());
        assert!(off.fold(f64::INFINITY, f64::min) < 1e-6, "{p:?}");
    }
    assert!(out.colors.iter().all(|&c| c == [50, 100, 150]));
    // A second body with a handle stays a body of its own.
    let base = both.positions.len() as u32;
    let other = ring(160, 48, 0.3);
    both.positions.extend(&other.positions);
    both.colors.extend(&other.colors);
    both.triangles
        .extend(other.triangles.iter().map(|t| t.map(|i| i + base)));
    reduced(&both, 1200, 0.01);
}

#[test]
fn a_thin_wall_never_runs_through_itself() {
    let sheet = torus(400, 24, |a, b| {
        let r = 1. + 0.012 * b.cos();
        let wave = 0.15 * (a * 5.).sin();
        [(r + wave) * a.cos(), (r + wave) * a.sin(), 0.5 * b.sin()]
    });
    for limit in [4000, 1500] {
        reduced(&sheet, limit, 0.1);
    }
    // Plain merging crosses the two sides here: a valid body or none at all.
    for limit in [900, 700, 500] {
        match reduce_closed(&sheet, limit, |_, _, _| true) {
            Ok(out) => assert_reduced(&sheet, &out, limit, 0.1),
            Err(error) => println!("{limit}: {}", error.message),
        }
    }
}

#[test]
fn noise_from_a_grid_stays_closed() {
    let mut seed = 7u64;
    let mut noise = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5
    };
    let mut body = ring(200, 90, 0.5);
    for p in &mut body.positions {
        *p = p.map(|v| v + 0.01 * noise());
    }
    reduced(&body, 5000, 0.01);
    reduced(&body, 1000, 0.02);
}

#[test]
fn a_body_that_cannot_shrink_is_refused() {
    // Ninety rings have no valid form with a hundred triangles.
    let mut many = Surface::default();
    for k in 0..90u32 {
        let mut one = ring(6, 4, 0.2);
        let base = many.positions.len() as u32;
        one.positions.iter_mut().for_each(|p| p[2] += k as f64);
        many.positions.extend(one.positions);
        many.colors.extend(one.colors);
        many.triangles
            .extend(one.triangles.iter().map(|t| t.map(|i| i + base)));
    }
    let error = reduce_closed(&many, 100, |_, _, _| true).unwrap_err();
    assert!(error.message.contains("does not fit"), "{}", error.message);
    assert!(reduce_closed(&many, 20, |_, _, _| true).is_err());
    let stopped = reduce_closed(&many, 1000, |_, _, _| false).unwrap_err();
    assert_eq!(stopped.message, "Cancelled");
}

#[test]
fn broken_input_is_named() {
    let good = block([1.; 3], 4);
    let message = |s: &Surface| check_closed(s).unwrap_err().message;
    let mut open = good.clone();
    open.triangles.pop();
    assert!(message(&open).contains("open edge"));
    let mut turned = good.clone();
    turned.triangles.iter_mut().for_each(|t| t.swap(0, 1));
    assert!(message(&turned).contains("inside out"));
    // Two blocks that share one corner.
    let mut pinched = good.clone();
    let corner = good.positions.iter().position(|p| *p == [1.; 3]).unwrap() as u32;
    let low = good.positions.iter().position(|p| *p == [0.; 3]).unwrap() as u32;
    let base = good.positions.len() as u32;
    for p in &good.positions {
        pinched.positions.push(p.map(|v| v + 1.));
        pinched.colors.push([0; 3]);
    }
    pinched.triangles.extend(
        good.triangles
            .iter()
            .map(|t| t.map(|i| if i == low { corner } else { i + base })),
    );
    let last = pinched.positions.len() as u32 - 1;
    pinched.positions.swap_remove((base + low) as usize);
    pinched.colors.swap_remove((base + low) as usize);
    for t in &mut pinched.triangles {
        *t = t.map(|i| if i == last { base + low } else { i });
    }
    assert!(message(&pinched).contains("touch in one vertex"));
}

#[test]
fn crossings_are_found_and_neighbours_are_not() {
    let body = block([1.; 3], 6);
    assert!(crossings(&body.positions, &body.triangles).is_empty());
    let mut two = body.clone();
    let base = body.positions.len() as u32;
    for (shift, hit) in [(0.55, true), (1., true), (1.1, false)] {
        two.positions.truncate(base as usize);
        two.triangles.truncate(body.triangles.len());
        two.positions
            .extend(body.positions.iter().map(|p| [p[0] + shift, p[1], p[2]]));
        two.triangles
            .extend(body.triangles.iter().map(|t| t.map(|i| i + base)));
        let found = crossings(&two.positions, &two.triangles);
        assert_eq!(!found.is_empty(), hit, "{shift}");
    }
}
