//! Route exact SS traces into face-local cuts and bind open ends to source coedges.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedFaceCutEnd {
    pub wire: usize,
    pub coedge: usize,
    pub edge: usize,
    pub pcurve_parameter: Q,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedFaceCut {
    pub operand: usize,
    pub face: usize,
    pub uv: Vec<[Q; 2]>,
    pub world: Vec<[Q; 3]>,
    pub boundary: Option<[ExactMixedFaceCutEnd; 2]>,
}

/// Build the original mixed intersection network and project every contour
/// occurrence onto both source faces. No UV coordinate is rounded to f64.
pub fn certify_mixed_face_cut_paths(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
) -> Result<Vec<ExactMixedFaceCut>> {
    let network = certify_mixed_intersection_network(models, limits)?;
    let mut faces = BTreeMap::<(usize, usize), Vec<[ExactMixedEndpoint; 2]>>::new();
    for arc in &network.arcs {
        let trace = arc
            .piece
            .exact_trace
            .as_ref()
            .ok_or_else(|| fail("mixed face cut requires exact spatial and UV traces"))?;
        for (side, face) in arc.faces.into_iter().enumerate() {
            let pieces = faces.entry((side, face)).or_default();
            pieces.extend(
                trace
                    .windows(2)
                    .map(|pair| [pair[0].clone(), pair[1].clone()]),
            );
        }
    }
    let mut cuts = Vec::new();
    for ((side, face), segments) in faces {
        cuts.extend(face_cuts(models[side], side, face, &segments)?);
    }
    Ok(cuts)
}

fn face_cuts(
    model: &Model,
    operand: usize,
    face: usize,
    segments: &[[ExactMixedEndpoint; 2]],
) -> Result<Vec<ExactMixedFaceCut>> {
    if segments.len() > 1024 {
        return Err(fail("mixed face cut segment budget exhausted"));
    }
    let uv = |p: &ExactMixedEndpoint| {
        [
            p.parameters[2 * operand].clone(),
            p.parameters[2 * operand + 1].clone(),
        ]
    };
    let mut incidence = BTreeMap::<[Q; 2], Vec<usize>>::new();
    let mut position = BTreeMap::<[Q; 2], [Q; 3]>::new();
    for (index, segment) in segments.iter().enumerate() {
        if uv(&segment[0]) == uv(&segment[1]) {
            return Err(fail("mixed face cut has collapsed UV segment"));
        }
        for point in segment {
            let key = uv(point);
            incidence.entry(key.clone()).or_default().push(index);
            if position
                .insert(key, point.world.clone())
                .is_some_and(|old| old != point.world)
            {
                return Err(fail("mixed face cut UV joint disagrees in world space"));
            }
        }
    }
    if incidence
        .values()
        .any(|uses| !(1..=2).contains(&uses.len()))
    {
        return Err(fail("mixed face cut needs paths or simple cycles"));
    }
    let starts = incidence
        .iter()
        .filter(|(_, uses)| uses.len() == 1)
        .map(|(point, _)| point.clone())
        .chain(incidence.keys().cloned());
    let mut used = vec![false; segments.len()];
    let mut cuts = Vec::new();
    for start in starts {
        let Some(mut edge) = incidence[&start].iter().copied().find(|&edge| !used[edge]) else {
            continue;
        };
        let mut at = start.clone();
        let mut path = vec![start.clone()];
        let mut seen = BTreeSet::from([start.clone()]);
        loop {
            used[edge] = true;
            let segment = &segments[edge];
            at = uv(&segment[usize::from(uv(&segment[0]) == at)]);
            path.push(at.clone());
            if at == start {
                break;
            }
            if !seen.insert(at.clone()) {
                return Err(fail("mixed face cut repeats an interior vertex"));
            }
            let Some(next) = incidence[&at]
                .iter()
                .copied()
                .find(|&candidate| !used[candidate])
            else {
                break;
            };
            edge = next;
        }
        let boundary = if at == start {
            None
        } else {
            Some([bind(model, face, &start)?, bind(model, face, &at)?])
        };
        let world = path.iter().map(|point| position[point].clone()).collect();
        cuts.push(ExactMixedFaceCut {
            operand,
            face,
            uv: path,
            world,
            boundary,
        });
    }
    Ok(cuts)
}

fn bind(model: &Model, face: usize, point: &[Q; 2]) -> Result<ExactMixedFaceCutEnd> {
    let face = &model.faces[face];
    let q = |x| Q::from_float(x).unwrap();
    let mut found = None;
    for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        for (coedge, edge_use) in model.loops[wire].coedges.iter().enumerate() {
            let curve = &edge_use.pcurve;
            let [lo, hi] = curve.domain();
            if edge_use.trim().is_some()
                || curve.periodic
                || curve.degree != 1
                || curve.control_points.len() != 2
                || curve.weights[0] != curve.weights[1]
                || curve.knots != [lo, lo, hi, hi]
            {
                return Err(fail("mixed face cut needs original affine coedge pcurves"));
            }
            let [a, b] =
                [0, 1].map(|i| [q(curve.control_points[i][0]), q(curve.control_points[i][1])]);
            let direction = [&b[0] - &a[0], &b[1] - &a[1]];
            let axis = usize::from(direction[0].is_zero());
            if direction[axis].is_zero() {
                return Err(fail("collapsed original trim pcurve"));
            }
            let t = (&point[axis] - &a[axis]) / &direction[axis];
            if t <= Q::zero()
                || t >= Q::one()
                || &a[1 - axis] + &t * &direction[1 - axis] != point[1 - axis]
            {
                continue;
            }
            let end = ExactMixedFaceCutEnd {
                wire,
                coedge,
                edge: edge_use.edge,
                pcurve_parameter: q(lo) + t * (q(hi) - q(lo)),
            };
            if found.replace(end).is_some() {
                return Err(fail("mixed face cut endpoint matches multiple coedges"));
            }
        }
    }
    found.ok_or_else(|| fail("open mixed face cut needs one exact interior boundary root"))
}
