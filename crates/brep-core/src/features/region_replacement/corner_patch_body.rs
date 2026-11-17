//! Explicit canonical-cube topology for the constructive corner patch family.
//! C0 closure is mandatory; G2, curvature, trims and material are separate gates.
use super::CornerPatchNetwork;
use crate::{Body, Coedge, Curve, Edge, Face, FaceUse, Loop, Model, Shell, Surface, Vertex};
use nurbs_core::{Error, Result, surface::Axis};
use std::collections::BTreeMap;
pub struct CornerPatchBody {
    pub model: Model,
    pub cap_faces: [usize; 3],
    pub strip_faces: [usize; 3],
    pub stop_faces: [usize; 3],
    /// Central interfaces and strip/support contacts; original cube edges and
    /// planar far stops remain sharp and are not included in this G2 scope.
    pub smooth_edges: Vec<usize>,
}
fn check(ok: bool, s: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::new("BREP_CORNER_PATCH_BODY", s))
    }
}
fn line(a: [f64; 2], b: [f64; 2]) -> Result<Curve> {
    Curve::from_polyline(vec![a.to_vec(), b.to_vec()])
}
fn side(s: &Surface, e: usize) -> Result<Curve> {
    match e {
        0 => s.iso(Axis::V, 0.),
        1 => s.iso(Axis::U, 1.),
        2 => s.iso(Axis::V, 1.)?.reverse(),
        _ => s.iso(Axis::U, 0.)?.reverse(),
    }
}
fn projected(c: &Curve, s: &Surface) -> Result<Curve> {
    check(
        s.degree_u == 1
            && s.degree_v == 1
            && s.control_points.len() == 2
            && s.control_points[0].len() == 2
            && s.weights.iter().flatten().all(|w| *w == 1.),
        "Plane pullback needs an authored affine chart",
    )?;
    let o: [f64; 3] = s.control_points[0][0].clone().try_into().unwrap();
    let u: [f64; 3] = s.control_points[1][0].clone().try_into().unwrap();
    let v: [f64; 3] = s.control_points[0][1].clone().try_into().unwrap();
    let u_span = s.knots_u[s.control_points.len()] - s.knots_u[s.degree_u];
    let v_span = s.knots_v[s.control_points[0].len()] - s.knots_v[s.degree_v];
    let u = std::array::from_fn::<_, 3, _>(|k| (u[k] - o[k]) / u_span);
    let v = std::array::from_fn::<_, 3, _>(|k| (v[k] - o[k]) / v_span);
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
    let mut p = c.clone();
    p.control_points = c
        .control_points
        .iter()
        .map(|p| {
            let d = std::array::from_fn(|k| p[k] - o[k]);
            vec![dot(d, u) / dot(u, u), dot(d, v) / dot(v, v)]
        })
        .collect();
    p.validate()?;
    Ok(p)
}
pub(super) struct Build {
    pub(super) m: Model,
    edges: BTreeMap<(usize, usize), usize>,
}
impl Build {
    pub(super) fn empty(tolerance_mm:f64)->Self {
        Self {m:Model(brep_topology::Model {vertices:vec![],edges:vec![],loops:vec![],faces:vec![],shells:vec![],bodies:vec![],tolerance_mm},Default::default()),edges:BTreeMap::new()}
    }
    pub(super) fn node(&mut self, p: [f64; 3]) -> usize {
        let i = self.m.vertices.len();
        self.m.vertices.push(Vertex { point: p });
        i
    }
    fn edge(&mut self, a: usize, b: usize, mut c: Curve) -> Result<usize> {
        let key = (a.min(b), a.max(b));
        if let Some(&e) = self.edges.get(&key) {
            return Ok(e);
        }
        // Binding follows explicit vertex roles, never a spatial nearest match.
        for (node, last) in [(a, false), (b, true)] {
            let p = if last {
                c.control_points.last_mut().unwrap()
            } else {
                &mut c.control_points[0]
            };
            check(
                (0..3).all(|k| {
                    (p[k] - self.m.vertices[node].point[k]).abs() <= self.m.tolerance_mm / 16.
                }),
                "Curve endpoint does not match its owned vertex role",
            )?;
            *p = self.m.vertices[node].point.to_vec();
        }
        c.validate()?;
        let e = self.m.edges.len();
        self.m.edges.push(Edge {
            vertices: [a, b],
            curve: c,
            degenerate: false,
        });
        self.edges.insert(key, e);
        Ok(e)
    }
    pub(super) fn curve(&self, a: usize, b: usize) -> Result<Curve> {
        if let Some(&i) = self.edges.get(&(a.min(b), a.max(b))) {
            let e = &self.m.edges[i];
            if e.vertices[0] == a {
                Ok(e.curve.clone())
            } else {
                e.curve.reverse()
            }
        } else {
            Curve::from_polyline(vec![
                self.m.vertices[a].point.to_vec(),
                self.m.vertices[b].point.to_vec(),
            ])
        }
    }
    pub(super) fn face(&mut self, s: Surface, segments: Vec<(usize, usize, Curve, Curve)>) -> Result<usize> {
        let mut coedges = Vec::new();
        for (a, b, c, p) in segments {
            let e = self.edge(a, b, c)?;
            coedges.push(Coedge::new(e, self.m.edges[e].vertices[0] != a, p));
        }
        let area = coedges
            .iter()
            .map(|c| {
                let a = &c.pcurve.control_points[0];
                let b = c.pcurve.control_points.last().unwrap();
                a[0] * b[1] - a[1] * b[0]
            })
            .sum::<f64>();
        check(area.is_finite() && area != 0., "No UV orientation proposal")?;
        if area < 0. {
            coedges.reverse();
            for c in &mut coedges {
                c.reversed = !c.reversed;
                c.pcurve = c.pcurve.reverse()?;
            }
        }
        let w = self.m.loops.len();
        self.m.loops.push(Loop { coedges });
        let f = self.m.faces.len();
        self.m.faces.push(Face {
            surface: s,
            outer: w,
            holes: vec![],
        });
        Ok(f)
    }
    fn plane_face(
        &mut self,
        mut s: Surface,
        path: &[usize],
        curves: &BTreeMap<(usize, usize), Curve>,
    ) -> Result<usize> {
        // Coordinate planes use physical UV clocks. Normalising a dyadic
        // edge pole by a non-power-of-two extent and rounding loses exact
        // edge/lift identity, although the surface itself is unchanged.
        for axis in 0..2 {
            let a = &s.control_points[0][0];
            let z = if axis == 0 {
                &s.control_points[1][0]
            } else {
                &s.control_points[0][1]
            };
            let components = (0..3).filter(|&k| z[k] != a[k]).collect::<Vec<_>>();
            check(
                components.len() == 1,
                "Physical UV chart needs coordinate-plane axes",
            )?;
            let length = (z[components[0]] - a[components[0]]).abs();
            if axis == 0 {
                s.knots_u = vec![0., 0., length, length];
            } else {
                s.knots_v = vec![0., 0., length, length];
            }
        }
        let mut segments = Vec::new();
        for i in 0..path.len() {
            let a = path[i];
            let b = path[(i + 1) % path.len()];
            let c = if let Some(c) = curves.get(&(a, b)) {
                c.clone()
            } else if let Some(c) = curves.get(&(b, a)) {
                c.reverse()?
            } else {
                self.curve(a, b)?
            };
            self.edge(a, b, c)?;
            let authored = self.curve(a, b)?;
            let p = projected(&authored, &s)?;
            segments.push((a, b, authored, p));
        }
        self.face(s, segments)
    }
}
/// Build a closed proposal at the origin corner of a canonical cuboid.
/// All shared curves and vertices
/// have explicit construction roles. Source plane geometry and identities are
/// retained; their UV clocks are reparameterised to physical coordinate units.
pub fn propose_corner_patch_body(
    source: &Model,
    net: &CornerPatchNetwork,
) -> Result<CornerPatchBody> {
    source.validate()?;
    let extent = std::array::from_fn(|axis| source.vertices.iter()
        .map(|v| v.point[axis]).fold(0., f64::max));
    check(
        extent.iter().all(|&length| length.is_finite() && length > 0.)
            && source.0 == crate::cuboid([0.; 3], extent)?.0,
        "This constructor requires a canonical origin-anchored cuboid",
    )?;
    check(
        net.caps.len() == 3
            && net.strips.len() == 3
            && net.cap_nodes == [[0, 5, 6, 4], [1, 3, 6, 5], [2, 4, 6, 3]],
        "Unsupported corner chart ownership",
    )?;
    check(
        net.caps.iter().all(|s| {
            s.degree_u == 7
                && s.degree_v == 7
                && s.control_points.len() == 8
                && s.control_points.iter().all(|r| r.len() == 8)
        }) && net.strips.iter().all(|s| {
            s.degree_u == 5
                && s.degree_v == 5
                && s.control_points.len() == 6
                && s.control_points.iter().all(|r| r.len() == 6)
        }),
        "Unsupported corner support dimensions",
    )?;
    for s in net.caps.iter().chain(&net.strips) {
        s.validate()?;
    }
    let radius = net.strips[0].control_points[0][0][0];
    let stop = net.strips[0].control_points[0][5][0];
    check(
        radius > 0. && stop > radius && extent.iter().all(|&length| stop < length),
        "Corner reaches another original cube corner",
    )?;
    let empty = brep_topology::Model {
        vertices: vec![],
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm: source.tolerance_mm,
    };
    let mut b = Build {
        m: Model(empty, Default::default()),
        edges: BTreeMap::new(),
    };
    let mut originals = BTreeMap::new();
    for i in 1..8 {
        originals.insert(i, b.node(source.vertices[i].point));
    }
    let mut core = [0usize; 7];
    for k in 0..3 {
        let mut p = [radius; 3];
        p[k] = 0.;
        core[k] = b.node(p);
    }
    for k in 0..3 {
        let near = net.strips[k].iso(Axis::V, 0.)?.trim(0., 0.5)?;
        core[3 + k] = b.node(
            near.control_points
                .last()
                .unwrap()
                .clone()
                .try_into()
                .unwrap(),
        );
    }
    core[6] = b.node(net.caps[0].control_points[7][7].clone().try_into().unwrap());
    let mut stops = [0usize; 3];
    let mut far = [[0usize; 2]; 3];
    for k in 0..3 {
        let mut p = [0.; 3];
        p[k] = stop;
        stops[k] = b.node(p);
        for s in 0..2 {
            far[k][s] = b.node(
                net.strips[k].control_points[s * 5][5]
                    .clone()
                    .try_into()
                    .unwrap(),
            );
        }
    }
    // Seed original edges in their original direction; root-trim the three
    // incident tails at the explicit stop plane, without proximity welding.
    let mut old_edges = BTreeMap::new();
    for (i, e) in source.edges.iter().enumerate() {
        let (a, z, c) = if e.vertices.contains(&0) {
            let other = *e.vertices.iter().find(|&&v| v != 0).unwrap();
            let axis = (0..3)
                .find(|&k| source.vertices[other].point[k] == extent[k])
                .unwrap();
            let d = e.curve.domain();
            let t = d[0] + (d[1] - d[0]) * stop / extent[axis];
            if e.vertices[0] == 0 {
                (stops[axis], originals[&other], e.curve.trim(t, d[1])?)
            } else {
                (
                    originals[&other],
                    stops[axis],
                    e.curve.trim(d[0], d[1] - t + d[0])?,
                )
            }
        } else {
            (
                originals[&e.vertices[0]],
                originals[&e.vertices[1]],
                e.curve.clone(),
            )
        };
        old_edges.insert(i, b.edge(a, z, c)?);
    }
    let mut contacts = BTreeMap::new();
    for axis in 0..3 {
        let first = core[(axis + 2) % 3];
        let last = core[(axis + 1) % 3];
        contacts.insert((first, far[axis][0]), net.strips[axis].iso(Axis::U, 0.)?);
        contacts.insert((last, far[axis][1]), net.strips[axis].iso(Axis::U, 1.)?);
    }
    let original_node = |axis_a: usize, axis_b: Option<usize>| -> usize {
        let mut p = [0.; 3];
        p[axis_a] = extent[axis_a];
        if let Some(k) = axis_b {
            p[k] = extent[k];
        }
        let i = source.vertices.iter().position(|v| v.point == p).unwrap();
        originals[&i]
    };
    for (f, sf) in source.faces.iter().enumerate() {
        let plane = (0..3)
            .find_map(|k| {
                let x = sf.surface.control_points[0][0][k];
                sf.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[k] == x)
                    .then_some((k, x))
            })
            .unwrap();
        if plane.1 == extent[plane.0] {
            let mut seg = Vec::new();
            for c in &source.loops[sf.outer].coedges {
                let oe = &source.edges[c.edge];
                let a = originals[&oe.vertices[usize::from(c.reversed)]];
                let z = originals[&oe.vertices[usize::from(!c.reversed)]];
                let curve = b.curve(a, z)?;
                seg.push((a, z, curve, c.pcurve.clone()));
            }
            check(
                b.face(sf.surface.clone(), seg)? == f,
                "Source face order changed",
            )?;
        } else {
            let a = plane.0;
            let y = (a + 1) % 3;
            let z = (a + 2) % 3;
            let path = [
                stops[y],
                original_node(y, None),
                original_node(y, Some(z)),
                original_node(z, None),
                stops[z],
                far[z][1],
                core[a],
                far[y][0],
            ];
            check(
                b.plane_face(sf.surface.clone(), &path, &contacts)? == f,
                "Source face order changed",
            )?;
        }
    }
    let mut strip_faces = [0; 3];
    for axis in 0..3 {
        let s = &net.strips[axis];
        let a = core[(axis + 2) % 3];
        let mid = core[3 + axis];
        let z = core[(axis + 1) % 3];
        let near = s.iso(Axis::V, 0.)?;
        strip_faces[axis] = b.face(
            s.clone(),
            vec![
                (a, mid, near.trim(0., 0.5)?, line([0., 0.], [0.5, 0.])?),
                (mid, z, near.trim(0.5, 1.)?, line([0.5, 0.], [1., 0.])?),
                (
                    z,
                    far[axis][1],
                    s.iso(Axis::U, 1.)?,
                    line([1., 0.], [1., 1.])?,
                ),
                (
                    far[axis][1],
                    far[axis][0],
                    s.iso(Axis::V, 1.)?.reverse()?,
                    line([1., 1.], [0., 1.])?,
                ),
                (
                    far[axis][0],
                    a,
                    s.iso(Axis::U, 0.)?.reverse()?,
                    line([0., 1.], [0., 0.])?,
                ),
            ],
        )?;
    }
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let mut cap_faces = [0; 3];
    for f in 0..3 {
        let path = net.cap_nodes[f].map(|i| core[i]);
        let mut seg = Vec::new();
        for e in 0..4 {
            seg.push((
                path[e],
                path[(e + 1) % 4],
                side(&net.caps[f], e)?,
                line(uv[e], uv[(e + 1) % 4])?,
            ));
        }
        cap_faces[f] = b.face(net.caps[f].clone(), seg)?;
    }
    let mut stop_faces = [0; 3];
    for axis in 0..3 {
        let r = net.strips[axis].control_points[0][5][(axis + 1) % 3];
        let mut cp = vec![vec![vec![0.; 3]; 2]; 2];
        for i in 0..2 {
            for j in 0..2 {
                cp[i][j][axis] = stop;
                cp[i][j][(axis + 1) % 3] = i as f64 * r;
                cp[i][j][(axis + 2) % 3] = j as f64 * r;
            }
        }
        let s = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: cp,
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let mut curves = BTreeMap::new();
        curves.insert(
            (far[axis][0], far[axis][1]),
            net.strips[axis].iso(Axis::V, 1.)?,
        );
        stop_faces[axis] = b.plane_face(s, &[stops[axis], far[axis][0], far[axis][1]], &curves)?;
    }
    let mut incidence = BTreeMap::<usize, Vec<(usize, bool)>>::new();
    for (f, face) in b.m.faces.iter().enumerate() {
        for c in &b.m.loops[face.outer].coedges {
            incidence.entry(c.edge).or_default().push((f, c.reversed));
        }
    }
    check(
        incidence.len() == b.m.edges.len() && incidence.values().all(|v| v.len() == 2),
        "Corner boundary is not a two-use manifold",
    )?;
    let mut orientation = vec![None; b.m.faces.len()];
    for use_ in &source.shells[0].faces {
        orientation[use_.face] = Some(use_.reversed);
    }
    for _ in 0..b.m.faces.len() {
        for v in incidence.values() {
            let (a, ra) = v[0];
            let (z, rz) = v[1];
            let flip = ra == rz;
            match (orientation[a], orientation[z]) {
                (Some(x), Some(y)) => check(x ^ y == flip, "Contradictory shell orientation")?,
                (Some(x), None) => orientation[z] = Some(x ^ flip),
                (None, Some(y)) => orientation[a] = Some(y ^ flip),
                _ => {}
            }
        }
    }
    check(
        orientation.iter().all(Option::is_some),
        "Disconnected corner shell",
    )?;
    let smooth_edges = incidence
        .iter()
        .filter_map(|(&e, v)| {
            let f = [v[0].0, v[1].0];
            let cap = |x: usize| cap_faces.contains(&x);
            let strip = |x: usize| strip_faces.contains(&x);
            ((cap(f[0]) && cap(f[1]))
                || (cap(f[0]) && strip(f[1]))
                || (cap(f[1]) && strip(f[0]))
                || (strip(f[0]) && f[1] < 6)
                || (strip(f[1]) && f[0] < 6))
                .then_some(e)
        })
        .collect::<Vec<_>>();
    check(smooth_edges.len() == 15, "Wrong smooth-edge scope")?;
    b.m.shells = vec![Shell {
        closed: true,
        faces: orientation
            .into_iter()
            .enumerate()
            .map(|(face, r)| FaceUse {
                face,
                reversed: r.unwrap(),
            })
            .collect(),
    }];
    b.m.bodies = vec![Body {
        outer_shell: 0,
        inner_shells: vec![],
    }];
    b.m.inherit_topology_ids(&[source]);
    b.m.refresh_change_set(&[source]);
    let closure = crate::watertight::inspect_with_exact(&b.m, 1_000_000, 1_000_000)?;
    if closure.closure.status != crate::watertight::Closure::WithinTolerance {
        let mut failures = Vec::new();
        for u in &closure.closure.agreement.uses {
            if u.status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
                let p = &b.m.loops[u.wire].coedges[u.coedge].pcurve;
                let hull = (0..2)
                    .map(|k| {
                        [
                            p.control_points
                                .iter()
                                .map(|p| p[k])
                                .fold(f64::INFINITY, f64::min),
                            p.control_points
                                .iter()
                                .map(|p| p[k])
                                .fold(f64::NEG_INFINITY, f64::max),
                        ]
                    })
                    .collect::<Vec<_>>();
                failures.push(format!(
                    "face {}, coedge {}, {:?}, UV {:?}",
                    u.face, u.coedge, u.status, hull
                ));
            }
        }
        return Err(Error::new(
            "BREP_CORNER_PATCH_BODY",
            format!(
                "Corner closure {:?}, cells {}, uses {:?}",
                closure.closure.status, closure.closure.agreement.cells, failures
            ),
        ));
    }
    Ok(CornerPatchBody {
        model: b.m,
        cap_faces,
        strip_faces,
        stop_faces,
        smooth_edges,
    })
}

/// Connect the same corner construction at all eight cuboid vertices.
/// The edge strips have a constant profile and terminate on adjacent curved
/// corners. All saved edges are in the G2 verification scope.
pub fn propose_closed_cuboid_blend(source: &Model, radius: f64, handle: f64) -> Result<Model> {
    propose_closed_cuboid_blend_with_profiles(source, radius, [radius; 3], handle)
}

/// Blend an axis-aligned cuboid with independent control profiles for
/// its three edge directions. The middle Bernstein row carries the specified
/// profile; the first and last three rows retain the corner profile and its
/// G2 endpoint jets. The parameters are setbacks of polynomial profiles.
pub fn propose_closed_cuboid_blend_with_profiles(
    source: &Model,
    corner_setback: f64,
    profile_setbacks: [f64; 3],
    handle: f64,
) -> Result<Model> {
    closed_cuboid_blend(source, [corner_setback; 8], [[1.; 3]; 8], handle, Some((profile_setbacks, 4..=4)))
}

/// Specify measured setbacks at the parameter midpoint of each edge direction.
/// The first and last three Bernstein rows still carry the corner jets.
/// The requested setbacks are subject to the binary construction grid.
pub fn propose_closed_cuboid_blend_with_midpoint_setbacks(
    source: &Model,
    corner_setback: f64,
    midpoint_setbacks: [f64; 3],
    handle: f64,
) -> Result<Model> {
    // The three varying degree-eight Bernstein rows have combined weight
    // (56 + 70 + 56) / 256 at the midpoint.
    let control_weight = 182. / 256.;
    let controls = midpoint_setbacks.map(|midpoint| {
        corner_setback + (midpoint - corner_setback) / control_weight
    });
    check(
        controls.iter().all(|&value| value.is_finite() && value > 0. && value <= corner_setback),
        "Midpoint setbacks must preserve a positive interior profile within the corner setback",
    )?;
    closed_cuboid_blend(source, [corner_setback; 8], [[1.; 3]; 8], handle, Some((controls, 3..=5)))
}

/// Specify one setback per cuboid vertex. Bit 0 selects the maximum X
/// plane, bit 1 selects maximum Y and bit 2 selects maximum Z.
pub fn propose_closed_cuboid_blend_with_corner_setbacks(
    source: &Model,
    corner_setbacks: [f64; 8],
    handle: f64,
) -> Result<Model> {
    closed_cuboid_blend(source, corner_setbacks, [[1.; 3]; 8], handle, None)
}

/// Construct a cuboid blend with a distinct setback along each axis at every
/// corner. World setbacks are the vertex setback times each axis factor.
/// The axis factors are shared by the whole cuboid. This affine construction
/// changes the principal curvatures, which require qualification in world space.
pub fn propose_closed_cuboid_blend_with_axis_setbacks(
    source: &Model,
    corner_setbacks: [f64; 8],
    axis_factors: [f64; 3],
    handle: f64,
) -> Result<Model> {
    source.validate()?;
    let extent: [f64; 3] = std::array::from_fn(|axis| {
        source.vertices.iter().map(|v| v.point[axis]).fold(0., f64::max)
    });
    check(
        axis_factors.iter().all(|x| x.is_finite() && *x > 0.)
            && extent.iter().all(|x| x.is_finite() && *x > 0.)
            && source.0 == crate::cuboid([0.; 3], extent)?.0,
        "Axis setbacks require a canonical cuboid and positive finite factors",
    )?;
    let local_extent = std::array::from_fn(|axis| extent[axis] / axis_factors[axis]);
    check(
        (0..3).all(|axis| local_extent[axis] * axis_factors[axis] == extent[axis]),
        "Axis scaling must preserve the original cuboid extents",
    )?;
    let local_stock = crate::cuboid([0.; 3], local_extent)?;
    let local = propose_closed_cuboid_blend_with_corner_setbacks(
        &local_stock, corner_setbacks, handle,
    )?;
    let matrix = std::array::from_fn(|r| std::array::from_fn(|c| {
        if r != c { 0. } else if r == 3 { 1. } else { axis_factors[r] }
    }));
    let mut world = crate::transform::affine(&local, matrix)?;
    world.inherit_topology_ids(&[source]);
    world.refresh_change_set(&[source]);
    let closure = crate::watertight::inspect_with_exact(&world, 1_000_000, 1_000_000)?;
    check(closure.closure.status == crate::watertight::Closure::WithinTolerance,
        "Scaled blend has an unproven edge lift")?;
    Ok(world)
}

/// Specify the three directional setbacks independently at each vertex.
/// Vertex order uses bit 0 for maximum X, bit 1 for maximum Y and bit 2
/// for maximum Z. Each corner uses its own scaled polynomial profile.
pub fn propose_closed_cuboid_blend_with_vertex_axis_setbacks(
    source: &Model,
    setbacks: [[f64; 3]; 8],
    handle: f64,
) -> Result<Model> {
    closed_cuboid_blend(source, [1.; 8], setbacks, handle, None)
}

fn closed_cuboid_blend(
    source: &Model,
    corner_setbacks: [f64; 8],
    axis_factors: [[f64; 3]; 8],
    handle: f64,
    interior_profile: Option<([f64; 3], std::ops::RangeInclusive<usize>)>,
) -> Result<Model> {
    source.validate()?;
    let min: [f64; 3] = std::array::from_fn(|axis| {
        source.vertices.iter().map(|v| v.point[axis]).fold(f64::INFINITY, f64::min)
    });
    let max: [f64; 3] = std::array::from_fn(|axis| {
        source.vertices.iter().map(|v| v.point[axis]).fold(f64::NEG_INFINITY, f64::max)
    });
    let extent: [f64; 3] = std::array::from_fn(|axis| max[axis] - min[axis]);
    check(
        corner_setbacks.iter().zip(axis_factors).all(|(&r, factors)| {
            r.is_finite() && r > 0. && (0..3).all(|axis| {
                factors[axis].is_finite() && factors[axis] > 0.
                    && extent[axis] > 2. * r * factors[axis]
            })
        })
            && source.0 == crate::cuboid(min, max)?.0,
        "Closed blend requires an axis-aligned cuboid and nonoverlapping setbacks",
    )?;
    // Leave mantissa room for reflected cap poles at the far stock planes.
    let nets = corner_setbacks.into_iter().map(|radius| {
        let profile = interior_profile.as_ref().map_or([radius; 3], |(s, _)| *s);
        super::corner_patch_network::binary_corner_patch_network(
            radius, profile, 2. * radius, handle, 2f64.powi(24),
        )
    }).collect::<Result<Vec<_>>>()?;
    let place = |corner: usize, point: &[f64]| -> [f64; 3] {
        std::array::from_fn(|axis| {
            let coordinate = point[axis] * axis_factors[corner][axis];
            if corner & (1 << axis) == 0 {
                min[axis] + coordinate
            } else {
                max[axis] - coordinate
            }
        })
    };
    let place_surface = |corner, surface: &Surface| {
        let mut s = surface.clone();
        for p in s.control_points.iter_mut().flatten() {
            *p = place(corner, p).to_vec();
        }
        s
    };
    let mut builder = Build::empty(source.tolerance_mm);
    let mut nodes = [[usize::MAX; 7]; 8];
    let mut corners = Vec::new();
    let uv = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    for (corner, ids) in nodes.iter_mut().enumerate() {
        let net = &nets[corner];
        for (face, cap) in net.caps.iter().enumerate() {
            let surface = place_surface(corner, cap);
            let roles = net.cap_nodes[face];
            let mut points = Vec::new();
            for i in 0..4 {
                let pole = side(&surface, i)?.control_points[0].clone();
                points.push((roles[i], pole));
            }
            corners.push((corner, surface, roles));
            for (role, pole) in points {
                // Roles can recur on two or three charts of the same corner.
                if ids[role] == usize::MAX {
                    ids[role] = builder.node(pole.try_into().unwrap());
                }
            }
        }
    }
    for (corner, surface, roles) in corners {
        let segments = (0..4)
            .map(|i| {
                Ok((
                    nodes[corner][roles[i]],
                    nodes[corner][roles[(i + 1) % 4]],
                    side(&surface, i)?,
                    line(uv[i], uv[(i + 1) % 4])?,
                ))
            })
            .collect::<Result<_>>()?;
        builder.face(surface, segments)?;
    }
    for axis in 0..3 {
        let low = (axis + 2) % 3;
        let high = (axis + 1) % 3;
        for corner in (0..8).filter(|c| c & (1 << axis) == 0) {
            let end = corner | (1 << axis);
            let mut surface = nets[corner].strips[axis].clone();
            let end_surface = &nets[end].strips[axis];
            let radius = corner_setbacks[corner];
            let different_ends = radius != corner_setbacks[end]
                || axis_factors[corner] != axis_factors[end];
            let varying = different_ends || interior_profile.as_ref()
                .is_some_and(|(setback, _)| setback[axis] != radius);
            let degree = if varying { 8 } else { 1 };
            surface.degree_v = degree;
            surface.knots_v = vec![0.; degree + 1];
            surface.knots_v.extend(vec![1.; degree + 1]);
            for (row, end_row) in surface.control_points.iter_mut().zip(&end_surface.control_points) {
                let start = place(corner, &row[0]);
                let finish = place(end, &end_row[0]);
                check(start[axis] < finish[axis], "Quantised corner setbacks overlap")?;
                let profile = place(corner, &row[5]);
                *row = (0..=degree).map(|j| {
                    if j == degree { return finish.to_vec(); }
                    let mut point = if interior_profile.as_ref().is_some_and(|(_, rows)| rows.contains(&j)) {
                        profile
                    } else if different_ends && j >= 5 {
                        finish
                    } else if different_ends && j == 4 {
                        std::array::from_fn(|k| (start[k] + finish[k]) * 0.5)
                    } else {
                        start
                    };
                    point[axis] = start[axis] + (finish[axis] - start[axis]) * (j as f64 / degree as f64);
                    point.to_vec()
                }).collect();
            }
            surface.weights = vec![vec![1.; degree + 1]; surface.control_points.len()];
            let start_curve = surface.iso(Axis::V, 0.)?;
            let end_curve = surface.iso(Axis::V, 1.)?;
            let path = [
                (corner, low),
                (corner, 3 + axis),
                (corner, high),
                (end, high),
                (end, 3 + axis),
                (end, low),
            ];
            let uv = [[0., 0.], [0.5, 0.], [1., 0.], [1., 1.], [0.5, 1.], [0., 1.]];
            let curves = [
                start_curve.trim(0., 0.5)?,
                start_curve.trim(0.5, 1.)?,
                surface.iso(Axis::U, 1.)?,
                end_curve.trim(0.5, 1.)?.reverse()?,
                end_curve.trim(0., 0.5)?.reverse()?,
                surface.iso(Axis::U, 0.)?.reverse()?,
            ];
            let segments = curves
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let (a, v) = path[i];
                    let (b, w) = path[(i + 1) % 6];
                    Ok((nodes[a][v], nodes[b][w], c, line(uv[i], uv[(i + 1) % 6])?))
                })
                .collect::<Result<_>>()?;
            builder.face(surface, segments)?;
        }
    }
    let mut orientations = vec![None; builder.m.faces.len()];
    for face_use in &source.shells[0].faces {
        let face = &source.faces[face_use.face];
        let fixed = (0..3)
            .find(|&axis| {
                face.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[axis] == face.surface.control_points[0][0][axis])
            })
            .unwrap();
        let fixed_bit = usize::from(face.surface.control_points[0][0][fixed] == max[fixed]) << fixed;
        let along = (fixed + 1) % 3;
        let across = (fixed + 2) % 3;
        let path = [0, 1 << along, (1 << along) | (1 << across), 1 << across]
            .map(|c| nodes[c | fixed_bit][fixed]);
        let index = builder.plane_face(face.surface.clone(), &path, &BTreeMap::new())?;
        orientations.resize(builder.m.faces.len(), None);
        orientations[index] = Some(face_use.reversed);
    }
    let mut uses = vec![Vec::new(); builder.m.edges.len()];
    for (f, face) in builder.m.faces.iter().enumerate() {
        for c in &builder.m.loops[face.outer].coedges {
            uses[c.edge].push((f, c.reversed));
        }
    }
    for _ in 0..builder.m.faces.len() {
        for pair in &uses {
            let [(a, ra), (b, rb)] = pair.as_slice() else {
                return Err(Error::new(
                    "BREP_CORNER_PATCH_BODY",
                    "Closed blend edge needs two uses",
                ));
            };
            let flip = ra == rb;
            match (orientations[*a], orientations[*b]) {
                (Some(a), Some(b)) => {
                    check(a ^ b == flip, "Contradictory closed blend orientation")?
                }
                (Some(a), None) => orientations[*b] = Some(a ^ flip),
                (None, Some(b)) => orientations[*a] = Some(b ^ flip),
                _ => {}
            }
        }
    }
    check(
        orientations.iter().all(Option::is_some),
        "Disconnected closed blend",
    )?;
    builder.m.shells.push(Shell {
        closed: true,
        faces: orientations
            .into_iter()
            .enumerate()
            .map(|(face, orientation)| FaceUse {
                face,
                reversed: orientation.unwrap(),
            })
            .collect(),
    });
    builder.m.bodies.push(Body {
        outer_shell: 0,
        inner_shells: vec![],
    });
    builder.m.inherit_topology_ids(&[source]);
    builder.m.refresh_change_set(&[source]);
    builder.m.validate()?;
    let closure = crate::watertight::inspect_with_exact(&builder.m, 1_000_000, 1_000_000)?;
    check(
        closure.closure.status == crate::watertight::Closure::WithinTolerance,
        "Closed blend has an unproven edge lift",
    )?;
    Ok(builder.m)
}

/// Measurements and coverage for an admitted, closed cuboid blend.
#[derive(Debug)]
pub struct CuboidBlendQualification {
    pub seams: usize,
    pub faces: usize,
    pub face_pairs: usize,
    pub curvature_upper: f64,
}

/// Check the actual saved world geometry over the entire trimmed boundary.
/// The builder's control profiles and sample curvature do not grant admission.
pub fn qualify_closed_cuboid_blend(model: &Model) -> Result<CuboidBlendQualification> {
    use crate::{boundary_embedding, face_contacts, face_curvature};
    use crate::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_graph_work};

    model.validate()?;
    check(
        model.bodies.len() == 1 && model.shells.len() == 1 && model.shells[0].closed
            && model.faces.len() == 42 && model.edges.len() == 96,
        "Expected a closed cuboid blend with 42 faces and 96 seams",
    )?;
    let embedding = boundary_embedding::inspect_with_linear(
        model,
        1e-8,
        boundary_embedding::Limits {
            exact_work: 1_000_000,
            trim_pairs: 10_000,
            trim_cells: 100_000,
            trim_domain_cells: 1_000_000,
            spans: 1024,
            contacts: face_contacts::Limits {
                pairs: 1000,
                cells: 1_000_000,
                domain_cells: 1_000_000,
                cells_per_pair: 1000,
                domain_cells_per_pair: 10_000,
            },
        },
        100_000,
    )?;
    check(embedding.proven, "Cuboid blend boundary embedding remains unproven")?;

    let tolerances = Tolerances { position: model.tolerance_mm, normal: 1e-5, curvature: 1e-4 };
    for edge in 0..model.edges.len() {
        let seams = inspect_edges_with_graph_work(
            model, &[edge], tolerances, 1024, 1_000_000, 100_000_000,
        )?;
        if !seams.report.complete || !seams.report.within_tolerance {
            return Err(Error::new("BREP_CORNER_PATCH_BODY", &format!("Cuboid blend G2 unproven on edge {edge}")));
        }
    }

    let mut curvature_upper: f64 = 0.;
    for face in 0..model.faces.len() {
        let field = face_curvature::inspect(
            model,
            face,
            10.,
            1e-8,
            face_curvature::Limits { cells: 8000, domain_cells: 100_000, shape_cells: 12_000 },
            &[],
        )?;
        let Some(upper) = field.absolute_curvature_upper.filter(|&upper| upper <= 10.)
            .filter(|_| field.decision == face_curvature::Decision::Within) else {
            return Err(Error::new("BREP_CORNER_PATCH_BODY",
                &format!("Cuboid blend curvature limit unproven on face {face}: {}", field.reason)));
        };
        curvature_upper = curvature_upper.max(upper);
    }
    Ok(CuboidBlendQualification {
        seams: model.edges.len(),
        faces: model.faces.len(),
        face_pairs: embedding.intersections.pairs.total_pairs,
        curvature_upper,
    })
}
