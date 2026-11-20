//! One native entry point for complete closed graph Boolean components.
use super::*;
mod knot_cells;
use crate::trimmed_shell_recipe as shell;
pub type GraphBooleanLimits = GraphLensLimits;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphBooleanOperation {
    Union,
    Intersection,
    Difference { minuend: usize },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphBooleanComponent {
    Envelope,
    InnerDifference,
    AnnularDifference,
}
pub struct ClosedGraphBoolean {
    boundary: shell::ClosedBoundary,
    operation: GraphBooleanOperation,
    component: GraphBooleanComponent,
    operations: usize,
}
impl ClosedGraphBoolean {
    pub fn model(&self) -> &Model {
        self.boundary.model()
    }
    pub fn operation(&self) -> GraphBooleanOperation {
        self.operation
    }
    pub fn component(&self) -> GraphBooleanComponent {
        self.component
    }
    pub fn operations(&self) -> usize {
        self.operations
    }
    pub fn audit_volume(
        self,
        tolerance_uv: f64,
        limits: crate::volume_validity::Limits,
    ) -> crate::Result<shell::VolumeReport> {
        self.boundary.audit_volume(tolerance_uv, limits)
    }
    pub fn audit_volume_with_linear(
        self,
        tolerance_uv: f64,
        limits: crate::volume_validity::Limits,
        max_linear_cells: usize,
    ) -> crate::Result<shell::VolumeReport> {
        self.boundary
            .audit_volume_with_linear(tolerance_uv, limits, max_linear_cells)
    }
}
/// Selection never authorizes a component: the chosen constructor freshly
/// replays original bodies, the complete SS partition and material roles before
/// constructing its immutable boundary. Result volume admission stays separate.
pub fn assemble_closed_graph_boolean(
    material: &QualifiedClosedGraphMaterial<'_, '_, '_, '_, '_, '_>,
    operation: GraphBooleanOperation,
    limits: GraphBooleanLimits,
) -> Result<ClosedGraphBoolean> {
    let (boundary, component, operations) = match operation {
        GraphBooleanOperation::Union | GraphBooleanOperation::Intersection => {
            let op = if operation == GraphBooleanOperation::Union {
                GraphEnvelopeOperation::Union
            } else {
                GraphEnvelopeOperation::Intersection
            };
            let result = assemble_closed_graph_envelope(
                material,
                op,
                GraphEnvelopeLimits {
                    operations: limits.operations,
                    tolerance_uv: limits.tolerance_uv,
                    face: limits.face,
                },
            )?;
            let operations = result.operations();
            (
                result.into_boundary(),
                GraphBooleanComponent::Envelope,
                operations,
            )
        }
        GraphBooleanOperation::Difference { minuend } => {
            if minuend > 1 {
                return Err(invalid("Choose original graph minuend 0 or 1"));
            }
            let inner = material
                .faces()
                .iter()
                .find(|f| f.sector.side == minuend && f.sector.inner)
                .ok_or_else(|| unproven("Missing complete original inner role"))?;
            if inner.inside_other {
                let result = assemble_closed_graph_annulus(material, minuend, limits)?;
                let operations = result.operations();
                (
                    result.into_boundary(),
                    GraphBooleanComponent::AnnularDifference,
                    operations,
                )
            } else {
                let result = assemble_closed_graph_lens(material, minuend, limits)?;
                let operations = result.operations();
                (
                    result.into_boundary(),
                    GraphBooleanComponent::InnerDifference,
                    operations,
                )
            }
        }
    };
    Ok(ClosedGraphBoolean {
        boundary,
        operation,
        component,
        operations,
    })
}

pub(super) fn volume_limits() -> crate::volume_validity::Limits {
    crate::volume_validity::Limits {
        boundary: crate::boundary_embedding::Limits {
            exact_work: 1000000,
            trim_pairs: 10000,
            trim_cells: 100000,
            trim_domain_cells: 1000000,
            spans: 1000,
            contacts: crate::face_contacts::Limits {
                pairs: 10000,
                cells: 100000,
                domain_cells: 1000000,
                cells_per_pair: 1000,
                domain_cells_per_pair: 10000,
            },
        },
        nesting_pairs: 100,
        nesting_cells: 100000,
        nesting_domain_cells: 1000000,
        orientation_cells: 100000,
        orientation_domain_cells: 1000000,
        orientation_spans: 100,
    }
}

// Identify plausible caps cheaply. Qualification below verifies the topology,
// parameter laws, floor and all four walls on the original bodies.
fn cap_indices(model: &Model, axes: [usize; 3]) -> Option<[usize; 2]> {
    if model.faces.len() != 6 {
        return None;
    }
    let mut caps = model.faces.iter().enumerate().filter(|(_, face)| {
        let net = &face.surface.control_points;
        axes[..2]
            .iter()
            .all(|&k| net.iter().flatten().any(|p| p[k] != net[0][0][k]))
    });
    let (i, a) = caps.next()?;
    let (j, b) = caps.next()?;
    if caps.next().is_some() {
        return None;
    }
    let floor_z = |face: &crate::Face| {
        let z = face.surface.control_points[0][0][axes[2]];
        face.surface
            .control_points
            .iter()
            .flatten()
            .all(|p| p[axes[2]] == z)
            .then_some(z)
    };
    match (floor_z(a), floor_z(b)) {
        (Some(x), Some(y)) if x < y => Some([j, i]),
        (Some(_), None) => Some([j, i]),
        (None, Some(_)) => Some([i, j]),
        (Some(x), Some(y)) if y < x => Some([i, j]),
        _ => None,
    }
}

pub(crate) fn try_closed_difference(a: &Model, b: &Model) -> Option<Model> {
    let matrix = |axis: usize| {
        let mut m = [[0.; 4]; 4];
        for i in 0..3 {
            m[i][(i + axis) % 3] = 1.;
        }
        m[3][3] = 1.;
        m
    };
    for axis in 0..3 {
        let axes = [axis, (axis + 1) % 3, (axis + 2) % 3];
        let (Some(first), Some(second)) = (cap_indices(a, axes), cap_indices(b, axes)) else {
            continue;
        };
        if axis == 0 {
            if let Ok(model) = difference_in_frame(a, b, first, second) {
                return Some(model);
            }
        } else {
            let local_a = crate::transform::affine(a, matrix(axis)).ok()?;
            let local_b = crate::transform::affine(b, matrix(axis)).ok()?;
            if let Ok(model) = difference_in_frame(&local_a, &local_b, first, second) {
                return crate::transform::affine(&model, matrix(3 - axis)).ok();
            }
        }
    }
    None
}
pub(super) fn difference_in_frame(
    a: &Model,
    b: &Model,
    ac: [usize; 2],
    bc: [usize; 2],
) -> Result<Model> {
    if [(a, ac), (b, bc)].iter().any(|(m, caps)| {
        let s = &m.faces[caps[0]].surface;
        s.knots_u.len() > 2 * (s.degree_u + 1) || s.knots_v.len() > 2 * (s.degree_v + 1)
    }) {
        return knot_cells::subtract(a, b, ac, bc);
    }
    closed_difference(a, b, ac, bc)
}
pub(super) fn closed_difference(
    a: &Model,
    b: &Model,
    [ra, fa]: [usize; 2],
    [rb, fb]: [usize; 2],
) -> Result<Model> {
    use nurbs_core::ss_intersection as ss;
    let sources = ss::FiberSources::new(&a.faces[ra].surface, &b.faces[rb].surface)?;
    let intersection = ss::qualify_quadratic_graph_ss(&sources, Default::default())?;
    if intersection.branches().len() != 1 || !intersection.branches()[0].closed {
        return Err(unproven("Expected one closed interior branch"));
    }
    let uv = 1e-8;
    let curves = intersection.construct_graph_curves_with_dyadic_proposals(
        ss::GraphCurveTolerances {
            world: a.tolerance_mm.min(b.tolerance_mm),
            uv,
        },
        Default::default(),
    )?;
    let member = qualify(&curves, [(a, ra), (b, rb)], uv, Default::default())?;
    let closed = partition_closed_branches(&member, Default::default())?;
    let sides = qualify_closed_graph_sides(&closed, Default::default())?;
    let budget = crate::graph_body::Limits::default();
    let bodies = [
        crate::graph_body::qualify(a, ra, fa, &budget)?,
        crate::graph_body::qualify(b, rb, fb, &budget)?,
    ];
    let material =
        qualify_closed_graph_material(&sides, [&bodies[0], &bodies[1]], Default::default())?;
    let solid = assemble_closed_graph_boolean(
        &material,
        GraphBooleanOperation::Difference { minuend: 0 },
        GraphBooleanLimits {
            operations: 1_000_000,
            tolerance_uv: uv,
            face: crate::trimmed_face_recipe::Limits {
                pairs: 10000,
                region_cells: 100000,
                domain_cells: 100000,
                agreement_cells: 100000,
            },
        },
    )?;
    let admitted = solid
        .audit_volume(uv, volume_limits())?
        .into_qualified()
        .map_err(|r| {
            let report = r.report();
            unproven(&format!("Sewn boundary volume is unproven: embedded {}, nesting {:?}, orientations {:?}",
                report.boundary.proven, report.nesting.as_ref().and_then(|n| n.roles_consistent),
                report.orientations.iter().map(|s| s.outward).collect::<Vec<_>>()))
        })?;
    let mut model = admitted.model().clone();
    model.inherit_topology_ids(&[a, b]);
    model.validate()?;
    Ok(model)
}
