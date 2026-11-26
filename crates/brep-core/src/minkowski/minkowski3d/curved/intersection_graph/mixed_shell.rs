//! Exact rational BRep shell assembly and flux on affine knot cells.
use super::*;
use crate::closed_solid::{BooleanFaceDisposition, BooleanMaterialOp};

type Uv = [Q; 2];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedShellCoedge {
    pub edge: usize,
    pub reversed: bool,
    pub uv: [Uv; 2],
    pub origin: ExactMixedCoedgeOrigin,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedShellFace {
    pub operand: usize,
    pub source_face: usize,
    pub reversed: bool,
    pub loops: Vec<Vec<ExactMixedShellCoedge>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactMixedBooleanShell {
    pub faces: Vec<ExactMixedShellFace>,
    pub edges: Vec<[P; 2]>,
    pub signed_volume_mm3: Q,
}

/// Sew the selected rational boundary over its original carriers. Every
/// retained edge must have two opposed uses. Face flux is integrated exactly
/// after clipping each UV loop to the original affine knot cells.
pub fn certify_mixed_boolean_shell(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
    operation: BooleanMaterialOp,
) -> Result<ExactMixedBooleanShell> {
    let mut parts = selected_shells(models, limits, operation)?.into_iter();
    let mut result = parts
        .next()
        .ok_or_else(|| fail("mixed Boolean has no shell partition"))?;
    for mut part in parts {
        let offset = result.edges.len();
        for coedge in part
            .faces
            .iter_mut()
            .flat_map(|face| face.loops.iter_mut().flatten())
        {
            coedge.edge += offset;
        }
        result.edges.extend(part.edges);
        result.faces.extend(part.faces);
        result.signed_volume_mm3 += part.signed_volume_mm3;
    }
    Ok(result)
}

fn selected_shells(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
    operation: BooleanMaterialOp,
) -> Result<Vec<ExactMixedBooleanShell>> {
    let regions = certify_mixed_region_material(models, limits, operation)?;
    if operation != BooleanMaterialOp::Xor {
        return Ok(vec![sew_regions(models, regions)?]);
    }
    // On one directed difference, source faces outside the opposite body
    // retain orientation and faces inside the other body reverse it.
    // Build the two boundaries independently to preserve four rim uses as
    // two separate two-use edges rather than merging them into one.
    let mut parts = [Vec::new(), Vec::new()];
    for region in regions {
        let owner = region.region.operand ^ usize::from(region.other_inside);
        parts[owner].push(region);
    }
    parts
        .into_iter()
        .map(|regions| sew_regions(models, regions))
        .collect()
}

fn sew_regions(
    models: [&Model; 2],
    regions: Vec<ExactMixedRegionMaterial>,
) -> Result<ExactMixedBooleanShell> {
    let mut result = ExactMixedBooleanShell {
        faces: Vec::new(),
        edges: Vec::new(),
        signed_volume_mm3: Q::zero(),
    };
    let mut boundary = Vec::new();
    for material in regions {
        if material.disposition == BooleanFaceDisposition::Discard {
            continue;
        }
        let region = material.region;
        let model = models[region.operand];
        let face = &model.faces[region.face];
        let mut uses = model
            .shells
            .iter()
            .flat_map(|shell| &shell.faces)
            .filter(|use_| use_.face == region.face);
        let use_ = uses
            .next()
            .ok_or_else(|| fail("mixed shell source face has no orientation"))?;
        if uses.next().is_some() {
            return Err(fail("mixed shell source face has multiple orientations"));
        }
        let reversed = use_.reversed ^ (material.disposition == BooleanFaceDisposition::Reverse);
        let cells = mixed_endpoints::cells(
            &face.surface,
            crate::boolean_robustness::surface_uv_domains(&face.surface),
        )
        .ok_or_else(|| fail("mixed shell flux needs exact affine knot cells"))?;
        let mut loops = Vec::new();
        for contour in std::iter::once(region.outer).chain(region.holes) {
            let uv: Vec<_> = contour
                .edges
                .iter()
                .map(|edge| edge.uv[0].clone())
                .collect();
            let mut six_volume = Q::zero();
            for cell in &cells {
                let polygon = clip(uv.clone(), &cell.range);
                if let Some(first) = polygon.first() {
                    let first = cell.lift(first);
                    for pair in polygon[1..].windows(2) {
                        six_volume +=
                            dot(&first, &cross(&cell.lift(&pair[0]), &cell.lift(&pair[1])));
                    }
                }
            }
            result.signed_volume_mm3 +=
                if reversed { -six_volume } else { six_volume } / integer(6);
            let mut lifted = Vec::new();
            for edge in contour.edges {
                let mut cuts = BTreeSet::from([Q::zero(), Q::one()]);
                for cell in &cells {
                    for (axis, range) in cell.range.iter().enumerate() {
                        let delta = &edge.uv[1][axis] - &edge.uv[0][axis];
                        if delta.is_zero() {
                            continue;
                        }
                        for knot in range {
                            let t = (knot - &edge.uv[0][axis]) / &delta;
                            if Q::zero() < t && t < Q::one() {
                                cuts.insert(t);
                            }
                        }
                    }
                }
                let cuts: Vec<_> = cuts.into_iter().collect();
                for pair in cuts.windows(2) {
                    let uv = [
                        interpolate(&edge.uv, &pair[0]),
                        interpolate(&edge.uv, &pair[1]),
                    ];
                    let mut pieces = cells
                        .iter()
                        .filter(|cell| {
                            uv.iter().all(|p| {
                                (0..2).all(|k| cell.range[k][0] <= p[k] && p[k] <= cell.range[k][1])
                            })
                        })
                        .map(|cell| uv.each_ref().map(|point| cell.lift(point)));
                    let world = pieces
                        .next()
                        .ok_or_else(|| fail("mixed shell edge leaves affine cells"))?;
                    if world[0] == world[1] || pieces.any(|p| p != world) {
                        return Err(fail(
                            "mixed shell edge has collapsed or inconsistent world lift",
                        ));
                    }
                    lifted.push((world, uv, restrict_origin(&edge.origin, pair)));
                }
            }
            loops.push(lifted);
        }
        boundary.push(loops);
        result.faces.push(ExactMixedShellFace {
            operand: region.operand,
            source_face: region.face,
            reversed,
            loops: Vec::new(),
        });
    }
    let endpoints = boundary
        .iter()
        .flatten()
        .flatten()
        .flat_map(|(world, _, _)| world.iter().cloned())
        .collect::<BTreeSet<_>>();
    if endpoints.len() > 4096 {
        return Err(fail("mixed shell endpoint refinement budget exhausted"));
    }
    let mut index = BTreeMap::new();
    let mut incidence = Vec::<Vec<bool>>::new();
    for (face, loops) in result.faces.iter_mut().zip(boundary) {
        for wire in loops {
            let mut coedges = Vec::new();
            for (world, uv, origin) in wire {
                let axis = (0..3)
                    .find(|&axis| world[0][axis] != world[1][axis])
                    .unwrap();
                let mut parameters = BTreeSet::from([Q::zero(), Q::one()]);
                for p in &endpoints {
                    let t = (&p[axis] - &world[0][axis]) / (&world[1][axis] - &world[0][axis]);
                    if Q::zero() < t && t < Q::one() && interpolate(&world, &t) == *p {
                        parameters.insert(t);
                    }
                }
                let parameters: Vec<_> = parameters.into_iter().collect();
                for pair in parameters.windows(2) {
                    let points = [interpolate(&world, &pair[0]), interpolate(&world, &pair[1])];
                    let reversed = points[0] > points[1];
                    let key = if reversed {
                        [points[1].clone(), points[0].clone()]
                    } else {
                        points
                    };
                    let edge = *index.entry(key.clone()).or_insert_with(|| {
                        let id = result.edges.len();
                        result.edges.push(key);
                        incidence.push(Vec::new());
                        id
                    });
                    incidence[edge].push(reversed ^ face.reversed);
                    let sub_origin = restrict_origin(&origin, pair);
                    coedges.push(ExactMixedShellCoedge {
                        edge,
                        reversed,
                        uv: [interpolate(&uv, &pair[0]), interpolate(&uv, &pair[1])],
                        origin: sub_origin,
                    });
                }
            }
            face.loops.push(coedges);
        }
    }
    if incidence
        .iter()
        .any(|uses| uses.len() != 2 || uses[0] == uses[1])
    {
        return Err(fail(
            "mixed shell needs two oppositely oriented uses of each exact edge",
        ));
    }
    if !result.faces.is_empty() && result.signed_volume_mm3 <= Q::zero() {
        return Err(fail("mixed shell does not enclose positive signed volume"));
    }
    Ok(result)
}

fn restrict_origin(origin: &ExactMixedCoedgeOrigin, parameter: &[Q]) -> ExactMixedCoedgeOrigin {
    match origin {
        ExactMixedCoedgeOrigin::Source {
            wire,
            coedge,
            edge,
            range,
        } => {
            let at = |t: &Q| &range[0] + t * (&range[1] - &range[0]);
            ExactMixedCoedgeOrigin::Source {
                wire: *wire,
                coedge: *coedge,
                edge: *edge,
                range: [at(&parameter[0]), at(&parameter[1])],
            }
        }
        other => other.clone(),
    }
}

fn interpolate<const N: usize>(ends: &[[Q; N]; 2], t: &Q) -> [Q; N] {
    std::array::from_fn(|k| &ends[0][k] + t * (&ends[1][k] - &ends[0][k]))
}

fn clip(mut polygon: Vec<Uv>, bounds: &[[Q; 2]; 2]) -> Vec<Uv> {
    for (axis, range) in bounds.iter().enumerate() {
        for (end, limit) in range.iter().enumerate() {
            let inside = |p: &Uv| {
                if end == 0 {
                    p[axis] >= *limit
                } else {
                    p[axis] <= *limit
                }
            };
            let input = std::mem::take(&mut polygon);
            let Some(mut a) = input.last() else {
                return polygon;
            };
            for b in &input {
                if inside(a) != inside(b) {
                    let t = (limit - &a[axis]) / (&b[axis] - &a[axis]);
                    polygon.push(interpolate(&[a.clone(), b.clone()], &t));
                }
                if inside(b) {
                    polygon.push(b.clone());
                }
                a = b;
            }
        }
    }
    polygon
}

/// Author an ordinary BRep only when a rational scaling of each UV axis
/// makes its knots and trim poles exactly representable in binary64.
pub fn author_mixed_boolean_model(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
    operation: BooleanMaterialOp,
) -> Result<Model> {
    Ok(author_mixed_boolean_with_flux(models, limits, operation)?.0)
}

/// Author each shell and return the sum of its oriented exact boundary fluxes.
pub fn author_mixed_boolean_with_flux(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
    operation: BooleanMaterialOp,
) -> Result<(Model, Q)> {
    let mut parts = selected_shells(models, limits, operation)?.into_iter();
    let first = parts
        .next()
        .ok_or_else(|| fail("mixed Boolean has no shell partition"))?;
    let mut flux = first.signed_volume_mm3.clone();
    let mut model = author_shell(models, limits, first)?;
    for part in parts {
        flux += &part.signed_volume_mm3;
        let other = author_shell(models, limits, part)?;
        model = crate::boolean_support::concatenate_bodies(&model, &other)?;
    }
    Ok((model, flux))
}

fn author_shell(
    models: [&Model; 2],
    limits: NurbsGraphLimits,
    shell: ExactMixedBooleanShell,
) -> Result<Model> {
    let tolerance_mm = models[0].tolerance_mm.max(models[1].tolerance_mm);
    let mut topology = brep_topology::Model {
        vertices: Vec::new(),
        edges: Vec::new(),
        loops: Vec::new(),
        faces: Vec::new(),
        shells: Vec::new(),
        bodies: Vec::new(),
        tolerance_mm,
    };
    let mut vertices = BTreeMap::new();
    for edge in &shell.edges {
        let mut ids = [0; 2];
        for (point, id) in edge.iter().zip(&mut ids) {
            *id = if let Some(&known) = vertices.get(point) {
                known
            } else {
                let index = topology.vertices.len();
                topology.vertices.push(brep_topology::Vertex {
                    point: [binary(&point[0])?, binary(&point[1])?, binary(&point[2])?],
                });
                vertices.insert(point.clone(), index);
                index
            };
        }
        topology.edges.push(brep_topology::Edge {
            curve: crate::line(
                topology.vertices[ids[0]].point.to_vec(),
                topology.vertices[ids[1]].point.to_vec(),
            ),
            vertices: ids,
            degenerate: false,
        });
    }
    let mut adjacency = vec![Vec::new(); shell.faces.len()];
    let mut owner = vec![None::<usize>; topology.edges.len()];
    for (index, face) in shell.faces.iter().enumerate() {
        let mut surface = models[face.operand].faces[face.source_face].surface.clone();
        let scales = [uv_scale(face, 0)?, uv_scale(face, 1)?];
        for (knots, scale) in [&mut surface.knots_u, &mut surface.knots_v]
            .into_iter()
            .zip(&scales)
        {
            for knot in knots {
                *knot = binary(&(Q::from_float(*knot).unwrap() * scale))?;
            }
        }
        let outer = topology.loops.len();
        let mut holes = Vec::new();
        for (wire, coedges) in face.loops.iter().enumerate() {
            if wire != 0 {
                holes.push(topology.loops.len());
            }
            let mut uses = Vec::new();
            for coedge in coedges {
                if let Some(other) = owner[coedge.edge] {
                    adjacency[index].push(other);
                    adjacency[other].push(index);
                } else {
                    owner[coedge.edge] = Some(index);
                }
                let uv = |point: &Uv| -> Result<Vec<f64>> {
                    (0..2)
                        .map(|axis| binary(&(&point[axis] * &scales[axis])))
                        .collect()
                };
                uses.push(crate::Coedge::new(
                    coedge.edge,
                    coedge.reversed,
                    crate::line(uv(&coedge.uv[0])?, uv(&coedge.uv[1])?),
                ));
            }
            topology.loops.push(brep_topology::Loop { coedges: uses });
        }
        topology.faces.push(brep_topology::Face {
            surface,
            outer,
            holes,
        });
    }
    let mut visited = vec![false; shell.faces.len()];
    for first in 0..shell.faces.len() {
        if visited[first] {
            continue;
        }
        let mut queue = vec![first];
        let mut faces = Vec::new();
        while let Some(index) = queue.pop() {
            if std::mem::replace(&mut visited[index], true) {
                continue;
            }
            queue.extend(adjacency[index].iter().copied());
            faces.push(brep_topology::FaceUse {
                face: index,
                reversed: shell.faces[index].reversed,
            });
        }
        topology.shells.push(brep_topology::Shell {
            faces,
            closed: true,
        });
    }
    let mut model = Model(topology, Default::default());
    model.rebuild_topology_ids();
    if model.faces.is_empty() {
        return Ok(model);
    }
    atlas::boolean::source_boundary(&model)?;
    atlas::point_material::assign_bodies(&mut model, limits.source_depth)?;
    let volume = crate::analysis::mass_properties(&model, 1e-6, 100_000)?.signed_volume_mm3;
    use num_traits::ToPrimitive;
    let exact = shell
        .signed_volume_mm3
        .to_f64()
        .ok_or_else(|| fail("mixed shell volume overflow"))?;
    if (volume - exact).abs() > 1e-6 * exact.abs().max(1.) {
        return Err(fail(
            "authored mixed BRep volume disagrees with exact shell flux",
        ));
    }
    Ok(model)
}

fn binary(value: &Q) -> Result<f64> {
    use num_traits::ToPrimitive;
    value
        .to_f64()
        .filter(|&x| Q::from_float(x).as_ref() == Some(value))
        .ok_or_else(|| fail("mixed BRep coordinate needs binary64 rounding"))
}

fn uv_scale(face: &ExactMixedShellFace, axis: usize) -> Result<Q> {
    use num_bigint::BigInt;
    let two = BigInt::from(2);
    let mut lcm = BigInt::from(1);
    for uv in face.loops.iter().flatten().flat_map(|edge| &edge.uv) {
        let mut denominator = uv[axis].denom().clone();
        while (&denominator % &two).is_zero() {
            denominator /= &two;
        }
        let mut a = lcm.clone();
        let mut b = denominator.clone();
        while !b.is_zero() {
            let remainder = a % &b;
            a = b;
            b = remainder;
        }
        lcm = lcm / a * denominator;
        if lcm.bits() > 53 {
            return Err(fail(
                "mixed BRep UV rescaling exceeds exact coefficient budget",
            ));
        }
    }
    Ok(Q::from_integer(lcm))
}
