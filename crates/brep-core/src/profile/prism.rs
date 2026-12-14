//! Exact extrusion of retained planar trim curves and conservative recognition
//! of XY prisms. Display meshes never participate in either operation.
use crate::*;

pub const MAX_PROFILE_LOOPS: usize = 64;
pub const MAX_PROFILE_CURVES: usize = 254;
pub const MAX_PROFILE_CONTROLS: usize = 8192;
const TOLERANCE: f64 = 1e-7;

#[derive(Clone, Debug)]
pub struct ProfilePrism {
    pub loops: Vec<Vec<Curve>>,
    pub z_min: f64,
    pub z_max: f64,
}
fn unsupported(message: impl Into<String>) -> Error {
    Error::new("BREP_UNSUPPORTED_OPERATION", message)
}
fn normalized(curve: &Curve) -> Curve {
    let [a, b] = curve.domain();
    let mut result = curve.clone();
    result.knots = result.knots.iter().map(|k| (k - a) / (b - a)).collect();
    result
}
fn lifted(curve: &Curve, z: f64) -> Curve {
    let mut result = curve.clone();
    for p in &mut result.control_points {
        p.push(z);
    }
    result
}
fn empty_model() -> Model {
    Model(
        brep_topology::Model {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm: TOLERANCE,
        },
        TopologyIds::default(),
    )
}
fn push_edge(model: &mut Model, vertices: [usize; 2], curve: Curve) -> usize {
    let id = model.edges.len();
    model.edges.push(Edge {
        vertices,
        curve,
        degenerate: false,
    });
    id
}
fn push_loop(model: &mut Model, coedges: Vec<Coedge>) -> usize {
    let id = model.loops.len();
    model.loops.push(Loop { coedges });
    id
}
fn push_face(
    model: &mut Model,
    surface: Surface,
    outer: usize,
    holes: Vec<usize>,
    reversed: bool,
) -> FaceUse {
    let face = model.faces.len();
    model.faces.push(Face {
        surface,
        outer,
        holes,
    });
    FaceUse { face, reversed }
}
pub(crate) fn cap_surface(bounds: [[f64; 2]; 2], z: f64) -> Surface {
    let [a, b] = bounds;
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![a[0], a[1], z], vec![a[0], b[1], z]],
            vec![vec![b[0], a[1], z], vec![b[0], b[1], z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    }
}
pub(crate) fn cap_pcurve(curve: &Curve, bounds: [[f64; 2]; 2]) -> Curve {
    let mut result = curve.clone();
    for p in &mut result.control_points {
        for i in 0..2 {
            p[i] = (p[i] - bounds[0][i]) / (bounds[1][i] - bounds[0][i]);
        }
    }
    result
}
/// Each loop traverses with material on its left. Nested islands and disjoint
/// outer loops become separate bodies; holes remain cap trim loops. Curve
/// definitions are retained exactly up to affine knot-domain normalization.
/// General rational loops require bounded simplicity, separation and nesting
/// proofs. Unsupported or unproven containment is refused before construction.
pub fn extrude(loops: &[Vec<Curve>], z_min: f64, z_max: f64) -> Result<Model> {
    extrude_impl(loops, z_min, z_max, false)
}

/// Keep the original Cartesian profile coordinates as the affine cap chart.
pub(crate) fn extrude_exact_profile(loops: &[Vec<Curve>], z_min: f64, z_max: f64) -> Result<Model> {
    extrude_impl(loops, z_min, z_max, true)
}

fn normalize_profile(loops: &[Vec<Curve>]) -> Result<Vec<Vec<Curve>>> {
    let mut profile = Vec::with_capacity(loops.len());
    for wire in loops {
        if wire.is_empty() {
            return Err(unsupported("Empty prism profile loop"));
        }
        let mut normalized_wire = Vec::new();
        for curve in wire {
            curve.validate()?;
            if curve
                .control_points
                .iter()
                .any(|p| p.len() != 2 || p.iter().any(|x| x.abs() > 1e6))
            {
                return Err(Error::new(
                    "BREP_INVALID_SIZE",
                    "Prism profile requires 2D control points within +/-1000000 mm",
                ));
            }
            // Every active knot span owns a separate boundary edge. A closed
            // multi-span circle must not collapse to one display chord at LOD1.
            if let Some(spans) =
                nurbs_core::curve_partition_agreement::exact_bezier_span_partition(curve)?
            {
                normalized_wire.extend(spans.iter().map(normalized));
                if normalized_wire.len() > MAX_PROFILE_CURVES {
                    return Err(Error::new(
                        "BREP_RESOURCE_LIMIT",
                        "Prism profile exceeds 254 active curve spans",
                    ));
                }
                continue;
            }
            let [start, end] = curve.domain();
            let mut breaks: Vec<_> = curve
                .knots
                .iter()
                .copied()
                .filter(|&t| t >= start && t <= end)
                .collect();
            breaks.dedup();
            for pair in breaks.windows(2) {
                normalized_wire.push(normalized(&curve.trim(pair[0], pair[1])?));
            }
            if normalized_wire.len() > MAX_PROFILE_CURVES {
                return Err(Error::new(
                    "BREP_RESOURCE_LIMIT",
                    "Prism profile exceeds 254 active curve spans",
                ));
            }
        }
        profile.push(normalized_wire);
    }
    Ok(profile)
}

fn build_prism_wall(
    model: &mut Model, wire: &[Curve], z_min: f64, z_max: f64,
    cap_curve: impl Fn(&Curve) -> Curve, face_uses: &mut Vec<FaceUse>,
) -> (usize, usize) {
    let mut bottom = Vec::new();
    let mut top = Vec::new();
    for curve in wire {
        let p = &curve.control_points[0];
        bottom.push(model.vertices.len());
        model.vertices.push(Vertex {
            point: [p[0], p[1], z_min],
        });
        top.push(model.vertices.len());
        model.vertices.push(Vertex {
            point: [p[0], p[1], z_max],
        });
    }
    let mut low_edges = Vec::new();
    let mut high_edges = Vec::new();
    let mut vertical = Vec::new();
    for (i, curve) in wire.iter().enumerate() {
        let j = (i + 1) % wire.len();
        low_edges.push(push_edge(
            model,
            [bottom[i], bottom[j]],
            lifted(curve, z_min),
        ));
        high_edges.push(push_edge(
            model,
            [top[i], top[j]],
            lifted(curve, z_max),
        ));
        let a = model.vertices[bottom[i]].point.to_vec();
        let b = model.vertices[top[i]].point.to_vec();
        vertical.push(push_edge(model, [bottom[i], top[i]], line(a, b)));
    }
    let bottom_wire = wire
        .iter()
        .enumerate()
        .map(|(i, c)| Coedge::new(
            low_edges[i],
            false,
            cap_curve(c),
        ))
        .collect();
    let top_wire = wire
        .iter()
        .enumerate()
        .map(|(i, c)| Coedge::new(
            high_edges[i],
            false,
            cap_curve(c),
        ))
        .collect();
    let bottom_loop = push_loop(model, bottom_wire);
    let top_loop = push_loop(model, top_wire);
    for (i, curve) in wire.iter().enumerate() {
        let j = (i + 1) % wire.len();
        let outer = push_loop(
            model,
            vec![
                Coedge::new(
                    low_edges[i],
                    false,
                    line(vec![0., 0.], vec![1., 0.]),
                ),
                Coedge::new(
                    vertical[j],
                    false,
                    line(vec![1., 0.], vec![1., 1.]),
                ),
                Coedge::new(
                    high_edges[i],
                    true,
                    line(vec![1., 1.], vec![0., 1.]),
                ),
                Coedge::new(
                    vertical[i],
                    true,
                    line(vec![0., 1.], vec![0., 0.]),
                ),
            ],
        );
        let surface = Surface {
            degree_u: curve.degree,
            degree_v: 1,
            knots_u: curve.knots.clone(),
            knots_v: vec![0., 0., 1., 1.],
            control_points: curve
                .control_points
                .iter()
                .map(|p| vec![vec![p[0], p[1], z_min], vec![p[0], p[1], z_max]])
                .collect(),
            weights: curve.weights.iter().map(|w| vec![*w, *w]).collect(),
            periodic_u: curve.periodic,
            periodic_v: false,
        };
        face_uses.push(push_face(model, surface, outer, vec![], false));
    }
    (bottom_loop, top_loop)
}

fn extrude_impl(
    loops: &[Vec<Curve>],
    z_min: f64,
    z_max: f64,
    exact_caps: bool,
) -> Result<Model> {
    if !z_min.is_finite()
        || !z_max.is_finite()
        || z_min.abs() > 1e6
        || z_max.abs() > 1e6
        || z_max - z_min < 1e-5
    {
        return Err(Error::new(
            "BREP_INVALID_SIZE",
            "Prism Z limits must be finite within +/-1000000 mm with height at least 0.00001 mm",
        ));
    }
    let curve_count = loops.iter().map(Vec::len).sum::<usize>();
    let control_count = loops
        .iter()
        .flatten()
        .map(|c| c.control_points.len())
        .sum::<usize>();
    if loops.len() > MAX_PROFILE_LOOPS
        || curve_count > MAX_PROFILE_CURVES
        || control_count > MAX_PROFILE_CONTROLS
    {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Prism profile exceeds 64 loops, 254 curves or 8192 control points",
        ));
    }
    if loops.is_empty() {
        return Ok(empty_model());
    }
    let profile = normalize_profile(loops)?;
    let curve_count = profile.iter().map(Vec::len).sum::<usize>();
    if curve_count > MAX_PROFILE_CURVES {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Prism profile exceeds 254 active curve spans",
        ));
    }
    let components = if profile.iter().flatten().any(|c| crate::bezier_profile::requires_general(c,TOLERANCE)) {
        let (components,depths)=crate::bezier_profile::classify_components(&profile,TOLERANCE)?;
        for (wire,depth) in profile.iter().zip(depths){if (crate::bezier_profile::signed_area(wire,TOLERANCE)?>0.)!=(depth%2==0){return Err(unsupported("Bézier boundaries require material-left winding"));}}
        components
    } else { crate::profile_region::components(&profile, TOLERANCE)? };
    if curve_count + 2 * components.len() > 256 {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Prism exceeds 256 faces including caps",
        ));
    }
    let mut model = empty_model();
    for (outer, holes) in components {
        let members: Vec<_> = std::iter::once(outer).chain(holes).collect();
        let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        for p in members
            .iter()
            .flat_map(|&i| profile[i].iter())
            .flat_map(|c| &c.control_points)
        {
            for k in 0..2 {
                bounds[0][k] = bounds[0][k].min(p[k]);
                bounds[1][k] = bounds[1][k].max(p[k]);
            }
        }
        if (0..2).any(|i| bounds[1][i] <= bounds[0][i]) {
            return Err(unsupported("Prism profile has degenerate bounds"));
        }
        let cap_curve = |curve: &Curve| {
            if exact_caps { curve.clone() } else { cap_pcurve(curve, bounds) }
        };
        let cap = |z| {
            let mut surface = cap_surface(bounds, z);
            if exact_caps {
                let [[x0, y0], [x1, y1]] = bounds;
                surface.knots_u = vec![x0, x0, x1, x1];
                surface.knots_v = vec![y0, y0, y1, y1];
            }
            surface
        };
        let mut face_uses = Vec::new();
        let mut bottom_loops = Vec::new();
        let mut top_loops = Vec::new();
        for member in members {
            let wire = &profile[member];
            let (bottom, top) = build_prism_wall(&mut model, wire, z_min, z_max, cap_curve, &mut face_uses);
            bottom_loops.push(bottom);
            top_loops.push(top);
        }
        face_uses.push(push_face(
            &mut model,
            cap(z_min),
            bottom_loops[0],
            bottom_loops[1..].to_vec(),
            true,
        ));
        face_uses.push(push_face(
            &mut model,
            cap(z_max),
            top_loops[0],
            top_loops[1..].to_vec(),
            false,
        ));
        let shell = model.shells.len();
        model.shells.push(Shell {
            faces: face_uses,
            closed: true,
        });
        model.bodies.push(Body {
            outer_shell: shell,
            inner_shells: vec![],
        });
    }
    model.rebuild_topology_ids();
    model.validate()?;
    Ok(model)
}

/// Ruled loft from a retained profile to its uniformly scaled, translated copy.
/// Every intermediate section is an affine image with strictly positive scale,
/// so it preserves the admitted profile's components, holes and orientation.
/// This is not the general correspondence problem for independent profiles.
pub fn loft_scaled(
    loops: &[Vec<Curve>], z_min: f64, z_max: f64, scale: f64, offset: [f64; 2],
) -> Result<Model> {
    if !scale.is_finite() || scale <= 0. || !offset.iter().all(|x| x.is_finite()) {
        return Err(Error::new("BREP_INVALID_SIZE", "Loft requires a finite positive scale and finite offset"));
    }
    let mut model = extrude(loops, z_min, z_max)?;
    let map = |p: &mut [f64]| -> Result<()> {
        let t = (p[2]-z_min)/(z_max-z_min);
        let factor = 1.+t*(scale-1.);
        for i in 0..2 { p[i] = factor*p[i]+t*offset[i]; }
        if p.iter().any(|x| !x.is_finite() || x.abs()>1e6) {
            return Err(Error::new("BREP_INVALID_SIZE", "Loft control coordinates exceed +/-1000000 mm"));
        }
        Ok(())
    };
    for vertex in &mut model.vertices { map(&mut vertex.point)?; }
    for edge in &mut model.edges {
        for point in &mut edge.curve.control_points { map(point)?; }
    }
    for face in &mut model.faces {
        for row in &mut face.surface.control_points {
            for point in row { map(point)?; }
        }
    }
    model.validate()?;
    Ok(model)
}

mod recognition;
pub use recognition::recognize;
pub(crate) use recognition::{cap_plane_is_proven, directed_edge, planar_cap_z, side_is_proven};

#[cfg(test)]
#[path = "../tests/prism_imported_caps.rs"]
mod imported_cap_tests;

mod lightening;
pub use lightening::{LighteningPlan, LighteningResult, lighten};
