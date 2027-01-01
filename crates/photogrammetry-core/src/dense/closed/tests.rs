use super::{bodies, extract, grid::Grid, observe::Observed, partition};
use crate::math::*;
use std::collections::HashMap;

fn grid(n: usize) -> Grid {
    Grid {
        origin: [0.; 3],
        step: 1.,
        size: [n; 3],
    }
}
fn unseen(n: usize) -> Observed {
    Observed {
        distance: vec![0.; n],
        coverage: vec![0.; n],
        colors: vec![[0; 3]; n],
    }
}
fn node(grid: &Grid, i: usize) -> [usize; 3] {
    let s = grid.strides();
    [i % s[1], i / s[1] % grid.size[1], i / s[2]]
}

#[test]
fn any_field_is_cut_into_a_closed_manifold() {
    // Pure noise contains every corner pattern and every pair of neighbours.
    let grid = grid(22);
    let mut state = 0x2545f4914f6cdd1du64;
    let mut field: Vec<f32> = (0..grid.nodes())
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let border = node(&grid, i).iter().any(|&c| c == 0 || c == 21);
            let value = (state >> 40) as f32 / (1u32 << 24) as f32 - 0.5;
            // Exact zeros and values next to zero must not collapse a triangle.
            match state % 16 {
                _ if border => 1.,
                0 => 0.,
                1 => -1e-30,
                _ => value,
            }
        })
        .collect();
    for filled in [false, true] {
        if filled {
            assert!(bodies::fill_hollows(&grid, &mut field) > 0);
        }
        let shell =
            extract::extract(&grid, &field, &unseen(grid.nodes()), &mut |_, _, _| true).unwrap();
        assert!(shell.triangles.len() > 10_000);
        let mut next = HashMap::new();
        let mut degree = vec![0; shell.positions.len()];
        let mut volume = 0.;
        for t in &shell.triangles {
            for k in 0..3 {
                let other = next.insert((t[k], t[(k + 1) % 3]), t[(k + 2) % 3]);
                assert!(other.is_none());
                degree[t[k] as usize] += 1;
            }
            let p = t.map(|i| shell.positions[i as usize]);
            assert!(norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) > 1e-5);
            volume += dot(p[0], cross(p[1], p[2])) / 6.;
        }
        assert!(volume > 0.);
        assert!(next.keys().all(|&(a, b)| next.contains_key(&(b, a))));
        for &(v, start) in next.keys() {
            let (mut at, mut count) = (start, 0);
            loop {
                at = next[&(v, at)];
                count += 1;
                if at == start {
                    break;
                }
            }
            assert_eq!(count, degree[v as usize]);
        }
    }
}

#[test]
fn hollows_become_solid_and_open_space_stays() {
    let grid = grid(12);
    let mut field = vec![1f32; grid.nodes()];
    for (i, f) in field.iter_mut().enumerate() {
        let d = node(&grid, i)
            .iter()
            .map(|&c| c.abs_diff(5))
            .max()
            .unwrap_or(0);
        if (2..=3).contains(&d) {
            *f = -1.;
        }
    }
    assert_eq!(bodies::fill_hollows(&grid, &mut field), 27);
    assert_eq!(field.iter().filter(|&&f| f < 0.).count(), 343);
}

#[test]
fn an_open_tube_is_closed_with_flat_lids() {
    // Only the wall of a tube is observed; the smallest skin over its ends is flat.
    let grid = grid(40);
    let n = grid.nodes();
    let mut observed = unseen(n);
    for i in 0..n {
        let c = node(&grid, i).map(|c| c as f32 - 19.5);
        let d = (c[0] * c[0] + c[1] * c[1]).sqrt() - 9.;
        if d.abs() < 1.75 && c[2].abs() < 10. {
            observed.distance[i] = d;
            observed.coverage[i] = 1.;
        }
    }
    let labels = partition::partition(&grid, &observed, &vec![0; n], 2, None, &mut |_, _, _| true)
        .unwrap()
        .labels;
    for (i, label) in labels.iter().enumerate() {
        let c = node(&grid, i).map(|c| c as f32 - 19.5);
        let wide = (c[0] * c[0] + c[1] * c[1]).sqrt();
        if wide < 7. && c[2].abs() < 8. {
            assert!(*label < 0., "{c:?} {label}");
        }
        if c[2].abs() > 12. || wide > 12. {
            assert!(*label > 0., "{c:?} {label}");
        }
    }
}

#[test]
fn cancel_reaches_the_solver() {
    let grid = grid(30);
    let n = grid.nodes();
    let error = partition::partition(&grid, &unseen(n), &vec![0; n], 2, None, &mut |_, _, _| {
        false
    })
    .err()
    .unwrap();
    assert_eq!(error.message, "Cancelled");
}
