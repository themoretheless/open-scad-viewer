//! IGES 5.3 sections 4.31 and 4.33. A 143 owns references to 141 records.
//! Keep the historical inline segment representation separate from this path.
use super::*;
use crate::periodic_import;
use nurbs_core::{
    curve_partition_agreement::concatenate::{Input, concatenate},
    curve_surface_agreement::{Status, verify},
    trim_region_audit::nesting,
};

pub(super) struct Segment {
    pub model: usize,
    pub reversed: bool,
    pub parameters: Vec<usize>,
}
pub(super) struct Boundary {
    pub kind: usize,
    pub surface: usize,
    pub segments: Vec<Segment>,
}

fn pointer(v: &[String], i: usize, role: &str) -> Result<usize> {
    let id = u(v, i, role)?;
    if id == 0 || id % 2 == 0 {
        return Err(refuse(format!("Invalid IGES {role} DE {id}")));
    }
    Ok(id)
}

pub(super) fn parse(de: usize, e: &Entity) -> Result<Boundary> {
    let v = &e.values;
    let kind = u(v, 1, "141 boundary type")?;
    let pref = u(v, 2, "141 representation preference")?;
    let surface = pointer(v, 3, "141 surface")?;
    let n = u(v, 4, "141 model curve count")?;
    if e.directory.form != 0
        || kind > 1
        || pref > 3
        || (kind == 0 && pref > 1)
        || !(1..=MAX_COMPOSITE_SEGMENTS).contains(&n)
    {
        return Err(trimmed_unsupported(
            de,
            "invalid 141 form, type, preference or count",
        ));
    }
    let mut segments = Vec::with_capacity(n);
    let mut at = 5;
    let mut total = 0usize;
    for _ in 0..n {
        let model = pointer(v, at, "141 model curve")?;
        let reversed = match u(v, at + 1, "141 orientation")? {
            1 => false,
            2 => true,
            _ => return Err(trimmed_unsupported(de, "invalid 141 model curve sense")),
        };
        let k = u(v, at + 2, "141 associated parameter curve count")?;
        if (kind == 0 && k != 0)
            || (kind == 1 && !(1..=64).contains(&k))
            || total + k > MAX_COMPOSITE_SEGMENTS
        {
            return Err(trimmed_unsupported(
                de,
                "invalid or excessive 141 parameter curve collection",
            ));
        }
        at += 3;
        let parameters = (at..at + k)
            .map(|i| pointer(v, i, "141 parameter curve"))
            .collect::<Result<_>>()?;
        segments.push(Segment {
            model,
            reversed,
            parameters,
        });
        total += k;
        at += k;
    }
    if v.len() != at {
        return Err(trimmed_unsupported(
            de,
            "unexpected trailing 141 parameters",
        ));
    }
    Ok(Boundary {
        kind,
        surface,
        segments,
    })
}

/// Standard DE pointers are odd. A legacy 143 has a preference in the second
/// field and a DE in the third. Require the exact length of either record.
pub(super) fn standard(e: &Entity) -> bool {
    let v = &e.values;
    e.directory.ty == 143
        && v.len() >= 5
        && u(v, 3, "boundary count").ok() == Some(v.len() - 4)
        && u(v, 2, "surface pointer").is_ok_and(|i| i % 2 == 1)
}

pub(super) fn references(de: usize, e: &Entity) -> Result<(usize, usize, Vec<usize>)> {
    let v = &e.values;
    let kind = u(v, 1, "143 boundary type")?;
    let surface = pointer(v, 2, "143 surface")?;
    let n = u(v, 3, "143 boundary count")?;
    if e.directory.form != 0 || kind > 1 || !(1..=16).contains(&n) || v.len() != 4 + n {
        return Err(trimmed_unsupported(
            de,
            "invalid 143 type, form or boundary count",
        ));
    }
    let ids = (4..4 + n)
        .map(|i| pointer(v, i, "143 boundary"))
        .collect::<Result<Vec<_>>>()?;
    if ids.iter().collect::<BTreeSet<_>>().len() != n {
        return Err(trimmed_unsupported(de, "duplicate 141 boundary reference"));
    }
    Ok((kind, surface, ids))
}

impl Builder<'_> {
    fn parameter_path(
        &self,
        de: usize,
        segment: &Segment,
        xyz: &Curve,
        surface: &Surface,
        work: &mut usize,
    ) -> Result<(Curve, Option<&'static str>)> {
        graph_work(work, 1 + segment.parameters.len())?;
        match segment.parameters.as_slice() {
            [] => {
                let p = affine_boundary::recover(de, surface, xyz, work)?;
                Ok((
                    if segment.reversed { p.reverse()? } else { p },
                    Some("affinePullback"),
                ))
            }
            [id] => Ok((self.curve(*id, 2)?, None)),
            ids => {
                let curves = ids
                    .iter()
                    .map(|id| self.curve(*id, 2))
                    .collect::<Result<Vec<_>>>()?;
                if let [a, b] = curves.as_slice() {
                    if let Some(joined) =
                        periodic_import::join(a, b, periodic_import::periods(surface)?)?
                    {
                        graph_work(work, a.control_points.len() + b.control_points.len())?;
                        return Ok((joined, Some("joinSeamPolylines")));
                    }
                }
                let inputs = curves
                    .iter()
                    .map(|curve| Input {
                        curve,
                        reversed: false,
                    })
                    .collect::<Vec<_>>();
                let max = MAX_GRAPH_WORK.saturating_sub(*work).min(100_000);
                let path = concatenate(&inputs, false, 1e-10, max)?;
                graph_work(work, path.visited())?;
                Ok((path.curve().clone(), None))
            }
        }
    }

    fn build_141(
        &mut self,
        de: usize,
        boundary: Boundary,
        surface: &Surface,
        curve_edges: &BTreeMap<usize, usize>,
        work: &mut usize,
    ) -> Result<usize> {
        let mut coedges = Vec::with_capacity(boundary.segments.len());
        for segment in boundary.segments {
            let xyz = self.curve(segment.model, 3)?;
            let (pcurve, repair) = self.parameter_path(de, &segment, &xyz, surface, work)?;
            // SENSE applies only to the 3D curve. A supplied parameter
            // collection is already oriented in boundary traversal order.
            let report = verify(
                &xyz,
                &pcurve,
                surface,
                segment.reversed,
                IMPORT_TOLERANCE_MM,
                MAX_GRAPH_WORK.saturating_sub(*work).min(100_000),
            )?;
            graph_work(work, report.cells + 1)?;
            if report.status != Status::WithinTolerance {
                return Err(trimmed_unsupported(
                    de,
                    "141 space curve and parameter collection lack continuous agreement",
                ));
            }
            if let Some(action) = repair {
                self.trim_repairs.push(TrimRepair {
                    entity: de,
                    curve: Some(segment.model),
                    action,
                    chart_origin: None,
                    agreement_cells: report.cells,
                });
            }
            let (edge, flip) = if let Some(&index) = curve_edges.get(&segment.model) {
                (index, false)
            } else {
                self.match_or_create_boundary_edge(de, xyz, work)?
            };
            coedges.push(Coedge::new(edge, flip ^ segment.reversed, pcurve));
        }
        let index = self.loops.len();
        self.loops.push(Loop { coedges });
        self.loop_de.push(de);
        Ok(index)
    }

    pub(super) fn bounded_face(
        &mut self,
        de: usize,
        e: &Entity,
        curve_edges: &BTreeMap<usize, usize>,
        faces: &mut BTreeMap<usize, usize>,
        work: &mut usize,
    ) -> Result<()> {
        let (kind, geometry, boundaries) = references(de, e)?;
        let surface = surface128(self.e, geometry, self.scale)?;
        let mut indices = Vec::new();
        for &id in &boundaries {
            let b = parse(id, entity(self.e, id, 141)?)?;
            if kind != b.kind || geometry != b.surface {
                return Err(trimmed_unsupported(
                    de,
                    "143 and 141 type or surface differs",
                ));
            }
            let index = self.build_141(id, b, &surface, curve_edges, work)?;
            indices.push(index);
        }
        let replay = periodic_import::replay_face(
            de,
            &surface,
            &indices,
            &mut self.loops,
            &self.edges,
            MAX_GRAPH_WORK.saturating_sub(*work),
        )?;
        graph_work(work, replay.work)?;
        self.trim_repairs.extend(replay.changes);
        let mut wires = Vec::new();
        for (&index, &id) in indices.iter().zip(&boundaries) {
            let mut wire = self.loops[index]
                .coedges
                .iter()
                .map(|c| c.pcurve.clone())
                .collect::<Vec<_>>();
            if let [curve] = wire.as_slice() {
                // Subdivide only the proof copy. A closed, one-edge boundary
                // retains its authored pcurve and edge identity in the model.
                let report = crate::bounded_wires::split_closed(
                    curve, MAX_GRAPH_WORK.saturating_sub(*work),
                )?;
                graph_work(work, report.work_used as usize)?;
                wire = report
                    .pieces
                    .ok_or_else(|| trimmed_unsupported(id, "uncertified single-edge loop"))?;
            }
            wires.push(wire);
        }
        // BDPT order does not assign roles. Require one connected region,
        // with material to the left of every authored boundary.
        let remaining = MAX_GRAPH_WORK.saturating_sub(*work) / 3;
        let region = nesting::build(
            &wires,
            1e-9,
            nesting::Limits {
                pairs: remaining.min(100_000),
                cells: remaining.min(100_000),
                domain_cells: remaining.min(1_000_000),
                ..Default::default()
            },
        )?;
        let proof = region.proof();
        graph_work(work, proof.cells + proof.pairs + proof.domain_cells)?;
        let [component] = region.components() else {
            return Err(trimmed_unsupported(
                de,
                "143 requires a single connected active region",
            ));
        };
        if region.nodes().iter().any(|node| node.reversed) {
            return Err(trimmed_unsupported(
                de,
                "141 orientation violates the active-region sense",
            ));
        }
        let loops = std::iter::once(component.outer)
            .chain(component.holes.iter().copied())
            .map(|i| indices[i])
            .collect::<Vec<_>>();
        self.push_face(de, surface, &loops, faces)
    }

    /// Standalone bounded or trimmed surface entities are independent sheet
    /// products. Never duplicate a face already used by a 514 shell.
    pub(super) fn standalone_sheets(&mut self, faces: &BTreeMap<usize, usize>) -> Result<()> {
        let assigned = self
            .shells
            .iter()
            .flat_map(|s| s.faces.iter().map(|u| u.face))
            .collect::<BTreeSet<_>>();
        for (&id, &face) in faces {
            let e = &self.e[&id];
            if assigned.contains(&face) || !(standard(e) || e.directory.ty == 144) {
                continue;
            }
            if e.directory.status.subordinate != Subordinate::Independent {
                return Err(trimmed_unsupported(
                    id,
                    "unattached subordinate trimmed face",
                ));
            }
            self.shells.push(Shell {
                faces: vec![FaceUse {
                    face,
                    reversed: false,
                }],
                closed: false,
            });
            self.shell_de.push(id);
        }
        Ok(())
    }
}
