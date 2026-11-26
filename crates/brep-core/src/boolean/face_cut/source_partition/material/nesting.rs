//! Orientation of closed lenses from two single-valued sheets over a common
//! projection. Relative placement follows from material on the source sheet.
use super::*;

pub struct OrientedShells {
    pub topology: SewnTopology,
    /// True denotes an inward-facing cavity. None is an unresolved role.
    pub cavity: Vec<Option<bool>>,
}

/// Injectivity of the flattened surface proves one height per projected point.
/// The copied two coordinates and the rational weights are unchanged.
fn graph(s: &crate::Surface, height: usize) -> Result<bool> {
    let mut projection = s.clone();
    for p in projection.control_points.iter_mut().flatten() {
        p[height] = 0.;
    }
    Ok(nurbs_core::surface_injectivity::certify_chart(&projection, 10000)?.proven)
}

impl PartitionMaterial<'_> {
    /// Classify complete two-face lenses; assign shell ownership only when
    /// the remaining exterior is forced by bounded, nonempty Boolean material.
    pub fn oriented_shells(
        &self,
        op: BooleanMaterialOp,
        side: BooleanSourceSide,
    ) -> Result<Vec<OrientedShells>> {
        let topologies = self.sew_shells(op, side)?;
        topologies
            .into_iter()
            .enumerate()
            .map(|(part, mut topology)| {
                let (op, side) = if matches!(op, BooleanMaterialOp::Xor) {
                    (
                        BooleanMaterialOp::Difference,
                        if part == 0 {
                            BooleanSourceSide::First
                        } else {
                            BooleanSourceSide::Second
                        },
                    )
                } else {
                    (op, side)
                };
                let [source, target] = self.selected(op, side);
                let mut roles = Vec::with_capacity(topology.shells.len());
                for shell in &topology.shells {
                    let role = if let [a, b] = &shell.faces[..] {
                        let mut ids = [a.face, b.face];
                        ids.sort();
                        if ids[0] < source.len() && ids[1] >= source.len() {
                            self.lens_role(&topology, ids, &source, &target)?
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    // For a subset operation an unflipped patch facing the unbounded
                    // exterior of an input also faces the unbounded result exterior.
                    let touches_exterior = shell.faces.iter().any(|u| {
                        let from_source = u.face < source.len();
                        let operand_first = from_source == matches!(side, BooleanSourceSide::First);
                        let is_subset = [false, true].into_iter().all(|other| {
                            !if operand_first {
                                op.material(false, other)
                            } else {
                                op.material(other, false)
                            }
                        });
                        is_subset
                            && exposed_input_face(
                                self.cut.operands()[usize::from(!from_source)],
                                &topology.faces[u.face].surface,
                                u.reversed,
                            )
                    });
                    if touches_exterior && role == Some(true) {
                        return Err(unresolved("Input exterior contradicts lens orientation"));
                    }
                    roles.push(if touches_exterior { Some(false) } else { role });
                }
                let possible_outer: Vec<_> = roles
                    .iter()
                    .enumerate()
                    .filter_map(|(i, r)| (*r != Some(true)).then_some(i))
                    .collect();
                if let [outer] = possible_outer.as_slice() {
                    // All material operations are bounded. With exactly one
                    // possible outer shell, every proven cavity belongs to it.
                    roles[*outer] = Some(false);
                    topology.bodies.push(brep_topology::Body {
                        outer_shell: *outer,
                        inner_shells: (0..roles.len()).filter(|&i| i != *outer).collect(),
                    });
                } else if roles.iter().all(|r| *r == Some(false)) {
                    topology.bodies.extend((0..roles.len()).map(|outer_shell| {
                        brep_topology::Body {
                            outer_shell,
                            inner_shells: vec![],
                        }
                    }));
                }
                topology.validate_topology_with_vertices(|_| Ok(()))?;
                Ok(OrientedShells {
                    topology,
                    cavity: roles,
                })
            })
            .collect()
    }

    fn lens_role(
        &self,
        t: &SewnTopology,
        ids: [usize; 2],
        a: &[FaceUse],
        b: &[FaceUse],
    ) -> Result<Option<bool>> {
        let [first, second] = ids.map(|i| &t.faces[i]);
        if !first.holes.is_empty() || !second.holes.is_empty() {
            return Ok(None);
        }
        let ring = |outer: usize| {
            t.loops[outer]
                .coedges
                .iter()
                .map(|c| c.edge)
                .collect::<std::collections::BTreeSet<_>>()
        };
        let rim = ring(first.outer);
        if rim.len() != t.loops[first.outer].coedges.len()
            || rim.len() != t.loops[second.outer].coedges.len()
            || rim != ring(second.outer)
        {
            return Ok(None);
        }
        let source = &a[ids[0]];
        let target = &b[ids[1] - a.len()];
        let layout = self.cut.layout();
        if target.face >= layout.topology.faces.len() {
            return Ok(None);
        }
        let original_target = self.cut.operands()[1].model();
        let original_use = original_target
            .shells
            .iter()
            .flat_map(|s| &s.faces)
            .find(|u| u.face == layout.face)
            .ok_or_else(|| unresolved("Missing target cap orientation"))?;
        let bounds = control_bounds(&first.surface)?;
        let other = control_bounds(&second.surface)?;
        for height in 0..3 {
            // The vertical segment joining the sheets stays over the source
            // footprint, and between the extreme heights of the two carriers.
            let mut prism = bounds;
            prism[height] = [
                bounds[height][0].min(other[height][0]),
                bounds[height][1].max(other[height][1]),
            ];
            let mut clear = true;
            for (i, face) in original_target.faces.iter().enumerate() {
                if i == layout.face {
                    continue;
                }
                let f = control_bounds(&face.surface)?;
                if !(0..3).any(|k| f[k][1] < prism[k][0] || prism[k][1] < f[k][0]) {
                    clear = false;
                    break;
                }
            }
            if clear && graph(&first.surface, height)? && graph(&second.surface, height)? {
                // At the target sheet the bounded lens lies toward the source
                // sheet. Its side equals the source witness material because
                // the segment meets no other target boundary.
                let reversed = target.reversed ^ original_use.reversed;
                return Ok(Some(self.source_inside[source.face] == reversed));
            }
        }
        Ok(None)
    }
}

// A carrier can occur on multiple authored faces. Admit this sufficient proof
// only if every possible original use faces infinity with the same orientation.
fn exposed_input_face(
    solid: &QualifiedClosedSolid,
    surface: &crate::Surface,
    reversed: bool,
) -> bool {
    let Some(parents) = solid
        .geometry()
        .nesting
        .as_ref()
        .and_then(|r| r.parents.as_ref())
    else {
        return false;
    };
    let model = solid.model();
    let mut found = false;
    for (shell_id, shell) in model.shells.iter().enumerate() {
        for u in &shell.faces {
            if &model.faces[u.face].surface == surface {
                if parents[shell_id].is_some() || u.reversed != reversed {
                    return false;
                }
                found = true;
            }
        }
    }
    found
}
