//! A joined face between two arcs and two generators takes its surface from these
//! edges, so that they lie on it without rounding.
use super::*;
use nurbs_core::curve_surface_agreement::{Status, verify};
use nurbs_core::surface::Surface;

/// Knots on a clock from zero to one.
fn unit_clock(curve: &Curve) -> Vec<f64> {
    let [a, b] = curve.domain();
    curve.knots.iter().map(|k| (k - a) / (b - a)).collect()
}

fn line(from: [f64; 2], to: [f64; 2], [a, b]: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![a, a, b, b],
        control_points: vec![from.to_vec(), to.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// Numbers closer than this, in millimetres, differ by rounding only.
const SAME: f64 = 1e-11;

/// The poles of a curve bit by bit.
pub(super) type Bits = Vec<u64>;

pub(super) fn bits(curve: &Curve) -> Bits {
    (curve.control_points.iter().flatten())
        .map(|x| (x + 0.).to_bits())
        .collect()
}

/// Gives a new arc the numbers of the arc across, from which rounding parted them.
/// Exact constructions know a wall by poles that lie straight above each other.
fn level(model: &mut Model, f: usize, old: &BTreeSet<Bits>) -> Result<()> {
    let uses = &model.loops[model.faces[f].outer].coedges;
    let arcs: Vec<(usize, bool)> = (uses.iter())
        .filter(|c| model.edges[c.edge].curve.degree == 2)
        .map(|c| (c.edge, c.reversed))
        .collect();
    let [(i, turned), (j, other)] = arcs[..] else {
        return Ok(());
    };
    let [(from, _), (to, _)] = if old.contains(&bits(&model.edges[i].curve)) {
        [(i, turned), (j, other)]
    } else {
        [(j, other), (i, turned)]
    };
    let (like, mut poles) = (
        model.edges[from].curve.control_points.clone(),
        model.edges[to].curve.control_points.clone(),
    );
    let count = poles.len();
    if from == to || like.len() != count || old.contains(&bits(&model.edges[to].curve)) {
        return Ok(());
    }
    // Both arcs run the same way around the loop, against each other in space.
    let at = |k: usize| if turned == other { count - 1 - k } else { k };
    for axis in 0..3 {
        let near = |k: usize| (poles[k][axis] - like[at(k)][axis]).abs() <= SAME;
        if (0..count).all(near) {
            // The ends belong to vertices and stay.
            for k in 1..count - 1 {
                poles[k][axis] = like[at(k)][axis];
            }
        }
    }
    let like = model.edges[from].curve.weights.clone();
    let curve = &mut model.edges[to].curve;
    curve.control_points = poles;
    for (k, w) in curve.weights.iter_mut().enumerate() {
        if (*w - like[at(k)]).abs() <= 1e-12 {
            *w = like[at(k)];
        }
    }
    // The trim on a plane beside it follows the arc.
    let curve = curve.clone();
    for g in 0..model.faces.len() {
        let face = &model.faces[g];
        let Some(trim) = arcs::on_plane(&curve, &face.surface) else {
            continue;
        };
        for l in wires(face).collect::<Vec<_>>() {
            for c in &mut model.loops[l].coedges {
                if c.edge == to && c.trim().is_none() {
                    let trim = trim.clone();
                    let trim = if c.reversed { trim.reverse()? } else { trim };
                    *c = Coedge::new(to, c.reversed, trim);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn square(model: &mut Model, f: usize, old: &BTreeSet<Bits>) -> Result<()> {
    let face = &model.faces[f];
    let wire = &model.loops[face.outer];
    if !face.holes.is_empty() || wire.coedges.len() != 4 {
        return Ok(());
    }
    level(model, f, old)?;
    let face = &model.faces[f];
    let wire = &model.loops[face.outer];
    let mut edges = Vec::new();
    for c in &wire.coedges {
        let curve = &model.edges[c.edge].curve;
        edges.push(if c.reversed {
            curve.reverse()?
        } else {
            curve.clone()
        });
    }
    // Start with an arc.
    let bent = |c: &Curve| c.degree == 2 && !c.periodic;
    let shift = usize::from(!bent(&edges[0]));
    edges.rotate_left(shift);
    let straight = |c: &Curve| c.degree == 1 && c.control_points.len() == 2;
    if !bent(&edges[0]) || !bent(&edges[2]) || !straight(&edges[1]) || !straight(&edges[3]) {
        return Ok(());
    }
    let [low, high] = [edges[0].clone(), edges[2].reverse()?];
    let [clock, other] = [&low, &high].map(unit_clock);
    let same = clock.len() == other.len()
        && (clock.iter().zip(&other)).all(|(a, b)| (a - b).abs() <= 1e-12)
        && (low.weights.iter().zip(&high.weights)).all(|(a, b)| (a - b).abs() <= 1e-12);
    if !same {
        return Ok(());
    }
    let count = low.control_points.len();
    let mut top = high.control_points.clone();
    for axis in 0..3 {
        let near = |i: usize| (top[i][axis] - low.control_points[i][axis]).abs() <= SAME;
        if (0..count).all(near) {
            for (p, q) in top.iter_mut().zip(&low.control_points) {
                p[axis] = q[axis];
            }
        }
    }
    let row = |i: usize| vec![low.control_points[i].clone(), top[i].clone()];
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: clock,
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..count).map(row).collect(),
        weights: (0..count)
            .map(|i| vec![low.weights[i], high.weights[i]])
            .collect(),
        periodic_u: false,
        periodic_v: false,
    };
    let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let mut coedges = Vec::new();
    for (k, edge) in edges.iter().enumerate() {
        let pcurve = line(corners[k], corners[(k + 1) % 4], edge.domain());
        let near = 0.5 * model.tolerance_mm;
        if verify(edge, &pcurve, &surface, false, near, 4096)?.status != Status::WithinTolerance {
            return Ok(());
        }
        let old = &wire.coedges[(k + shift) % 4];
        coedges.push(Coedge::new(old.edge, old.reversed, pcurve));
    }
    let outer = face.outer;
    model.loops[outer] = Loop { coedges };
    model.faces[f].surface = surface;
    Ok(())
}
