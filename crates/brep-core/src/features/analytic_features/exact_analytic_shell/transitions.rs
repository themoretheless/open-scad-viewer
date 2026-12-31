//! Shells with owned opening rims. The versioned analytic-shell/2 operation
//! retains its original finite admission matrix.
use super::*;
use crate::analytic::{AxialProfile, axial_skin};
use crate::imprint_pipeline::cavity;
use crate::intersections::sphere_sphere::recognize_any;
use crate::intersections::{recognize_cone, recognize_cylinder, recognize_torus};

/// Work on moving all walls of a body.
const WALL_WORK: usize = 50_000_000;

pub const MITER_SHELL_CAPABILITY: &str = "miter-shell/1";

/// A signed support offset. Selected cap planes stay at the original level.
/// For orthogonal bodies closed offsets are erosion or dilation by a cube,
/// giving sharp mitered corners even at concave notches. For bodies of
/// revolution the generatrix is displaced along its unit normal. The input
/// stays immutable until continuous validation and the solid audit succeed.
pub fn miter_shell(
    source: &Model,
    openings: &[usize],
    thickness: f64,
    direction: &str,
    max_cells: usize,
) -> Result<AuditedFeatureResult> {
    if !(1..=1_000_000).contains(&max_cells) {
        return Err(refuse(
            "BREP_RESOURCE_LIMIT",
            "Shell arrangement budget must be in 1..1000000",
        ));
    }
    let open = validate_shell_request(source, openings, thickness, direction)?;
    let inward = direction == "inward";
    let margin = source.tolerance_mm * 8.;
    if source.bodies.len() != 1
        || open.iter().any(|&id| id >= source.faces.len())
        || open.len() >= source.faces.len()
        || thickness <= margin
    {
        return Err(refuse(
            SHELL_REFUSED,
            "Select a solid, keep at least one face and use a resolvable thickness",
        ));
    }
    source.validate_continuous(max_cells)?;
    let d = if inward { -thickness } else { thickness };
    let (mut body, route) = if let Some(c) = recognize_cylinder(source)? {
        check_support(c.error, source)?;
        let axis = Meridian {
            r: [c.radius; 2],
            bore: None,
            h: 2. * c.half_height,
            origin: along_axis(c.center, c.axis, -c.half_height),
            axis: c.axis,
            frame: c.frame,
            caps: c.caps.map(Some),
        };
        (
            axis.shell(source, &open, d)?,
            "cylindrical_support_and_cap_rims",
        )
    } else if let Some(c) = recognize_cone(source)? {
        check_support(c.error, source)?;
        let axis = Meridian {
            r: [c.r_bottom, c.r_top],
            bore: None,
            h: c.height,
            origin: c.bottom,
            axis: c.axis,
            frame: c.frame,
            caps: c.caps,
        };
        (
            axis.shell(source, &open, d)?,
            "normal_conical_offset_and_cap_rims",
        )
    } else if let Some((ro, ri, h, origin, axis, frame)) = recognize_analytic_tube(source) {
        let mut caps = [None; 2];
        for (i, f) in source.faces.iter().enumerate() {
            if f.holes.len() != 1 {
                continue;
            }
            let p = &f.surface.control_points[0][0];
            let z = dot3(sub3([p[0], p[1], p[2]], origin), axis);
            let k = usize::from(z > h / 2.);
            if (z - h * k as f64).abs() > source.tolerance_mm || caps[k].replace(i).is_some() {
                return Err(refuse(SHELL_REFUSED, "Ambiguous tube end planes"));
            }
        }
        if caps.contains(&None) {
            return Err(refuse(SHELL_REFUSED, "Missing annular end plane"));
        }
        let meridian = Meridian {
            r: [ro; 2],
            bore: Some(ri),
            h,
            origin,
            axis,
            frame,
            caps,
        };
        (
            meridian.shell(source, &open, d)?,
            "annular_wall_with_owned_inner_and_outer_rims",
        )
    } else if let Some(s) = recognize_any(source)? {
        check_support(s.error, source)?;
        require_closed(&open)?;
        if s.radius + d <= margin {
            return Err(collapsed());
        }
        let offset = place_axial(
            &crate::sphere(s.radius + d)?,
            [[1., 0., 0.], [0., 1., 0.]],
            [0., 0., 1.],
            s.center,
        )?;
        (closed(source, &offset, inward)?, "concentric_sphere_shell")
    } else if let Some(s) = recognize_torus(source)? {
        check_support(s.error, source)?;
        require_closed(&open)?;
        let radius = s.minor + d;
        if radius <= margin || radius + margin >= s.major {
            return Err(collapsed());
        }
        let offset = place_axial(&crate::torus(s.major, radius)?, s.frame, s.axis, s.center)?;
        (
            closed(source, &offset, inward)?,
            "concentric_ring_torus_shell",
        )
    } else if orthogonal_segments(source) {
        let (r, _) =
            crate::operations::thick_grid::shell(source, &open, thickness, inward, max_cells)?;
        (r, "orthogonal_miter_verified_plane_arrangement")
    } else {
        let flat = |f: &crate::Face| f.surface.degree_u == 1 && f.surface.degree_v == 1;
        let convex = (source.faces.iter().all(flat)
            && crate::operations::convex_planes(source).is_ok())
        .then(|| {
            if inward {
                crate::operations::shell_planar(source, &open, thickness)
            } else {
                crate::operations::shell_planar_outward(source, &open, thickness)
            }
        });
        match convex {
            Some(Ok(r)) => (r, "convex_support_plane_miter"),
            Some(Err(e)) if e.code == "BREP_INVALID_SELECTION" => return Err(e),
            // The planes hold no cavity, unless this body is one of many small faces.
            Some(Err(_)) => (
                moved_walls(source, &open, d).map_err(|_| collapsed())?,
                "walls_moved_along_their_normals",
            ),
            None => (
                moved_walls(source, &open, d)?,
                "walls_moved_along_their_normals",
            ),
        }
    };
    if body.is_empty() {
        return Err(collapsed());
    }
    body.inherit_topology_ids(&[source]);
    body.validate_continuous(max_cells)?;
    let (lo, hi) = model_bounds(&body);
    let scale = (0..3).map(|i| hi[i] - lo[i]).fold(0., f64::max);
    certify_blend_result(
        body,
        MITER_SHELL_CAPABILITY,
        vec![
            route,
            "source_and_result_continuous_boundary_agreement",
            "mitered_wall_no_mesh_fallback",
        ],
        scale,
        "BREP_ANALYTIC_SHELL_AUDIT_REFUSED",
    )
}

/// The space between the body and the same body with all walls but the open ones moved
/// along their normals.
fn moved_walls(source: &Model, open: &[usize], d: f64) -> Result<Model> {
    if open.is_empty() && d < 0. && narrowest(source) <= -2. * d {
        return Err(collapsed());
    }
    match kept_walls(source, open, d) {
        Err(e) if e.code == SHELL_REFUSED => {
            if d < 0.
                && let Some(inner) = super::rounded::inside(source, open, -d)?
            {
                return if open.is_empty() {
                    closed(source, &inner, true)
                } else {
                    crate::boolean(source, &inner, "difference")
                };
            }
            let Some((sharp, open)) = without_small_rounds(source, open, d) else {
                return Err(e);
            };
            // A round no larger than the wall leaves a sharp edge on its other side.
            let Ok(moved) = shifted(&sharp, &open, d) else {
                return Err(e);
            };
            if !open.is_empty() {
                let [big, small] = if d < 0. {
                    [source, &moved]
                } else {
                    [&moved, source]
                };
                return crate::boolean(big, small, "difference");
            }
            closed(source, &moved, d < 0.)
        }
        other => other,
    }
}

fn shifted(source: &Model, open: &[usize], d: f64) -> Result<Model> {
    use crate::direct_edit::{FaceShift, shift_faces};
    let walls: Vec<usize> = (0..source.faces.len())
        .filter(|f| !open.contains(f))
        .collect();
    let budget = nurbs_core::foundation::guards::Budget::with_iterations(WALL_WORK)?;
    let moved = shift_faces(source, &walls, FaceShift::Normal(d), &budget).map_err(|e| {
        let message = format!("A wall of this thickness could not be built: {}", e.message);
        refuse(SHELL_REFUSED, &message)
    })?;
    if moved.moved_faces.iter().any(|f| open.contains(f)) {
        return Err(refuse(
            SHELL_REFUSED,
            "An open face joins its neighbour smoothly; open that one as well",
        ));
    }
    Ok(moved.model)
}

fn kept_walls(source: &Model, open: &[usize], d: f64) -> Result<Model> {
    let moved = shifted(source, open, d)?;
    let [big, small] = if d < 0. {
        [source, &moved]
    } else {
        [&moved, source]
    };
    if let Some(layer) = super::layer::between(source, big, small, open)?
        && layer.validate().is_ok()
    {
        return Ok(layer);
    }
    if open.is_empty() {
        return closed(source, &moved, d < 0.);
    }
    crate::boolean(big, small, "difference")
}

pub(super) fn flat_normal(face: &crate::Face) -> Option<([f64; 3], f64)> {
    let s = &face.surface;
    let net = &s.control_points;
    if [s.degree_u, s.degree_v] != [1, 1] || [net.len(), net[0].len()] != [2, 2] {
        return None;
    }
    let corner = |i: usize, j: usize| net[i][j].first_chunk::<3>().copied();
    let (o, u, v) = (corner(0, 0)?, corner(1, 0)?, corner(0, 1)?);
    let n = unit3(cross3(sub3(u, o), sub3(v, o)))?;
    Some((n, dot3(n, o)))
}

/// Upper bound of the size along the axes and across the flat faces.
fn narrowest(source: &Model) -> f64 {
    let points = || {
        (source.faces.iter())
            .flat_map(|f| f.surface.control_points.iter().flatten())
            .filter_map(|p| p.first_chunk::<3>().copied())
    };
    let flat = (source.faces.iter()).filter_map(|f| flat_normal(f).map(|(n, _)| n));
    let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    (axes.into_iter().chain(flat))
        .map(|n| {
            let [low, high] = points().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| {
                let x = dot3(p, n);
                [a.min(x), b.max(x)]
            });
            high - low
        })
        .fold(f64::INFINITY, f64::min)
}

/// The body with the rounded edges sharp again that a wall of this thickness makes
/// sharp on its other side, and the open faces in it.
fn without_small_rounds(source: &Model, open: &[usize], d: f64) -> Option<(Model, Vec<usize>)> {
    use crate::aag::Aag;
    use crate::aag_fillets::find_fillet_chains;
    use crate::direct_edit::defeature_fillet::{DefeatureFilletOptions, defeature_fillet_batch};
    let budget = nurbs_core::foundation::guards::Budget::with_iterations(WALL_WORK).ok()?;
    let mut aag = Aag::build(source, &budget).ok()?;
    aag.attach_face_attrs(source, &budget).ok()?;
    let mut chains = find_fillet_chains(source, &aag, &budget).ok()?;
    chains.retain(|chain| {
        let bulges = |&f: &usize| {
            let net = &source.faces[f].surface.control_points;
            let p = &net[net.len() / 2][net[0].len() / 2];
            let at = [(f, [p[0], p[1], p[2]])];
            crate::surface_values::surface_values(source, &at, [0., 0., 1.])
                .ok()
                .and_then(|v| v[0].curvatures)
                .is_some_and(|k| (k[0] + k[1]) * d < 0.)
        };
        chain.radius_max <= d.abs() * (1. + 1e-6)
            && chain.faces.iter().all(bulges)
            && !chain.faces.iter().any(|f| open.contains(f))
    });
    if chains.is_empty() {
        return None;
    }
    let options = DefeatureFilletOptions { atomic: true };
    let sharp = defeature_fillet_batch(source, &chains, options, &budget)
        .ok()?
        .model;
    // The other faces keep their order and their planes.
    let gone = |f: usize| {
        (chains.iter().flat_map(|c| &c.faces))
            .filter(|g| **g < f)
            .count()
    };
    let kept: Vec<usize> = open.iter().map(|&f| f - gone(f)).collect();
    let same = open.iter().zip(&kept).all(|(&f, &g)| {
        let site = |model: &Model, f: usize| model.faces.get(f).and_then(flat_normal);
        match (site(source, f), site(&sharp, g)) {
            (Some((n, x)), Some((m, y))) => {
                dot3(n, m) > 1. - 1e-9 && (x - y).abs() <= 8. * source.tolerance_mm
            }
            _ => false,
        }
    });
    same.then_some((sharp, kept))
}

fn check_support(error: f64, source: &Model) -> Result<()> {
    if !error.is_finite() || error > source.tolerance_mm {
        return Err(refuse(
            SHELL_REFUSED,
            "Analytic support deviation exceeds the input tolerance",
        ));
    }
    Ok(())
}

fn orthogonal_segments(model: &Model) -> bool {
    model.edges.iter().all(|e| {
        let [a, b] = e.vertices.map(|v| model.vertices[v].point);
        e.curve.degree == 1 && (0..3).filter(|&i| a[i] != b[i]).count() == 1
    })
}

fn collapsed() -> Error {
    refuse(
        SHELL_COLLAPSE_REFUSED,
        "Offset eliminates a wall, cavity, opening or positive radius",
    )
}
fn require_closed(open: &[usize]) -> Result<()> {
    if !open.is_empty() {
        return Err(refuse(
            SHELL_TRANSITION_REFUSED,
            "Only planar cap openings are admitted",
        ));
    }
    Ok(())
}

fn closed(source: &Model, offset: &Model, inward: bool) -> Result<Model> {
    let tol = source.tolerance_mm;
    if inward {
        cavity(source, offset, tol)
    } else {
        cavity(offset, source, tol)
    }
}

struct Meridian {
    r: [f64; 2],
    bore: Option<f64>,
    h: f64,
    origin: [f64; 3],
    axis: [f64; 3],
    frame: [[f64; 3]; 2],
    caps: [Option<usize>; 2],
}
impl Meridian {
    fn displaced(&self, d: f64, open: [bool; 2], margin: f64) -> Result<AxialProfile> {
        let slope = (self.r[1] - self.r[0]) / self.h;
        let radial = d * slope.hypot(1.);
        let mut result = AxialProfile {
            r: self.r,
            z: [0., self.h],
            bore: self.bore.map(|r| r - d),
        };
        let inner = result.bore.unwrap_or(0.);
        if result.bore.is_some() && inner <= margin {
            return Err(collapsed());
        }
        for i in 0..2 {
            if self.r[i] == 0. {
                // Intersect the displaced generator with the rotation axis.
                // A true apex has no end plane and cannot be selected as a rim.
                if slope == 0. || open[i] {
                    return Err(collapsed());
                }
                result.z[i] -= radial / slope;
            } else {
                let shift = if open[i] {
                    0.
                } else if i == 0 {
                    -d
                } else {
                    d
                };
                result.z[i] += shift;
                result.r[i] = slope.mul_add(shift, self.r[i] + radial);
                if result.r[i] <= inner + margin || !result.r[i].is_finite() || result.r[i] > 1e6 {
                    return Err(collapsed());
                }
            }
            if !result.z[i].is_finite() || result.z[i].abs() > 1e6 {
                return Err(collapsed());
            }
        }
        if result.z[1] - result.z[0] <= margin {
            return Err(collapsed());
        }
        Ok(result)
    }

    fn shell(&self, source: &Model, selected: &[usize], d: f64) -> Result<Model> {
        if selected.iter().any(|&id| !self.caps.contains(&Some(id))) {
            return Err(refuse(
                SHELL_TRANSITION_REFUSED,
                "Only planar end caps may be opened",
            ));
        }
        let open = self.caps.map(|f| f.is_some_and(|i| selected.contains(&i)));
        let base = AxialProfile {
            r: self.r,
            z: [0., self.h],
            bore: self.bore,
        };
        let offset = self.displaced(d, open, 8. * source.tolerance_mm)?;
        if open == [false, false] {
            let h = offset.z[1] - offset.z[0];
            let local = if let Some(inner) = offset.bore {
                tube(offset.r[0], inner, h)?
            } else {
                crate::frustum(offset.r[0], offset.r[1], h)?
            };
            let placed = place_axial(
                &local,
                self.frame,
                self.axis,
                along_axis(self.origin, self.axis, offset.z[0]),
            )?;
            closed(source, &placed, d < 0.)
        } else {
            let (outside, inside) = if d < 0. {
                (base, offset)
            } else {
                (offset, base)
            };
            let local = axial_skin(outside, inside, open)?;
            place_axial(&local, self.frame, self.axis, self.origin)
        }
    }
}
