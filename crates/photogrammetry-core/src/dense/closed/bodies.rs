//! Separate bodies: hollows are filled, crumbs dropped, colours completed.
use super::{
    ClosedOptions, ClosedReport, ClosedSurface, Origin, extract::Shell, grid::Grid, object::root,
};
use crate::{Result, dense::Surface, math::*};

/// Make every outside node solid that the border cannot reach through outside nodes.
/// What is left outside is one connected region, so each remaining shell bounds a body
/// of its own and none lies inside another. Returns the number of changed nodes.
pub(super) fn fill_hollows(grid: &Grid, field: &mut [f32]) -> usize {
    let strides = grid.strides();
    let n = field.len();
    let mut reached = vec![false; n];
    let mut stack = vec![0u32];
    reached[0] = true;
    while let Some(i) = stack.pop() {
        let i = i as usize;
        for (k, s) in strides.into_iter().enumerate() {
            let c = i / s % grid.size[k];
            let down = (c > 0).then(|| i - s);
            let up = (c + 1 < grid.size[k]).then_some(i + s);
            for j in down.into_iter().chain(up) {
                if !reached[j] && field[j] >= 0. {
                    reached[j] = true;
                    stack.push(j as u32);
                }
            }
        }
    }
    let mut changed = 0;
    for (f, reached) in field.iter_mut().zip(reached) {
        if *f >= 0. && !reached {
            // The new skin runs halfway between the nodes, away from both.
            *f = -f.max(0.5);
            changed += 1;
        }
    }
    changed
}

struct Body {
    volume: f64,
    observed: bool,
    triangles: Vec<u32>,
}

pub(super) fn assemble(
    mut shell: Shell,
    grid: &Grid,
    options: &ClosedOptions,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<ClosedSurface> {
    super::cancelled(progress, "close-bodies", 0, 2)?;
    let mut bodies = split(&shell);
    let found = bodies.len();
    let total: f64 = bodies.iter().map(|b| b.volume).sum();
    // The sort is stable, so equal volumes keep the order of the grid.
    bodies.sort_by(|a, b| b.volume.total_cmp(&a.volume));
    let smallest = bodies.first().map_or(0., |b| b.volume) * options.min_body_share;
    bodies.retain(|b| b.observed && b.volume > 0. && b.volume >= smallest);
    bodies.truncate(options.max_bodies);
    if bodies.is_empty() {
        return Err(crate::error(
            "The observed surface does not bound any body at this grid spacing; \
             if it holds other things than the object, give bounds around the object",
        ));
    }
    super::cancelled(progress, "close-bodies", 1, 2)?;
    complete_colors(&mut shell);
    let cube = grid.step.powi(3);
    let mut closed = ClosedSurface {
        surface: Surface::default(),
        vertex_origin: Vec::new(),
        report: ClosedReport {
            body_volumes: bodies.iter().map(|b| b.volume * cube).collect(),
            bodies_dropped: found - bodies.len(),
            ..Default::default()
        },
    };
    let mut remap = vec![u32::MAX; shell.positions.len()];
    let (mut area, mut filled) = (0., 0.);
    for body in &bodies {
        for &ti in &body.triangles {
            let corners = shell.triangles[ti as usize];
            let p = corners.map(|i| shell.positions[i as usize]);
            let size = norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) * 0.5;
            area += size;
            if corners.iter().any(|&i| !shell.observed[i as usize]) {
                filled += size;
            }
            let t = corners.map(|i| {
                let i = i as usize;
                if remap[i] == u32::MAX {
                    remap[i] = closed.surface.positions.len() as u32;
                    closed
                        .surface
                        .positions
                        .push(grid.world(shell.positions[i]));
                    let color = shell.colors[i].unwrap_or([128.; 3]);
                    closed
                        .surface
                        .colors
                        .push(color.map(|v| v.round().clamp(0., 255.) as u8));
                    closed.vertex_origin.push(if shell.observed[i] {
                        Origin::Observed
                    } else {
                        Origin::Filled
                    });
                }
                remap[i]
            });
            closed.surface.triangles.push(t);
        }
    }
    let report = &mut closed.report;
    report.area = area * grid.step * grid.step;
    report.filled_share = filled / area.max(1e-300);
    report.signed_volume = report.body_volumes.iter().sum();
    report.dropped_volume = (total * cube - report.signed_volume).max(0.);
    Ok(closed)
}

/// Connected shells in the order of their first vertex.
fn split(shell: &Shell) -> Vec<Body> {
    let mut parent: Vec<u32> = (0..shell.positions.len() as u32).collect();
    for t in &shell.triangles {
        for k in 1..3 {
            let (a, b) = (root(&mut parent, t[0]), root(&mut parent, t[k]));
            parent[a.max(b) as usize] = a.min(b);
        }
    }
    let mut body_of = vec![u32::MAX; shell.positions.len()];
    let mut bodies: Vec<Body> = Vec::new();
    for (ti, t) in shell.triangles.iter().enumerate() {
        let r = root(&mut parent, t[0]) as usize;
        if body_of[r] == u32::MAX {
            body_of[r] = bodies.len() as u32;
            bodies.push(Body {
                volume: 0.,
                observed: false,
                triangles: Vec::new(),
            });
        }
        let body = &mut bodies[body_of[r] as usize];
        let p = t.map(|i| shell.positions[i as usize]);
        body.volume += dot(p[0], cross(p[1], p[2])) / 6.;
        body.observed |= t.iter().any(|&i| shell.observed[i as usize]);
        body.triangles.push(ti as u32);
    }
    bodies
}

/// Filled vertices take the colour of the nearest coloured ones along the surface,
/// softened so that the fronts do not show as streaks.
fn complete_colors(shell: &mut Shell) {
    const SOFTENING: usize = 12;
    let n = shell.positions.len();
    let mut start = vec![0u32; n + 1];
    for t in &shell.triangles {
        for &i in t {
            start[i as usize + 1] += 1;
        }
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    // Around a closed disc the next corner of each triangle lists every neighbour once.
    let mut slot = start.clone();
    let mut neighbours = vec![0u32; shell.triangles.len() * 3];
    for t in &shell.triangles {
        for k in 0..3 {
            let s = &mut slot[t[k] as usize];
            neighbours[*s as usize] = t[(k + 1) % 3];
            *s += 1;
        }
    }
    let around = |i: u32| &neighbours[start[i as usize] as usize..start[i as usize + 1] as usize];
    let mean = |colors: &[Option<[f32; 3]>], i: u32| {
        let (mut sum, mut count) = ([0f32; 3], 0f32);
        for &j in around(i) {
            if let Some(c) = colors[j as usize] {
                sum = std::array::from_fn(|k| sum[k] + c[k]);
                count += 1.;
            }
        }
        (count > 0.).then(|| sum.map(|v| v / count))
    };
    let missing: Vec<u32> = (0..n as u32)
        .filter(|&i| shell.colors[i as usize].is_none())
        .collect();
    let mut front: Vec<u32> = missing
        .iter()
        .copied()
        .filter(|&i| {
            around(i)
                .iter()
                .any(|&j| shell.colors[j as usize].is_some())
        })
        .collect();
    while !front.is_empty() {
        let values: Vec<_> = front.iter().map(|&i| mean(&shell.colors, i)).collect();
        for (&i, v) in front.iter().zip(values) {
            shell.colors[i as usize] = v;
        }
        let mut next: Vec<u32> = front
            .iter()
            .flat_map(|&i| around(i).iter().copied())
            .filter(|&j| shell.colors[j as usize].is_none())
            .collect();
        next.sort_unstable();
        next.dedup();
        front = next;
    }
    for _ in 0..SOFTENING {
        let values: Vec<_> = missing.iter().map(|&i| mean(&shell.colors, i)).collect();
        for (&i, v) in missing.iter().zip(values) {
            shell.colors[i as usize] = v;
        }
    }
}
