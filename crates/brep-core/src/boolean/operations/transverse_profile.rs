//! Closed intersection of a capped vertical extrusion and an orthogonal
//! extrusion with symmetric, strictly monotone rational quadrant profiles.
use crate::{Error, Model, Result, Surface, closed_solid};
use brep_topology::{Body, Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use nurbs_core::ss_intersection as ss;


pub type ProfileBoundary = brep_topology::Model<&'static str, Surface, usize, [[f64; 2]; 3]>;
fn unproved(s: &str) -> Error {
    Error::new("BREP_TRANSVERSE_PROFILE_UNPROVED", s)
}

struct Profile {
    wall: usize,
    cap: usize,
    radius: f64,
    weight: f64,
    ends: [f64; 2],
}

fn profile(m: &Model, vertical: bool) -> Result<Option<Profile>> {
    if m.faces.len() != 3
        || m.bodies.len() != 1
        || m.shells.len() != 1
        || m.faces.iter().any(|f| !f.holes.is_empty())
    {
        return Ok(None);
    }
    let Some(wall) = m.faces.iter().position(|f| f.surface.periodic_u) else {
        return Ok(None);
    };
    let s = &m.faces[wall].surface;
    if s.degree_u != 2
        || s.degree_v != 1
        || s.periodic_v
        || s.knots_u != [-1., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 5., 5.]
        || s.knots_v != [0., 0., 1., 1.]
        || s.control_points.len() != 10
        || s.control_points.iter().any(|r| r.len() != 2)
    {
        return Ok(None);
    }
    let axis = if vertical { 2 } else { 0 };
    let transverse = 2 - axis;
    let direction = if vertical { 1. } else { -1. };
    let radius = s.control_points[0][0][transverse] * direction;
    let ends = [s.control_points[0][0][axis], s.control_points[0][1][axis]];
    let weight = s.weights[1][0];
    if radius <= 0. || ends[0] >= ends[1] || weight <= 0. {
        return Ok(None);
    }
    let quadrants = [
        (1., 0.),
        (1., 1.),
        (0., 1.),
        (-1., 1.),
        (-1., 0.),
        (-1., -1.),
        (0., -1.),
        (1., -1.),
    ];
    for (i, row) in s.control_points.iter().enumerate() {
        let (x, y) = quadrants[i % 8];
        for (j, p) in row.iter().enumerate() {
            if p[axis] != ends[j]
                || p[transverse] != direction * x * radius
                || p[1] != y * radius
                || s.weights[i][j] != if i % 2 == 0 { 1. } else { weight }
            {
                return Ok(None);
            }
        }
    }
    if crate::face_domain::FaceDomain::new(m, wall, 1e-8)?.literal_rectangle()
        != Some([[0., 4.], [0., 1.]])
    {
        return Ok(None);
    }
    let cap_at = |h| {
        m.faces.iter().position(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[axis] == h)
        })
    };
    let (Some(cap), Some(_)) = (cap_at(ends[0]), cap_at(ends[1])) else {
        return Ok(None);
    };
    if closed_solid::qualify(m.clone(), closed_solid::enclosed_boolean_policy())?
        .into_solid()
        .is_none()
    {
        return Ok(None);
    }
    Ok(Some(Profile {
        wall,
        cap,
        radius,
        weight,
        ends,
    }))
}

fn q(x: f64) -> Q {
    Q::from_float(x).expect("finite validated profile coordinate")
}

// For the positive quadrant, (X,Y) = r (u²+2wut,t²+2wut)/D.
// Positive rational Bernstein weights and the ordered poles give strictly
// decreasing X and strictly increasing Y. Reflection gives the other shores.
fn extent(radius: &Q, weight: &Q, y: &Q) -> [Q; 2] {
    extent_with_precision::<32>(radius, weight, y)
}

fn extent_with_precision<const BITS: u32>(radius: &Q, weight: &Q, y: &Q) -> [Q; 2] {
    if y >= radius {
        return [Q::zero(), Q::zero()];
    }
    let evaluate = |i: u64| {
        let t = Q::from_integer(i.into());
        let u = Q::from_integer(((1u64 << BITS) - i).into());
        let mid = weight * &u * &t * Q::from_integer(2.into());
        let a = &u * &u;
        let b = &t * &t;
        let d = &a + &b + &mid;
        ((a + &mid) * radius, (b + mid) * radius, d)
    };
    let (mut lo, mut hi) = (0, 1u64 << BITS);
    while hi - lo > 1 {
        let m = (lo + hi) / 2;
        let (_, v, d) = evaluate(m);
        if v <= y * d {
            lo = m;
        } else {
            hi = m;
        }
    }
    [hi, lo].map(|i| {
        let (x, _, d) = evaluate(i);
        x / d
    })
}

fn measure(a: &Profile, b: &Profile, tolerance: f64) -> Result<[f64; 2]> {
    let (ra, rb, wa, wb, cap) = (
        q(a.radius),
        q(b.radius),
        q(a.weight),
        q(b.weight),
        q(a.ends[0]),
    );
    // At fixed |y| the intersection is one rectangle. Its area decreases
    // monotonically to zero. Endpoint sums therefore enclose the integral.
    let area = |y: &Q| {
        let x = extent(&ra, &wa, y);
        let z = extent(&rb, &wb, y);
        std::array::from_fn::<_, 2, _>(|i| &x[i] * (&z[i] - &cap).max(Q::zero()))
    };
    integrate_nested_sections(&rb,4,tolerance,area)
}

fn integrate_nested_sections(limit:&Q,symmetry:u8,tolerance:f64,area:impl Fn(&Q)->[Q;2])->Result<[f64;2]> {
    let mut samples = vec![area(&Q::zero()), area(limit)];
    for _ in 0..16 {
        let n = samples.len() - 1;
        let step = limit / Q::from_integer(n.into());
        let scale = &step * Q::from_integer(symmetry.into());
        // Outward conversion before summation avoids rational denominator
        // growth across unrelated algebraic-profile samples.
        let mut bounds = [0.0_f64; 2];
        for pair in samples.windows(2) {
            let l = (&scale * &pair[1][0])
                .to_f64()
                .ok_or_else(|| unproved("Volume underflow or overflow"))?;
            let h = (&scale * &pair[0][1])
                .to_f64()
                .ok_or_else(|| unproved("Volume underflow or overflow"))?;
            bounds = [
                (bounds[0] + l.next_down()).next_down(),
                (bounds[1] + h.next_up()).next_up(),
            ];
        }
        if bounds[0] > 0. && (bounds[1] - bounds[0]).next_up() <= tolerance {
            return Ok(bounds);
        }
        let mut refined = Vec::with_capacity(2 * n + 1);
        for (i, s) in samples.into_iter().enumerate() {
            refined.push(s);
            if i < n {
                refined.push(area(&(&step * Q::new((2 * i + 1).into(), 2.into()))));
            }
        }
        samples = refined;
    }
    Err(unproved(
        "Volume tolerance exceeds the profile integration budget",
    ))
}

/// A closed, source-bound boundary with interval evaluation of its implicit
/// edges. The interval width comes from inverse Bernstein profile evaluation.
pub struct TransverseProfileSolid {
    sources: [Model;2],
    topology: ProfileBoundary,
    vertical: Profile,
    transverse: Profile,
    volume: [f64; 2],
}

impl TransverseProfileSolid {
    pub fn topology(&self) -> &ProfileBoundary {
        &self.topology
    }
    pub fn volume_bounds(&self) -> [f64; 2] {
        self.volume
    }

    /// World coordinates in the stored edge direction, at normalized clock t.
    pub fn edge_point_bounds(&self, edge: usize, t: f64) -> Result<[[f64; 2]; 3]> {
        if !(0.0..=1.0).contains(&t) || edge >= self.topology.edges.len() {
            return Err(unproved("Invalid implicit edge parameter"));
        }
        let (a, b) = (&self.vertical, &self.transverse);
        let (ra, rb, wa, wb, cap) = (
            q(a.radius),
            q(b.radius),
            q(a.weight),
            q(b.weight),
            q(a.ends[0]),
        );
        let ymax = extent(&rb, &wb, &cap);
        let scale = |bounds: [Q; 2], factor: &Q| {
            let mut out = bounds.map(|v| v * factor);
            out.sort();
            out
        };
        let height = |r: &Q, w: &Q, abs_y: &[Q; 2]| {
            [
                extent(r, w, &abs_y[1])[0].clone(),
                extent(r, w, &abs_y[0])[1].clone(),
            ]
        };
        let mut clock = q(t) * q(2.) - q(1.);
        if matches!(edge, 2 | 3 | 5) {
            clock = -clock;
        }
        let constant_z = [cap.clone(), cap];
        let (x, y, z) = if edge == 0 || edge == 2 {
            let x = scale(height(&ra, &wa, &ymax), &clock);
            (
                x,
                scale(ymax, &q(if edge == 0 { -1. } else { 1. })),
                constant_z,
            )
        } else {
            let y = scale(ymax, &clock);
            let magnitude = if clock < Q::zero() {
                scale(y.clone(), &q(-1.))
            } else {
                y.clone()
            };
            let x = scale(
                height(&ra, &wa, &magnitude),
                &q(if edge == 1 || edge == 4 { 1. } else { -1. }),
            );
            let z = if edge >= 4 {
                height(&rb, &wb, &magnitude)
            } else {
                constant_z
            };
            (x, y, z)
        };
        let mut out = [[0.; 2]; 3];
        for (bounds, result) in [x, y, z].into_iter().zip(&mut out) {
            for (j, end) in bounds.iter().enumerate() {
                let v = end
                    .to_f64()
                    .ok_or_else(|| unproved("Implicit edge coordinate overflow"))?;
                result[j] = if j == 0 { v.next_down() } else { v.next_up() };
            }
        }
        Ok(out)
    }
}

type ProfilePorts=[[[f64;2];3];4];
fn traced_profile_ports(wall:&Surface,roof:&Surface)->Result<Option<ProfilePorts>> {
    let sources = ss::FiberSources::new(wall, roof)?;
    let discovery = ss::discover_quotient_fiber_surfaces(
        &sources,
        ss::QuotientDiscoveryLimits {
            seed_steps: 32,
            max_repairs: 32,
            coverage: ss::CoverageLimits {
                max_depth: 48,
                max_cells: 8192,
                max_rectangles: 100_000,
            },
            ..Default::default()
        },
    )?;
    let Some(owner) = discovery.coverage() else {
        return Ok(None);
    };
    let groups = owner.joined_chart_groups(8)?;
    if groups.len() != 2 {
        return Ok(None);
    }
    let Some(ports) = owner.isolate_slice(ss::FiberAxis::FirstV, 0., Default::default())? else {
        return Ok(None);
    };
    if ports.len() != 4 {
        return Ok(None);
    }
    let mut vertices = [None; 4];
    let mut sides = [None; 2];
    for port in ports {
        let curve = std::sync::Arc::new(ss::OriginalSsRootCurve::from_quotient(port));
        let point = ss::OriginalSsRootPoint::new(curve, 0.)?.enclose(Default::default())?;
        let d = point.world;
        if d[..2].iter().any(|r| r[0] <= 0. && r[1] >= 0.) {
            return Ok(None);
        }
        let (positive_x, positive_y) = (d[0][0] > 0., d[1][0] > 0.);
        let index = match (positive_x, positive_y) {
            (false, false) => 0,
            (true, false) => 1,
            (true, true) => 2,
            (false, true) => 3,
        };
        if vertices[index].replace(d).is_some() {
            return Ok(None);
        }
        let mut matched = None;
        for (g, ids) in groups.iter().enumerate() {
            for &i in ids {
                if owner.fibers()[i].contains_original_box(point.uv)? {
                    if matched.replace(g).is_some() {
                        return Ok(None);
                    }
                    break;
                }
            }
        }
        let Some(group) = matched else {
            return Ok(None);
        };
        if sides[group]
            .replace(positive_x)
            .is_some_and(|s| s != positive_x)
        {
            return Ok(None);
        }
    }
    if sides[0] == sides[1] || sides.contains(&None) {
        return Ok(None);
    }
    Ok(Some(vertices.map(|v|v.expect("four distinct profile ports"))))
}
fn monotone_profile_ports(pa:&Profile,pb:&Profile)->Result<Option<ProfilePorts>> {
    // With positive rational weights both coordinates of one quadrant are
    // strictly monotone in opposite directions. Reflecting the unique roof
    // point at z=cap gives precisely two y ports. For each, the vertical
    // quadrant has one x root on either side (ra>rb). The two positive and
    // negative x walls cannot meet anywhere in this y range.
    let ymax=extent(&q(pb.radius),&q(pb.weight),&q(pa.ends[0]));
    let xmax=[extent(&q(pa.radius),&q(pa.weight),&ymax[1])[0].clone(),
              extent(&q(pa.radius),&q(pa.weight),&ymax[0])[1].clone()];
    if xmax[0]<=Q::zero() || ymax[0]<=Q::zero() {return Ok(None)}
    let outward=|bounds:[Q;2]|->Result<[f64;2]> {
        Ok([bounds[0].to_f64().ok_or_else(||unproved("Profile port overflow"))?.next_down(),
            bounds[1].to_f64().ok_or_else(||unproved("Profile port overflow"))?.next_up()])
    };
    let x=outward(xmax)?;let y=outward(ymax)?;
    let neg=|p:[f64;2]|[-p[1],-p[0]];
    let z=[pa.ends[0];2];
    Ok(Some([[neg(x),neg(y),z],[x,neg(y),z],[x,y,z],[neg(x),y,z]]))
}

/// Four oriented boundary patches. The upper trim arcs are original
/// surface intersections selected by x sign, ending on the lower cap.
/// Each pcurve indexes its world edge projected to its incident carrier.
pub fn intersect_capped_transverse_profiles(
    a: &Model,
    b: &Model,
    tolerance: f64,
) -> Result<Option<TransverseProfileSolid>> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid volume tolerance"));
    }
    a.validate()?;
    b.validate()?;
    let (Some(pa), Some(pb)) = (profile(a, true)?, profile(b, false)?) else {
        return Ok(None);
    };
    if !(pa.radius > pb.radius
        && 0. < pa.ends[0]
        && pa.ends[0] < pb.radius
        && pa.ends[1] > pb.radius
        && pb.ends[0] < -pa.radius
        && pb.ends[1] > pa.radius)
    {
        return Ok(None);
    }
    let (wall, roof, base) = (
        &a.faces[pa.wall].surface,
        &b.faces[pb.wall].surface,
        &a.faces[pa.cap].surface,
    );
    let vertices=match traced_profile_ports(wall,roof)? {
        Some(ports)=>ports,
        None=>match monotone_profile_ports(&pa,&pb)? {Some(ports)=>ports,None=>return Ok(None)},
    };
    // For every |y| below the roof/cap crossing the wall width is positive
    // (ra > rb), the roof is a single upper graph, and the cap is flat.
    // At each extreme y the rectangle collapses in z onto one shared line.
    let edges = [
        ([0, 1], "roof-cap:-y"),
        ([1, 2], "wall-cap:+x"),
        ([2, 3], "roof-cap:+y"),
        ([3, 0], "wall-cap:-x"),
        ([1, 2], "wall-roof:+x"),
        ([3, 0], "wall-roof:-x"),
    ];
    let wires: [&[(usize, bool)]; 4] = [
        &[(0, false), (1, false), (2, false), (3, false)],
        &[(0, false), (4, false), (2, false), (5, false)],
        &[(1, false), (4, true)],
        &[(3, false), (5, true)],
    ];
    let cap_reversed = a.shells[0]
        .faces
        .iter()
        .find(|u| u.face == pa.cap)
        .ok_or_else(|| unproved("Missing cap use"))?
        .reversed;
    let mut topology = ProfileBoundary {
        vertices: vertices
            .into_iter()
            .map(|point| Vertex { point })
            .collect(),
        edges: edges
            .map(|(vertices, curve)| Edge {
                vertices,
                curve,
                degenerate: false,
            })
            .into(),
        loops: wires
            .map(|w| Loop {
                coedges: w.iter().map(|&(e, r)| Coedge::new(e, r, e)).collect(),
            })
            .into(),
        faces: [base, roof, wall, wall]
            .into_iter()
            .enumerate()
            .map(|(outer, s)| Face {
                outer,
                holes: vec![],
                surface: s.clone(),
            })
            .collect(),
        shells: vec![Shell {
            closed: true,
            faces: (0..4)
                .map(|face| FaceUse {
                    face,
                    reversed: face == 0 && cap_reversed,
                })
                .collect(),
        }],
        bodies: vec![Body {
            outer_shell: 0,
            inner_shells: vec![],
        }],
        tolerance_mm: a.tolerance_mm.max(b.tolerance_mm),
    };
    if !cap_reversed {
        topology.loops[0].coedges.reverse();
        for c in &mut topology.loops[0].coedges {
            c.reversed = !c.reversed;
        }
    }
    topology.validate_topology_with_vertices(|_| Ok(()))?;
    let volume = measure(&pa, &pb, tolerance)?;
    Ok(Some(TransverseProfileSolid {
        sources: [a.clone(),b.clone()],
        topology,
        vertical: pa,
        transverse: pb,
        volume,
    }))
}

mod material;
pub use material::{ProfileMaterial, ProfileMaterialBody};
mod half_cut;
mod half_cut_volume;
mod inclined_section;
mod crossed;

mod placement;
pub use placement::PlacedTransverseProfile;

mod independent;
pub use independent::{IndependentAxialSplit,IndependentDeepPocket,IndependentSidePocket,IndependentProfileIntersection,profile_box_section_loop,SectionCarrier,SectionCorner,independent_box_intersection_volume,independent_profile_intersection_volume,intersect_independent_profiles};

mod independent_ports;
mod tangent_box;
pub use tangent_box::{box_section_uv_bounds,box_section_edge_bounds,symmetric_box_sections,replay_separated_box_sections,union_box_sections,canonical_box_volume,subtract_box_section_probe,intersect_box_section_probe};
mod lateral_section;
pub use independent_ports::{IndependentCapContact,EndCutSlab,clip_end_cut_intervals,rebuild_end_cut_intervals,clip_end_cut_slab,intersect_end_cut_pocket,end_cut_source_volume,profile_end_cut_topology,profile_end_cut_region,profile_end_cut_difference,profile_end_cut_intersection,intersect_profile_end_cut,profile_box_wall_segments,profile_box_side_ports,profile_cap_trim_point,profile_cavity_boolean,contained_profile_boolean,independent_profile_cap_contacts,independent_profile_cap_ports};

pub(crate) use independent_ports::certify_profile_containment;
