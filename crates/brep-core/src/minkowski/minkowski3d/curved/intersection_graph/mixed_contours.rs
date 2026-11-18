//! Exact rational UV contour assembly from certified mixed face cuts.
use super::*;
use std::cmp::Ordering;

type Uv = [Q; 2];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExactMixedCoedgeOrigin {
    Source {
        wire: usize,
        coedge: usize,
        edge: usize,
        range: [Q; 2],
    },
    Cut {
        cut: usize,
        segment: usize,
        forward: bool,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedCoedge {
    pub uv: [Uv; 2],
    pub origin: ExactMixedCoedgeOrigin,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedContour {
    pub edges: Vec<ExactMixedCoedge>,
    pub twice_area: Q,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedFaceContours {
    pub operand: usize,
    pub face: usize,
    pub contours: Vec<ExactMixedContour>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedFaceRegion {
    pub operand: usize,
    pub face: usize,
    pub outer: ExactMixedContour,
    pub holes: Vec<ExactMixedContour>,
    pub interior_uv: Uv,
}

/// Group exact loops into face regions, including untouched original faces.
/// Each region carries a strictly interior rational UV witness.
pub fn certify_mixed_face_regions(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
) -> Result<Vec<ExactMixedFaceRegion>> {
    let mut touched: BTreeMap<_, _> = certify_mixed_face_contours(models, limits)?
        .into_iter()
        .map(|face| ((face.operand, face.face), face.contours))
        .collect();
    let mut result = Vec::new();
    for (operand, model) in models.into_iter().enumerate() {
        for face in 0..model.faces.len() {
            let rings = match touched.remove(&(operand, face)) {
                Some(rings) => rings,
                None => contours(model, face, &[])?,
            };
            result.extend(regions(operand, face, &rings)?);
        }
    }
    Ok(result)
}

fn regions(
    operand: usize,
    face: usize,
    rings: &[ExactMixedContour],
) -> Result<Vec<ExactMixedFaceRegion>> {
    use crate::profile_certificate::{exact_linear_winding, exact_linear_winding_limit};
    let edges: Vec<Vec<_>> = rings
        .iter()
        .map(|ring| {
            ring.edges
                .iter()
                .map(|edge| (edge.uv[0].clone(), edge.uv[1].clone()))
                .collect()
        })
        .collect();
    let left = |ring: usize| {
        let [a, b] = &rings[ring].edges[0].uv;
        let middle = std::array::from_fn(|k| (&a[k] + &b[k]) / integer(2));
        let direction = delta(b, a);
        (middle, [-&direction[1], direction[0].clone()])
    };
    let positive = rings
        .iter()
        .enumerate()
        .filter(|(_, ring)| ring.twice_area.is_positive())
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let mut holes = vec![Vec::new(); rings.len()];
    for (index, ring) in rings
        .iter()
        .enumerate()
        .filter(|(_, ring)| ring.twice_area.is_negative())
    {
        let (middle, normal) = left(index);
        let mut owners = Vec::new();
        for &outer in &positive {
            if exact_linear_winding_limit(&middle, &normal, &edges[outer])? != 0 {
                owners.push(outer);
            }
        }
        owners.sort_by(|&a, &b| rings[a].twice_area.cmp(&rings[b].twice_area));
        let Some(&owner) = owners.first() else {
            return Err(fail("mixed hole has no positive owner"));
        };
        if owners
            .get(1)
            .is_some_and(|&other| rings[owner].twice_area == rings[other].twice_area)
            || rings[owner].twice_area <= -&ring.twice_area
        {
            return Err(fail("mixed hole has ambiguous owner or fills its region"));
        }
        holes[owner].push(index);
    }
    positive
        .into_iter()
        .map(|outer| {
            let (middle, normal) = left(outer);
            let winding = |p: &Uv| {
                exact_linear_winding(p, &edges[outer]).is_ok_and(|n| n == 1)
                    && holes[outer]
                        .iter()
                        .all(|&hole| exact_linear_winding(p, &edges[hole]).is_ok_and(|n| n == 0))
            };
            let mut step = Q::one();
            let mut interior = None;
            for _ in 0..64 {
                step /= integer(2);
                let candidate = std::array::from_fn(|k| &middle[k] + &step * &normal[k]);
                if winding(&candidate) {
                    interior = Some(candidate);
                    break;
                }
            }
            Ok(ExactMixedFaceRegion {
                operand,
                face,
                outer: rings[outer].clone(),
                holes: holes[outer].iter().map(|&id| rings[id].clone()).collect(),
                interior_uv: interior
                    .ok_or_else(|| fail("mixed face region has no proved interior witness"))?,
            })
        })
        .collect()
}

/// Assemble oriented daughter loops in the original UV charts. Cut and
/// source provenance is retained. Hole ownership and 3D material are separate.
pub fn certify_mixed_face_contours(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
) -> Result<Vec<ExactMixedFaceContours>> {
    let cuts = certify_mixed_face_cut_paths(models, limits)?;
    let mut by_face = BTreeMap::<_, Vec<_>>::new();
    for (index, cut) in cuts.iter().enumerate() {
        by_face
            .entry((cut.operand, cut.face))
            .or_default()
            .push((index, cut));
    }
    by_face
        .into_iter()
        .map(|((operand, face), cuts)| {
            Ok(ExactMixedFaceContours {
                operand,
                face,
                contours: contours(models[operand], face, &cuts)?,
            })
        })
        .collect()
}

fn contours(
    model: &Model,
    face: usize,
    cuts: &[(usize, &ExactMixedFaceCut)],
) -> Result<Vec<ExactMixedContour>> {
    let face = &model.faces[face];
    let q = |x| Q::from_float(x).unwrap();
    let mut edges = Vec::new();
    let mut source_area = Q::zero();
    for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        for (coedge, use_) in model.loops[wire].coedges.iter().enumerate() {
            let curve = &use_.pcurve;
            let [lo, hi] = curve.domain();
            if use_.trim().is_some()
                || curve.periodic
                || curve.degree != 1
                || curve.control_points.len() != 2
                || curve.weights[0] != curve.weights[1]
                || curve.knots != [lo, lo, hi, hi]
            {
                return Err(fail("mixed contour needs affine original pcurve uses"));
            }
            let uv = [0, 1].map(|i| [q(curve.control_points[i][0]), q(curve.control_points[i][1])]);
            source_area += wedge(&uv[0], &uv[1]);
            let [lo, hi] = [q(lo), q(hi)];
            let mut stations = vec![lo.clone(), hi.clone()];
            for (_, cut) in cuts {
                if let Some(ends) = &cut.boundary {
                    stations.extend(
                        ends.iter()
                            .filter(|end| end.wire == wire && end.coedge == coedge)
                            .map(|end| end.pcurve_parameter.clone()),
                    );
                }
            }
            stations.sort();
            if stations.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err(fail("mixed contour source cuts must be distinct"));
            }
            let point = |at: &Q| {
                let t = (at - &lo) / (&hi - &lo);
                std::array::from_fn(|k| &uv[0][k] + &t * (&uv[1][k] - &uv[0][k]))
            };
            for pair in stations.windows(2) {
                edges.push(ExactMixedCoedge {
                    uv: [point(&pair[0]), point(&pair[1])],
                    origin: ExactMixedCoedgeOrigin::Source {
                        wire,
                        coedge,
                        edge: use_.edge,
                        range: [pair[0].clone(), pair[1].clone()],
                    },
                });
            }
        }
    }
    for &(cut, path) in cuts {
        for (segment, edge) in path.uv.windows(2).enumerate() {
            for forward in [true, false] {
                let uv = if forward {
                    [edge[0].clone(), edge[1].clone()]
                } else {
                    [edge[1].clone(), edge[0].clone()]
                };
                edges.push(ExactMixedCoedge {
                    uv,
                    origin: ExactMixedCoedgeOrigin::Cut {
                        cut,
                        segment,
                        forward,
                    },
                });
            }
        }
    }
    let result = walk(&edges)?;
    if result.iter().map(|ring| &ring.twice_area).sum::<Q>() != source_area {
        return Err(fail(
            "mixed contour signed area does not cover the original trim",
        ));
    }
    Ok(result)
}

fn wedge(a: &Uv, b: &Uv) -> Q {
    &a[0] * &b[1] - &a[1] * &b[0]
}
fn delta(a: &Uv, b: &Uv) -> Uv {
    [&a[0] - &b[0], &a[1] - &b[1]]
}
fn angle(a: &Uv, b: &Uv) -> Ordering {
    let half = |v: &Uv| v[1].is_negative() || (v[1].is_zero() && v[0].is_negative());
    half(a)
        .cmp(&half(b))
        .then_with(|| wedge(b, a).cmp(&Q::zero()))
}

fn walk(edges: &[ExactMixedCoedge]) -> Result<Vec<ExactMixedContour>> {
    if !(1..=4096).contains(&edges.len()) {
        return Err(fail("mixed contour coedge budget exhausted"));
    }
    let mut fans = BTreeMap::<Uv, Vec<(usize, Uv)>>::new();
    for (index, edge) in edges.iter().enumerate() {
        if edge.uv[0] == edge.uv[1] {
            return Err(fail("mixed contour has a collapsed coedge"));
        }
        fans.entry(edge.uv[0].clone())
            .or_default()
            .push((index, delta(&edge.uv[1], &edge.uv[0])));
    }
    for fan in fans.values_mut() {
        fan.sort_by(|a, b| angle(&a.1, &b.1));
        if fan
            .windows(2)
            .any(|w| angle(&w[0].1, &w[1].1) == Ordering::Equal)
        {
            return Err(fail("mixed contour has overlapping outgoing rays"));
        }
    }
    let mut next = Vec::new();
    let mut predecessors = vec![0; edges.len()];
    for edge in edges {
        let fan = fans
            .get(&edge.uv[1])
            .ok_or_else(|| fail("mixed contour has open incidence"))?;
        let incoming = delta(&edge.uv[0], &edge.uv[1]);
        let successor = fan
            .iter()
            .rev()
            .find(|(_, ray)| angle(ray, &incoming) == Ordering::Less)
            .or_else(|| {
                fan.iter()
                    .rev()
                    .find(|(_, ray)| angle(ray, &incoming) != Ordering::Equal)
            })
            .ok_or_else(|| fail("mixed contour can only reverse on arrival"))?
            .0;
        next.push(successor);
        predecessors[successor] += 1;
    }
    if predecessors.iter().any(|&count| count != 1) {
        return Err(fail(
            "mixed contour successors do not cover every coedge once",
        ));
    }
    let mut used = vec![false; edges.len()];
    let mut contours = Vec::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let mut at = first;
        let mut ring = Vec::new();
        let mut vertices = BTreeSet::new();
        let mut area = Q::zero();
        loop {
            used[at] = true;
            let edge = &edges[at];
            if !vertices.insert(edge.uv[0].clone()) {
                return Err(fail("mixed contour repeats a UV vertex"));
            }
            area += wedge(&edge.uv[0], &edge.uv[1]);
            ring.push(edge.clone());
            at = next[at];
            if at == first {
                break;
            }
        }
        if area.is_zero() {
            return Err(fail("mixed contour has no signed UV area"));
        }
        contours.push(ExactMixedContour {
            edges: ring,
            twice_area: area,
        });
    }
    Ok(contours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_cut_hole_belongs_to_the_outer_region_not_its_reversed_twin() {
        let ring = |points: [[i64; 2]; 4]| {
            let points = points.map(|point| point.map(integer));
            let edges = (0..4)
                .map(|i| ExactMixedCoedge {
                    uv: [points[i].clone(), points[(i + 1) % 4].clone()],
                    origin: ExactMixedCoedgeOrigin::Cut {
                        cut: 0,
                        segment: i,
                        forward: true,
                    },
                })
                .collect::<Vec<_>>();
            let twice_area = edges
                .iter()
                .map(|edge| wedge(&edge.uv[0], &edge.uv[1]))
                .sum();
            ExactMixedContour { edges, twice_area }
        };
        let outer = ring([[0, 0], [4, 0], [4, 4], [0, 4]]);
        let cut = ring([[1, 1], [3, 1], [3, 3], [1, 3]]);
        let opposite = ring([[1, 1], [1, 3], [3, 3], [3, 1]]);
        let regions = regions(0, 0, &[outer, cut, opposite.clone()]).unwrap();
        assert_eq!(regions.len(), 2);
        assert_eq!(regions[0].holes, vec![opposite]);
        assert!(regions[1].holes.is_empty());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedRegionMaterial {
    pub region: ExactMixedFaceRegion,
    pub interior_world: [Q; 3],
    pub other_inside: bool,
    pub disposition: crate::closed_solid::BooleanFaceDisposition,
}

/// Classify all original face regions against the opposite operand.
/// The complete intersection network and rational trim partition exclude
/// an additional material boundary from each connected region's interior.
pub fn certify_mixed_region_material(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
    operation: crate::closed_solid::BooleanMaterialOp,
) -> Result<Vec<ExactMixedRegionMaterial>> {
    use crate::closed_solid::BooleanSourceSide;
    let regions = certify_mixed_face_regions(models, limits)?;
    let oracles = [
        atlas::point_material::MaterialOracle::new(models[0], limits.source_depth)?,
        atlas::point_material::MaterialOracle::new(models[1], limits.source_depth)?,
    ];
    let mut work = Work::default();
    regions
        .into_iter()
        .map(|region| {
            let face = &models[region.operand].faces[region.face];
            let [u, v] = &region.interior_uv;
            let net = sb::cell(
                &face.surface,
                [u.clone(), u.clone()],
                [v.clone(), v.clone()],
            )?;
            let interior_world = sb::point(&net[0][0]);
            let other_inside = oracles[1 - region.operand]
                .classify(&interior_world, &mut work)
                .map_err(|error| {
                    fail(&format!(
                        "mixed region material on operand {}, face {}: {}",
                        region.operand, region.face, error.message,
                    ))
                })?
                == 1;
            let side = if region.operand == 0 {
                BooleanSourceSide::First
            } else {
                BooleanSourceSide::Second
            };
            let disposition = operation.face_disposition(side, other_inside);
            Ok(ExactMixedRegionMaterial {
                region,
                interior_world,
                other_inside,
                disposition,
            })
        })
        .collect()
}
