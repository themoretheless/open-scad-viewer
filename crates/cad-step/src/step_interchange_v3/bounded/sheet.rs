//! A bounded surface in a geometric set is a sheet. It owns neither a
//! closed shell nor a volume. Construct topology only after all loops pass.
use super::*;
use nurbs_core::curve_surface_agreement::lift;
use nurbs_core::editing::{
    exact_knot_insertion::partition, exact_projective::lift_pcurve_to_surface,
};

fn materialize(
    curve: Segment,
    s: &Surface,
    poles: &[crate::periodic_import::poles::Pole],
    work: &mut usize,
) -> Result<Vec<(Curve, Curve)>> {
    let Segment { uv, xyz } = curve;
    if let Some(world) = xyz {
        return Ok(vec![(uv, world)]);
    }
    // A UV interval can collapse to one exact spatial vertex. Preserve the
    // interval and the incident meridians even when the world chord is zero.
    if let Some(pole) = poles
        .iter()
        .find(|p| uv.control_points.iter().all(|x| x[p.axis] == p.parameter))
    {
        let world = Curve::from_polyline(vec![pole.world.to_vec(); 2])?;
        return Ok(vec![(uv, world)]);
    }
    let report = lift(
        &uv,
        s,
        None,
        DEFAULT_STEP_TOLERANCE_MM,
        (*work).min(100_000),
    )?;
    debit(work, report.cells)?;
    if let Some(world) = report.curve {
        return Ok(vec![(uv, world)]);
    }
    // A path can cross the knot grid. Preserve exact physical cuts on
    // both curves. Never replace a missing subarc by a chord.
    let proof = lift_pcurve_to_surface(s, &uv, (*work).min(1_000_000) as u64)?;
    debit(work, proof.work_used as usize)?;
    let parts = proof
        .pieces
        .filter(|x| !x.is_empty())
        .ok_or_else(|| refuse("Unresolved STEP boundary surface lift"))?;
    if parts.len() == 1 {
        return Ok(vec![(uv, parts.into_iter().next().unwrap())]);
    }
    let cuts = parts
        .iter()
        .skip(1)
        .map(|c| c.domain()[0])
        .collect::<Vec<_>>();
    let proof = partition(&uv, &cuts, (*work).min(1_000_000) as u64)?;
    debit(work, proof.work_used as usize)?;
    let params = proof
        .pieces
        .filter(|x| x.len() == parts.len())
        .ok_or_else(|| refuse("STEP boundary clocks could not be partitioned"))?;
    if params
        .iter()
        .zip(&parts)
        .any(|(p, c)| p.domain() != c.domain())
    {
        return Err(refuse("STEP split pcurve and world clocks differ"));
    }
    Ok(params.into_iter().zip(parts).collect())
}

fn push_ring(model: &mut Model, ring: Ring, surface: &Surface, work: &mut usize) -> Result<usize> {
    let mut coedges = Vec::new();
    let first = model.edges.len();
    let poles = crate::periodic_import::poles::poles(surface);
    let mut points = Vec::new();
    for part in ring.segments {
        for (uv, world) in materialize(part, surface, &poles, work)? {
            debit(work, 1)?;
            if model.edges.len() >= MAX_SEGMENTS {
                return Err(refuse("Too many STEP bounded surface edges"));
            }
            let point = world
                .evaluate(world.domain()[0])?
                .point
                .try_into()
                .map_err(|_| refuse("Expected three-dimensional STEP boundary"))?;
            points.push(point);
            let edge = model.edges.len();
            let degenerate = world
                .control_points
                .iter()
                .all(|p| p == &world.control_points[0]);
            model.edges.push(Edge {
                vertices: [0, 0],
                curve: world,
                degenerate,
            });
            coedges.push(Coedge::new(edge, false, uv));
        }
    }
    if coedges.is_empty() {
        return Err(refuse("Empty STEP boundary"));
    }
    let model = &mut model.0;
    let edges = &mut model.edges[first..];
    // The spatial vertex index advances only at a noncollapsed edge.
    // A final run of collapsed intervals is already at the first vertex.
    let count = edges.iter().filter(|e| !e.degenerate).count();
    if count == 0 {
        return Err(refuse("A sheet boundary cannot consist entirely of poles"));
    }
    let base = model.vertices.len();
    model.vertices.extend(
        points
            .iter()
            .zip(edges.iter())
            .filter_map(|(&point, e)| (!e.degenerate).then_some(Vertex { point })),
    );
    let mut next = 0;
    for (e, point) in edges.iter_mut().zip(points) {
        let start = base + next;
        if e.degenerate {
            model.vertices[start].point = point;
        } else {
            next = (next + 1) % count;
        }
        e.vertices = [start, base + next];
    }
    let index = model.loops.len();
    model.loops.push(Loop { coedges });
    Ok(index)
}

impl DirectBuilder<'_> {
    pub(in crate::step_interchange_v3) fn build_bounded_sheet(
        &mut self,
        id: usize,
    ) -> Result<(Model, TopologyMapping)> {
        let spec = read(self.entities, id)?
            .filter(|b| b.typed)
            .ok_or_else(|| refuse("A STEP sheet requires typed boundary curves"))?;
        let mut surface = surface_v5(self.entities, spec.basis, self.scale)?;
        let domain = self.bounded_domain(&spec, &surface)?;
        let curves = std::iter::once(&domain.outer)
            .chain(&domain.holes)
            .flat_map(|ring| ring.segments.iter().map(|segment| &segment.uv));
        chart_units::finite_generator(self.entities, spec.basis, self.scale, &mut surface, curves, None)?;
        let mut model = Model::empty(DEFAULT_STEP_TOLERANCE_MM)?;
        let mut map = vec![(TopoKind::Face, 0, id)];
        for ring in std::iter::once(domain.outer).chain(domain.holes) {
            let entity = ring.id;
            let idx = push_ring(&mut model, ring, &surface, &mut self.remaining_trim_work)?;
            if entity != spec.basis {
                map.push((TopoKind::Loop, idx, entity))
            }
        }
        let holes = (1..model.loops.len()).collect();
        model.faces.push(Face {
            surface,
            outer: 0,
            holes,
        });
        model.shells.push(Shell {
            closed: false,
            faces: vec![FaceUse {
                face: 0,
                reversed: false,
            }],
        });
        model.rebuild_topology_ids();
        let cells = self.remaining_trim_work.min(100000);
        model.validate_continuous(cells)?;
        Ok((model, map))
    }
}
