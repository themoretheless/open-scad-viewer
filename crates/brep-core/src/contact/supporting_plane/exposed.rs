//! A clamped Bernstein patch has positive interior basis functions.
//! Hence all exposed material on a non-flat patch belongs to its boundary.
//! Reconcile the active support of every pcurve with its actual spatial use.
use super::*;
use nurbs_core::surface::Surface;
use std::collections::BTreeSet;

fn bezier(knots: &[f64], d: usize) -> bool {
    knots.len() == 2 * (d + 1)
        && knots[..=d].iter().all(|k| *k == knots[0])
        && knots[d + 1..].iter().all(|k| *k == knots[d + 1])
}
fn single(c: &Curve) -> bool {
    !c.periodic && bezier(&c.knots, c.degree)
}
fn domain(s: &Surface) -> [[f64; 2]; 2] {
    [
        [s.knots_u[0], s.knots_u[s.degree_u + 1]],
        [s.knots_v[0], s.knots_v[s.degree_v + 1]],
    ]
}

fn rectangle(m: &Model, index: usize) -> Result<Geometry> {
    let f = &m.faces[index];
    let s = &f.surface;
    let wire = &m.loops[f.outer].coedges;
    ensure(
        f.holes.is_empty()
            && wire.len() == 4
            && s.degree_u == 1
            && s.degree_v == 1
            && s.weights.iter().flatten().all(|x| *x == s.weights[0][0]),
        "Coplanar face is not a whole affine rectangle",
    )?;
    let [u, v] = domain(s);
    let corners = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
    let mut touched = BTreeSet::new();
    for c in wire {
        let pc = &c.pcurve;
        ensure(
            c.trim().is_none() && single(pc) && pc.degree == 1,
            "Unsupported affine face trim",
        )?;
        let mut ends = [0, 0];
        for (k, t) in pc.control_points.iter().enumerate() {
            ends[k] = corners
                .iter()
                .position(|p| t.as_slice() == p)
                .ok_or_else(|| error("Incomplete affine face"))?;
        }
        let [a, b] = ends;
        ensure(
            (a + 1) % 4 == b || (b + 1) % 4 == a,
            "Diagonal affine face trim",
        )?;
        touched.insert((a.min(b), a.max(b)));
    }
    ensure(touched.len() == 4, "Missing affine chart boundary")?;
    let p = &s.control_points;
    let base = point(&p[0][0])?;
    let u = sub(&point(&p[1][0])?, &base);
    let v = sub(&point(&p[0][1])?, &base);
    ensure(
        sub(&point(&p[1][1])?, &point(&p[0][1])?) == u
            && cross(&u, &v).iter().any(|x| !x.is_zero()),
        "Coplanar face has no exact affine frame",
    )?;
    Ok(Geometry::Rectangle([base, u, v]))
}

struct Side {
    extents: [[f64; 2]; 2],
    degrees: [usize; 2],
    off_plane: Vec<[usize; 2]>,
}
impl Side {
    // No cancellation is possible because all coefficients have the
    // same weak sign. Count the inward factors of each active basis.
    fn order(&self, uv: &[Vec<f64>]) -> Result<usize> {
        let mut fixed = [None, None];
        for (axis, [lo, hi]) in self.extents.into_iter().enumerate() {
            ensure(
                uv.iter().all(|p| (lo..=hi).contains(&p[axis])),
                "Pcurve hull outside the carrier",
            )?;
            if uv.iter().all(|p| p[axis] == lo) {
                fixed[axis] = Some(0);
            }
            if uv.iter().all(|p| p[axis] == hi) {
                fixed[axis] = Some(self.degrees[axis]);
            }
        }
        self.off_plane
            .iter()
            .map(|index| {
                (0..2)
                    .map(|i| fixed[i].map_or(0, |j| j.abs_diff(index[i])))
                    .sum()
            })
            .min()
            .ok_or_else(|| error("Flat supporting carrier has no finite order"))
    }
}

fn inspect_face(
    m: &Model,
    i: usize,
    n: &P,
    h: &Q,
    vertices: &mut [usize],
    edges: &mut [usize],
    budget: &mut Budget,
) -> Result<Option<Atom>> {
    let face = &m.faces[i];
    let s = &face.surface;
    let mut off = vec![];
    for (i, row) in s.control_points.iter().enumerate() {
        for (j, p) in row.iter().enumerate() {
            budget.charge(1)?;
            if dot(&point(p)?, n) != *h {
                off.push([i, j]);
            }
        }
    }
    if off.len() == s.control_points.len() * s.control_points[0].len() {
        return Ok(None);
    }
    ensure(
        !s.periodic_u
            && !s.periodic_v
            && bezier(&s.knots_u, s.degree_u)
            && bezier(&s.knots_v, s.degree_v),
        "Support restriction needs single-span carriers at contact",
    )?;
    if off.is_empty() {
        return Ok(Some(Atom {
            geometry: rectangle(m, i)?,
            source: Source::Face(i),
            order: None,
        }));
    }
    let side = Side {
        extents: domain(s),
        degrees: [s.degree_u, s.degree_v],
        off_plane: off,
    };
    for w in std::iter::once(&face.outer).chain(&face.holes) {
        for c in &m.loops[*w].coedges {
            let edge = &m.edges[c.edge];
            let pc = &c.pcurve;
            ensure(
                c.trim().is_none() && single(&edge.curve) && single(pc),
                "Supporting edge clock needs splitting",
            )?;
            budget.charge(
                pc.control_points.len()
                    + edge.curve.control_points.len()
                    + 3 * side.off_plane.len(),
            )?;
            let order = side.order(&pc.control_points)?;
            let mut rests = true;
            for p in &edge.curve.control_points {
                rests &= dot(&point(p)?, n) == *h;
            }
            ensure(
                rests == (order > 0),
                "Spatial edge and pcurve disagree on supporting plane",
            )?;
            if rests && !edge.degenerate {
                edges[c.edge] = edges[c.edge].max(order);
            }
            for k in 0..2 {
                let vertex = edge.vertices[k ^ usize::from(c.reversed)];
                let pos = k * pc.degree;
                let value = side.order(&pc.control_points[pos..=pos])?;
                let p = point(&m.vertices[vertex].point)?;
                ensure(
                    (value > 0) == (dot(&p, n) == *h),
                    "Pcurve endpoint misses the exposed vertex",
                )?;
                if value > 0 {
                    let q = point(
                        &edge.curve.control_points
                            [(k ^ usize::from(c.reversed)) * edge.curve.degree],
                    )?;
                    ensure(
                        p == q,
                        "Supporting vertex and retained edge endpoint differ",
                    )?;
                    vertices[vertex] = vertices[vertex].max(value);
                }
            }
        }
    }
    Ok(None)
}

fn shape(curve: &Curve) -> Result<Geometry> {
    let a = point(&curve.control_points[0])?;
    let b = point(&curve.control_points[curve.degree])?;
    if a != b {
        let mut straight = true;
        for p in &curve.control_points {
            straight &= on_segment(&point(p)?, &a, &b)?;
        }
        if straight {
            return Ok(Geometry::Segment(a, b));
        }
    }
    Ok(Geometry::Arc(curve.clone()))
}

pub(super) fn atoms(m: &Model, n: &P, h: &Q, budget: &mut Budget) -> Result<Vec<Atom>> {
    let mut vertices = vec![0; m.vertices.len()];
    let mut edges = vec![0; m.edges.len()];
    let mut rectangles = vec![];
    for i in 0..m.faces.len() {
        if let Some(area) = inspect_face(m, i, n, h, &mut vertices, &mut edges, budget)? {
            rectangles.push(area);
        }
    }
    let mut atoms = vec![];
    for (i, order) in edges.into_iter().enumerate() {
        if order == 0 {
            continue;
        }
        let edge = &m.edges[i];
        atoms.push(Atom {
            geometry: shape(&edge.curve)?,
            source: Source::Edge(i),
            order: Some(order),
        });
        for v in edge.vertices {
            vertices[v] = 0;
        }
    }
    for (i, order) in vertices.into_iter().enumerate() {
        if order > 0 {
            atoms.push(Atom {
                geometry: Geometry::Point(point(&m.vertices[i].point)?),
                source: Source::Vertex(i),
                order: Some(order),
            });
        }
    }
    if let [r] = rectangles.as_slice() {
        for a in atoms {
            ensure(
                super::locus::contained(&a.geometry, &r.geometry)?,
                "Mixed coplanar and exterior supports",
            )?;
        }
        Ok(rectangles)
    } else {
        ensure(
            rectangles.is_empty(),
            "Multiple full supporting planes need region classification",
        )?;
        Ok(atoms)
    }
}
