//! Positive rational basis functions confine contact to a shared pair of rims
//! if the two nets lie on opposite sides of a coordinate plane and all
//! off-rim poles are strictly inside their respective half-spaces.
use super::*;
use nurbs_core::{surface::Surface, surface_g2_pcurves::verify_positions};

fn net_bounds(s: &Surface, side: &str, axis: usize) -> Option<([f64; 2], [f64; 2])> {
    if s.periodic_u || s.periodic_v {
        return None;
    }
    for (degree, knots, n) in [
        (s.degree_u, &s.knots_u, s.control_points.len()),
        (s.degree_v, &s.knots_v, s.control_points[0].len()),
    ] {
        if degree == 0
            || knots[..=degree].iter().any(|k| *k != knots[degree])
            || knots[n..].iter().any(|k| *k != knots[n])
        {
            return None;
        }
    }
    let mut all = [f64::INFINITY, f64::NEG_INFINITY];
    let mut off = all;
    for (i, row) in s.control_points.iter().enumerate() {
        for (j, p) in row.iter().enumerate() {
            if s.weights[i][j] <= 0. {
                return None;
            }
            let x = p[axis];
            all = [all[0].min(x), all[1].max(x)];
            let rim = match side {
                "uMin" => i == 0,
                "uMax" => i + 1 == s.control_points.len(),
                "vMin" => j == 0,
                "vMax" => j + 1 == row.len(),
                _ => return None,
            };
            if !rim {
                off = [off[0].min(x), off[1].max(x)];
            }
        }
    }
    Some((all, off))
}

// In coordinates (x+y, x-y) the rim is an antichain: the first
// coordinate increases along its Bezier curve and the second decreases.
// Every non-rim surface point is a positive blend of a rim point and
// off-rim poles. Strict componentwise separation of the off-rim hulls
// from the rim therefore excludes any contact outside the two rims.
fn curved_rim_separates(surfaces: [&Surface; 2], labels: [&str; 2]) -> bool {
    let mut reference = Vec::new();
    let mut directions = [0; 2];
    for (i, s) in surfaces.into_iter().enumerate() {
        let n = s.control_points.len();
        let width = s.control_points[0].len();
        let j = match labels[i] {
            "vMin" => 0,
            "vMax" => width - 1,
            _ => return false,
        };
        if n != s.degree_u + 1
            || s.periodic_u
            || s.periodic_v
            || s.degree_v == 0
            || s.knots_u[..n].iter().any(|v| *v != s.knots_u[0])
            || s.knots_u[n..].iter().any(|v| *v != s.knots_u[n])
            || s.knots_v[..=s.degree_v].iter().any(|v| *v != s.knots_v[0])
            || s.knots_v[width..].iter().any(|v| *v != s.knots_v[width])
            || s.weights
                .iter()
                .any(|r| r[j] != s.weights[0][j] || r.iter().any(|w| *w <= 0.))
        {
            return false;
        }
        let rim: Vec<_> = s.control_points.iter().map(|row| &row[j]).collect();
        if i == 0 {
            reference = rim.clone();
        } else if reference != rim {
            return false;
        }
        let mut below = true;
        let mut above = true;
        for sign in [1., -1.] {
            let project = |p: &[f64]| p[0] + sign * p[1];
            if !rim.windows(2).all(|p| {
                if sign > 0. {
                    project(p[0]).next_up() < project(p[1]).next_down()
                } else {
                    project(p[1]).next_up() < project(p[0]).next_down()
                }
            }) {
                return false;
            }
            let low = rim
                .iter()
                .map(|p| project(p).next_down())
                .fold(f64::INFINITY, f64::min);
            let high = rim
                .iter()
                .map(|p| project(p).next_up())
                .fold(f64::NEG_INFINITY, f64::max);
            for row in &s.control_points {
                for (_, p) in row.iter().enumerate().filter(|(k, _)| *k != j) {
                    let coord = project(p);
                    below &= coord.next_up() < low;
                    above &= coord.next_down() > high;
                }
            }
        }
        directions[i] = if below {
            -1
        } else if above {
            1
        } else {
            return false;
        };
    }
    directions[0] != directions[1]
}

// A trim on the minimum V side may consist of several disjoint segments.
// In a closed trimmed region inside V >= v_min, any point at v_min is on
// a trim loop. Account for isolated endpoint touches as well as segments.
fn trimmed_side_segments(model: &Model, face: usize) -> Option<Vec<&crate::Coedge>> {
    let f = &model.faces[face];
    let v = f.surface.knots_v[f.surface.degree_v];
    let mut segments = Vec::new();
    let mut touches = Vec::new();
    for c in &model.loops[f.outer].coedges {
        if c.trim().is_some() {
            return None;
        }
        let p = &c.pcurve;
        if p.control_points.iter().all(|q| q[1] > v) {
            continue;
        }
        let n = p.control_points.len();
        if p.periodic || p.weights.iter().any(|w| *w <= 0.)
            || p.control_points.iter().any(|q| q[1] < v)
            || n != p.degree + 1
            || p.knots[..n].iter().any(|k| *k != p.knots[0])
            || p.knots[n..].iter().any(|k| *k != p.knots[n])
        {
            return None;
        }
        if p.control_points.iter().all(|q| q[1] == v) {
            if p.degree != 1 {
                return None;
            }
            segments.push(c);
        } else {
            // All Bernstein basis functions are positive inside this clamped
            // span. With positive weights a mixed row can touch v only at an end.
            for q in [&p.control_points[0], &p.control_points[n - 1]] {
                if q[1] == v { touches.push(q[0]); }
            }
        }
    }
    if segments.is_empty()
        || touches.iter().any(|u| {
            !segments
                .iter()
                .any(|c| c.pcurve.control_points.iter().any(|q| q[0] == *u))
        })
    {
        return None;
    }
    Some(segments)
}

fn trimmed_contact(
    model: &Model,
    faces: [usize; 2],
    max: usize,
    exact: u64,
) -> Result<(Option<LocalizedPair>, usize, u64)> {
    let surfaces = faces.map(|i| &model.faces[i].surface);
    let opposite = (0..3).any(|k| {
        let (Some((a, oa)), Some((b, ob))) = (
            net_bounds(surfaces[0], "vMin", k),
            net_bounds(surfaces[1], "vMin", k),
        ) else {
            return false;
        };
        a[1] == b[0] && oa[1] < a[1] && ob[0] > b[0] || b[1] == a[0] && ob[1] < b[1] && oa[0] > a[0]
    });
    if !opposite {
        return Ok((None, 0, 0));
    }
    let [Some(a), Some(b)] = faces.map(|i| trimmed_side_segments(model, i)) else {
        return Ok((None, 0, 0));
    };
    if a.len() != b.len() {
        return Ok((None, 0, 0));
    }
    let mut edges = Vec::new();
    let (mut cells, mut work, mut upper) = (0, 0, 0_f64);
    for c in a {
        let Some(d) = b.iter().find(|d| d.edge == c.edge) else {
            return Ok((None, cells, work));
        };
        if cells >= max || edges.contains(&c.edge) {
            return Ok((None, cells, work));
        }
        let proof = verify_positions(
            &model.edges[c.edge].curve,
            [&c.pcurve, &d.pcurve],
            surfaces,
            [c.reversed, d.reversed],
            model.tolerance_mm,
            max - cells,
            exact - work,
        )?;
        cells += proof.cells;
        work += proof.exact_work;
        let Some(error) = proof
            .upper
            .filter(|v| proof.proven && *v <= model.tolerance_mm)
        else {
            return Ok((None, cells, work));
        };
        upper = upper.max(error);
        edges.push(c.edge);
    }
    Ok((
        Some(LocalizedPair {
            faces,
            owned_edges: edges,
            owned_vertex: None,
            distance_upper_mm: upper,
        }),
        cells,
        work,
    ))
}

pub(super) fn inspect(
    model: &Model,
    faces: [usize; 2],
    max: usize,
    exact: u64,
) -> Result<(Option<LocalizedPair>, usize, u64)> {
    let [a, b] = faces.map(|f| &model.faces[f]);
    if !a.holes.is_empty() || !b.holes.is_empty() {
        return Ok((None, 0, 0));
    }
    let surfaces = [&a.surface, &b.surface];
    let wires = [a, b].map(|f| &model.loops[f.outer].coedges);
    let poles: usize = surfaces
        .iter()
        .map(|s| s.control_points.len() * s.control_points[0].len())
        .sum();
    let cost = wires[0]
        .len()
        .saturating_mul(wires[1].len())
        .saturating_add(poles.saturating_mul(5));
    if cost >= max {
        return Ok((None, 0, 0));
    }
    let mut common = wires[0].iter().flat_map(|c| {
        wires[1]
            .iter()
            .filter(move |d| c.edge == d.edge)
            .map(move |d| [c, d])
    });
    let Some(uses) = common.next() else {
        return Ok((None, cost, 0));
    };
    if common.next().is_some() {
        let trim_cost = wires.iter().fold(0usize, |total, wire| {
            wire.iter().fold(
                total.saturating_add(wire.len().saturating_mul(wire.len())),
                |sum, c| sum.saturating_add(c.pcurve.control_points.len()),
            )
        });
        let scan = cost.saturating_add(trim_cost);
        if scan >= max {
            return Ok((None, cost, 0));
        }
        let (contact, spent, predicates) = trimmed_contact(model, faces, max - scan, exact)?;
        return Ok((contact, scan + spent, predicates));
    }
    if uses.iter().any(|c| c.trim().is_some()) {
        return Ok((None, cost, 0));
    }
    let labels = [0, 1].map(|i| {
        crate::sweep_smoothness::coedge_side(surfaces[i], &uses[i].pcurve, uses[i].reversed)
    });
    let [Some((left, _)), Some((right, _))] = labels else {
        return Ok((None, cost, 0));
    };
    let mut separated = false;
    for axis in 0..3 {
        let (Some((a, off_a)), Some((b, off_b))) = (
            net_bounds(surfaces[0], left, axis),
            net_bounds(surfaces[1], right, axis),
        ) else {
            continue;
        };
        if !(a[1] == b[0] && off_a[1] < a[1] && off_b[0] > b[0]
            || b[1] == a[0] && off_b[1] < b[1] && off_a[0] > a[0])
        {
            continue;
        }
        separated = true;
        break;
    }
    if separated || curved_rim_separates(surfaces, [left, right]) {
        let edge = uses[0].edge;
        let proof = verify_positions(
            &model.edges[edge].curve,
            uses.map(|c| &c.pcurve),
            surfaces,
            uses.map(|c| c.reversed),
            model.tolerance_mm,
            max - cost,
            exact,
        )?;
        let localized = proof
            .upper
            .filter(|u| proof.proven && *u <= model.tolerance_mm)
            .map(|distance_upper_mm| LocalizedPair {
                faces,
                owned_edges: vec![edge],
                owned_vertex: None,
                distance_upper_mm,
            });
        return Ok((localized, cost + proof.cells, proof.exact_work));
    }
    Ok((None, cost, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curved_separation_requires_the_same_rim_and_opposite_interiors() {
        let panel = |x: f64| Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: [(0., -1.), (0.25, 0.), (0., 1.)]
                .into_iter()
                .map(|(rim, y)| vec![vec![rim, y, 0.], vec![x, y, 0.]])
                .collect(),
            weights: vec![vec![1., 1.]; 3],
            periodic_u: false,
            periodic_v: false,
        };
        let left = panel(-5.);
        let mut right = panel(5.);
        let labels = ["vMin"; 2];
        assert!(curved_rim_separates([&left, &right], labels));
        assert!(!curved_rim_separates([&left, &left], labels));
        right.control_points[1][0][2] = 1e-12;
        assert!(!curved_rim_separates([&left, &right], labels));
    }
}
