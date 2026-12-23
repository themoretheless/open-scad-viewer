//! Sections of a drawing by any plane, with the edges seen behind the plane.

use super::{DrawingSegment, Frame, HatchedSection, ViewOptions, check, dot, edges_in, key};
use crate::{MeshView, Result, slice};
use math_core::cross;
use planar_geometry::rings::{Rings, area};

const SCREEN: Frame = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];

/// Screen frame of a plane seen against its normal: Z points up, or Y when the
/// plane is horizontal. The six axis normals give the frames of the named views.
pub fn normal_frame(normal: [f64; 3]) -> Result<Frame> {
    let largest = normal.iter().fold(0f64, |m, x| m.max(x.abs()));
    check(
        normal.iter().all(|x| x.is_finite()) && largest > 0.,
        "Section normal must be finite and nonzero",
    )?;
    let unit = |p: [f64; 3]| {
        let length = dot(p, p).sqrt();
        p.map(|x| x / length)
    };
    let d = unit(normal.map(|x| x / largest));
    let across = |up: [f64; 3]| {
        let along = dot(up, d);
        std::array::from_fn(|k| up[k] - d[k] * along)
    };
    let mut v: [f64; 3] = across([0., 0., 1.]);
    if dot(v, v) < 1e-18 {
        v = across([0., 1., 0.]);
    }
    let v = unit(v);
    Ok([cross(v, d), v, d])
}

/// Mesh in screen coordinates of `frame`, with the cut plane at depth zero.
fn to_screen(mesh: &MeshView<'_>, frame: Frame, offset: f64) -> Vec<f64> {
    let [u, v, d] = frame;
    let points = mesh.positions.as_chunks::<3>().0;
    points
        .iter()
        .flat_map(|&p| [dot(p, u), dot(p, v), dot(p, d) - offset])
        .collect()
}

/// Cut `mesh` by the plane `p . d = offset` of `frame` via [`slice`], hatch the
/// material at 45 degrees with `spacing` and draw the edges visible behind it.
pub fn section_view(
    mesh: &MeshView<'_>,
    frame: Frame,
    offset: f64,
    spacing: f64,
    options: ViewOptions,
) -> Result<HatchedSection> {
    check(
        offset.is_finite() && spacing.is_finite() && spacing > 0.,
        "Invalid section parameters",
    )?;
    mesh.validate()?;
    let positions = to_screen(mesh, frame, offset);
    let screen = MeshView::new(&positions, mesh.indices);
    let rings = slice(&screen, 0.)?;
    let (points, triangles) = behind(&screen, options.tolerance * 1e-3)?;
    let edges = if triangles.is_empty() {
        Vec::new()
    } else {
        edges_in(&MeshView::new(&points, &triangles), SCREEN, options)?
    };
    let edges = outside(edges, &rings, options)?;
    Ok(HatchedSection {
        hatch: hatch(&rings, spacing)?,
        area: rings.iter().map(|r| area(r)).sum(),
        rings,
        edges,
    })
}

/// The part of a screen mesh below depth zero, open where it was cut.
fn behind(mesh: &MeshView<'_>, on_plane: f64) -> Result<(Vec<f64>, Vec<usize>)> {
    let (mut positions, mut indices) = (Vec::new(), Vec::new());
    for t in mesh.indices.as_chunks::<3>().0 {
        let mut corners = [[0.; 3]; 3];
        for k in 0..3 {
            corners[k] = mesh.point(t[k])?;
            if corners[k][2].abs() <= on_plane {
                corners[k][2] = 0.;
            }
        }
        if corners.iter().all(|p| p[2] >= 0.) {
            continue;
        }
        let mut kept = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (corners[k], corners[(k + 1) % 3]);
            if a[2] <= 0. {
                kept.push(a);
            }
            if a[2] * b[2] < 0. {
                // Both triangles of an edge must get the same bits.
                let (p, q) = if key(a) < key(b) { (a, b) } else { (b, a) };
                let f = p[2] / (p[2] - q[2]);
                kept.push([p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f, 0.]);
            }
        }
        let first = positions.len() / 3;
        positions.extend(kept.iter().flatten());
        for k in 2..kept.len() {
            indices.extend([first, first + k - 1, first + k]);
        }
    }
    Ok((positions, indices))
}

/// Visible pieces outside the cut material; its contour is drawn by the rings.
fn outside(
    edges: Vec<DrawingSegment>,
    rings: &Rings,
    options: ViewOptions,
) -> Result<Vec<DrawingSegment>> {
    let tol = options.tolerance;
    let sides: Vec<_> = rings
        .iter()
        .flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
        .collect();
    check(
        edges.len().saturating_mul(sides.len()) <= options.max_work,
        "Drawing hidden-line work budget exceeded",
    )?;
    let mut result = Vec::new();
    for edge in edges.into_iter().filter(|e| !e.hidden) {
        let r = [edge.b[0] - edge.a[0], edge.b[1] - edge.a[1]];
        let length = r[0].hypot(r[1]);
        let at = |s: f64| [edge.a[0] + r[0] * s, edge.a[1] + r[1] * s];
        let mut cuts = vec![0., 1.];
        for &(p, q) in &sides {
            let e = [q[0] - p[0], q[1] - p[1]];
            let w = [p[0] - edge.a[0], p[1] - edge.a[1]];
            let den = r[0] * e[1] - r[1] * e[0];
            if den.abs() > 1e-14 * length * e[0].hypot(e[1]) {
                let g = (w[0] * r[1] - w[1] * r[0]) / den;
                if (-1e-12..=1. + 1e-12).contains(&g) {
                    cuts.push((w[0] * e[1] - w[1] * e[0]) / den);
                }
            }
            // A side can also run along the edge and end inside it.
            if (w[0] * r[1] - w[1] * r[0]).abs() <= tol * length {
                cuts.push((w[0] * r[0] + w[1] * r[1]) / (length * length));
            }
        }
        cuts.retain(|s| (0. ..=1.).contains(s));
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y) * length <= tol);
        let mut open: Option<f64> = None;
        for (i, &from) in cuts.iter().enumerate() {
            let to = cuts.get(i + 1).copied();
            let shown = to.is_some_and(|to| !covers(&sides, at((from + to) * 0.5), tol));
            match (open, shown) {
                (None, true) => open = Some(from),
                (Some(start), false) => {
                    result.push(DrawingSegment {
                        a: at(start),
                        b: at(from),
                        ..edge
                    });
                    open = None;
                }
                _ => {}
            }
        }
    }
    Ok(result)
}

/// Whether a point is inside the rings (even-odd) or on one of them.
fn covers(sides: &[([f64; 2], [f64; 2])], p: [f64; 2], tol: f64) -> bool {
    let mut inside = false;
    for &(a, b) in sides {
        let e = [b[0] - a[0], b[1] - a[1]];
        let w = [p[0] - a[0], p[1] - a[1]];
        let square = e[0] * e[0] + e[1] * e[1];
        let f = if square > 0. {
            ((w[0] * e[0] + w[1] * e[1]) / square).clamp(0., 1.)
        } else {
            0.
        };
        if (w[0] - e[0] * f).hypot(w[1] - e[1] * f) <= tol {
            return true;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && w[0] < e[0] * w[1] / e[1] {
            inside = !inside;
        }
    }
    inside
}

/// Even-odd scanlines along s = x + y.
fn hatch(rings: &Rings, spacing: f64) -> Result<Vec<[[f64; 2]; 2]>> {
    let s_of = |p: [f64; 2]| p[0] + p[1];
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in rings.iter().flatten() {
        lo = lo.min(s_of(*p));
        hi = hi.max(s_of(*p));
    }
    let mut hatch = Vec::new();
    if lo.is_finite() {
        let step = spacing * 2f64.sqrt();
        check((hi - lo) / step < 100_000., "Section hatch budget exceeded")?;
        let mut k = (lo / step).floor() as i64 + 1;
        while (k as f64) * step < hi {
            let s = k as f64 * step;
            let mut xs = Vec::new();
            for r in rings {
                for i in 0..r.len() {
                    let (a, b) = (r[i], r[(i + 1) % r.len()]);
                    let (sa, sb) = (s_of(a), s_of(b));
                    if (sa > s) != (sb > s) {
                        let f = (s - sa) / (sb - sa);
                        xs.push(a[0] + (b[0] - a[0]) * f);
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.as_chunks::<2>().0 {
                hatch.push([[pair[0], s - pair[0]], [pair[1], s - pair[1]]]);
            }
            k += 1;
        }
    }
    Ok(hatch)
}
