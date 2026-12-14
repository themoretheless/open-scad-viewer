//! Transverse contacts of two finite circular walls. Numeric seeds propose
//! closed components. Admission additionally needs both side chart censuses,
//! separation of all cap disks, and certified lifts on the original patches.
use super::super::{
    completeness::{self, Quadric, projection},
    traced_lift::{Other, lift_pair},
};
use super::*;
use crate::intersection::pairs::{
    implicit_trace::{TracedLoop, trace_with_budget},
    trace_budget::TraceBudget,
};
use crate::intersections::{CanonicalCone, CanonicalCylinder, recognize_cone, recognize_cylinder};

type Point = [f64; 3];

enum Wall {
    Cylinder(CanonicalCylinder),
    Cone(CanonicalCone),
}

impl Wall {
    fn read(m: &Model) -> Result<Option<Self>> {
        if m.bodies.len() != 1 || m.shells.len() != 1 {
            return Ok(None);
        }
        if let Some(c) = recognize_cylinder(m)? {
            return Ok(Some(Self::Cylinder(c)));
        }
        Ok(recognize_cone(m)?.map(Self::Cone))
    }
    fn side(&self) -> Other<'_> {
        match self {
            Self::Cylinder(c) => Other::Cylinder(c),
            Self::Cone(c) => Other::Cone(c),
        }
    }
    fn quadric(&self) -> Quadric<'_> {
        match self {
            Self::Cylinder(c) => Quadric::Cylinder {
                center: c.center,
                frame: [c.frame[0], c.frame[1], c.axis],
                radius: c.radius,
            },
            Self::Cone(c) => Quadric::Cone {
                bottom: c.bottom,
                frame: [c.frame[0], c.frame[1], c.axis],
                r_bottom: c.r_bottom,
                slope: c.slope,
            },
        }
    }
    fn complete(
        &self,
        m: &Model,
        other: &Wall,
        curves: &[Vec<Curve>],
        limits: &mut TraceBudget,
    ) -> bool {
        let p = self.profile();
        let sides = match self {
            Self::Cylinder(c) => c.sides,
            Self::Cone(c) => c.sides,
        };
        completeness::certify_complete_on_side(
            p.origin,
            [p.frame[0], p.frame[1], p.axis],
            sides,
            (p.z[0], p.z[1] - p.z[0]),
            m,
            &other.quadric(),
            curves,
            limits,
        )
    }
    fn inside(&self, p: Point) -> Result<bool> {
        match self {
            Self::Cylinder(c) => inside_cylinder(c, p),
            Self::Cone(c) => inside_cone(c, p),
        }
    }
    fn profile(&self) -> Profile {
        match self {
            Self::Cylinder(c) => Profile {
                origin: c.center,
                frame: c.frame,
                axis: c.axis,
                z: [-c.half_height, c.half_height],
                radii: [c.radius; 2],
                caps: c.caps.map(Some),
                error: c.error,
            },
            Self::Cone(c) => Profile {
                origin: c.bottom,
                frame: c.frame,
                axis: c.axis,
                z: [0., c.height],
                radii: [c.r_bottom, c.r_top],
                caps: c.caps,
                error: c.error,
            },
        }
    }
}

struct Profile {
    origin: Point,
    frame: [Point; 2],
    axis: Point,
    z: [f64; 2],
    radii: [f64; 2],
    caps: [Option<usize>; 2],
    error: f64,
}

impl Profile {
    fn seed(&self, theta: f64, angle: f64) -> Point {
        let t = theta / std::f64::consts::PI;
        let z = self.z[0] * (1. - t) + self.z[1] * t;
        let r = self.radii[0] * (1. - t) + self.radii[1] * t;
        let (s, c) = angle.sin_cos();
        std::array::from_fn(|k| {
            self.origin[k] + self.axis[k] * z + r * (self.frame[0][k] * c + self.frame[1][k] * s)
        })
    }
    fn radius(&self) -> f64 {
        self.radii[0].max(self.radii[1])
    }

    // Project both complete control nets, not a sample of the rim. A
    // nonzero separating direction can be proposed in ordinary arithmetic.
    fn clear(&self, m: &Model, other: &Profile, n: &Model, margin: f64) -> Result<bool> {
        for i in 0..2 {
            let center = std::array::from_fn(|k| self.origin[k] + self.axis[k] * self.z[i]);
            let v = sub(center, other.origin);
            let along = dot(v, other.axis);
            let radial: Point = std::array::from_fn(|k| v[k] - along * other.axis[k]);
            let length = norm(radial);
            if length <= margin {
                return Ok(false);
            }
            let direction = radial.map(|x| x / length);
            let mut lo = f64::INFINITY;
            if let Some(face) = self.caps[i] {
                for q in m.faces[face].surface.control_points.iter().flatten() {
                    lo = lo.min(projection(q, other.origin, direction)?.lo);
                }
            } else {
                // Only a collapsed pole can have no planar cap.
                if self.radii[i] != 0. {
                    return Ok(false);
                }
                lo = (projection(&center, other.origin, direction)?.lo - self.error).next_down();
            }
            for q in n
                .faces
                .iter()
                .flat_map(|f| f.surface.control_points.iter().flatten())
            {
                if (projection(q, other.origin, direction)?.hi + margin).next_up() >= lo {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    fn contains(&self, loops: &[Vec<Curve>], margin: f64) -> Result<bool> {
        for p in loops.iter().flatten().flat_map(|c| &c.control_points) {
            let z = projection(p, self.origin, self.axis)?;
            if z.lo <= (self.z[0] + margin).next_up() || z.hi >= (self.z[1] - margin).next_down() {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

struct Section {
    walls: [Wall; 2],
    pieces: Vec<Vec<Curve>>,
    bounds: Vec<(f64, usize)>,
}

fn section(a: &Model, b: &Model, tolerance: f64, limits: &mut TraceBudget) -> Result<Section> {
    let (Some(first), Some(second)) = (Wall::read(a)?, Wall::read(b)?) else {
        return Err(refuse("Expected canonical cylinders or cones"));
    };
    let (x, y) = (first.profile(), second.profile());
    let size = x.radius() + y.radius() + x.z[1] - x.z[0] + y.z[1] - y.z[0]
        + norm(sub(x.origin, y.origin))
        + 1.;
    let margin = 4. * (x.error + y.error + tolerance + size * 128. * f64::EPSILON).max(MARGIN);
    if norm(cross(x.axis, y.axis)) * x.radius().min(y.radius()) <= margin {
        return Err(refuse(
            "Parallel or nearly parallel walls need analytic sections",
        ));
    }
    if !x.clear(a, &y, b, margin)? || !y.clear(b, &x, a, margin)? {
        limits.reason = UnresolvedReason::BoundaryCrossing;
        return Err(refuse("A planar cap or pole can enter the opposite solid"));
    }
    let carrier_error = (x.error + y.error).next_up();
    let trace_tolerance = (tolerance - carrier_error).next_down();
    if trace_tolerance <= 0. {
        return Err(refuse("Requested tolerance is below carrier uncertainty"));
    }
    let (p, q) = (first.side().implicit(), second.side().implicit());
    let loops = trace_with_budget(
        p.as_ref(),
        q.as_ref(),
        |u, v| x.seed(u, v),
        size,
        x.radius().min(y.radius()),
        trace_tolerance,
        limits,
    )?;
    let mut pieces = Vec::new();
    let mut bounds = Vec::new();
    for TracedLoop {
        pieces: curves,
        distance_bound,
        spans,
    } in loops
    {
        pieces.push(curves);
        let upper = (distance_bound + carrier_error).next_up();
        if upper > tolerance {
            return Err(refuse("Trace exceeds the requested carrier tolerance"));
        }
        bounds.push((upper, spans));
    }
    if !x.contains(&pieces, margin)? || !y.contains(&pieces, margin)? {
        limits.reason = UnresolvedReason::BoundaryCrossing;
        return Err(refuse(
            "A traced wall section leaves the open height interval",
        ));
    }
    if !first.complete(a, &second, &pieces, limits) || !second.complete(b, &first, &pieces, limits)
    {
        return Err(refuse(
            "A wall chart does not certify the traced component set",
        ));
    }
    Ok(Section {
        walls: [first, second],
        pieces,
        bounds,
    })
}

pub(crate) fn wall_boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    let s = section(a, b, TRACE_TOLERANCE, &mut TraceBudget::new(65536, 18))?;
    if s.pieces.is_empty() {
        return Err(refuse("No transverse wall network to assemble"));
    }
    let inside = |i: usize, p| s.walls[1 - i].inside(p);
    let model = pair_boolean(
        a,
        b,
        operation,
        s.walls[0].side(),
        s.walls[1].side(),
        TracedLoops {
            loops: &s.pieces,
            tolerance: 1e-6,
            inside: &inside,
        },
    )?;
    model.validate_continuous(100_000)?;
    Ok(model)
}

/// One certified closed side intersection and its UV pieces on both operands.
#[derive(Clone, Debug)]
pub struct WallSection {
    pub pieces: Vec<Curve>,
    pub distance_bound: f64,
    pub spans: usize,
    pub first_uv: Vec<(usize, Vec<Curve>)>,
    pub second_uv: Vec<(usize, Vec<Curve>)>,
    pub lift_deviation: f64,
}

#[cfg(feature = "codec")]
impl value_codec::Serialize for WallSection {
    fn to_value(&self) -> value_codec::Value {
        let encode = |uv: &[(usize, Vec<Curve>)]| {
            uv.iter()
                .map(|(patch, arcs)| value_codec::json!({"patch":patch,"arcs":arcs}))
                .collect::<Vec<_>>()
        };
        value_codec::json!({"kind":"traced","pieces":self.pieces,"distanceBound":self.distance_bound,
            "spans":self.spans,"complete":true,"firstUv":encode(&self.first_uv),"secondUv":encode(&self.second_uv),
            "liftDeviation":self.lift_deviation})
    }
}

/// Read-only query for the bounded transverse cell. Any unproved rim,
/// component, lift, tolerance or resource requirement remains unresolved.
pub fn intersect_revolution_walls(
    a: &Model,
    b: &Model,
    options: Options,
) -> Result<Report<WallSection>> {
    let options = options.validate()?;
    a.validate()?;
    b.validate()?;
    let mut report = Report::default();
    let domain = vec![0., 1., 0., 1., 0., 1., 0., 1.];
    if options.max_boxes < 8 || options.max_depth < 2 {
        report.unresolved(domain, UnresolvedReason::BudgetExceeded);
        return Ok(report);
    }
    let mut limits = TraceBudget::new(options.max_boxes, options.max_depth);
    let result = section(
        a,
        b,
        options.distance_tolerance.min(TRACE_TOLERANCE),
        &mut limits,
    );
    report.boxes_visited = options.max_boxes - limits.remaining;
    report.bernstein_excluded = limits.excluded;
    let s = match result {
        Ok(s) => s,
        Err(_) => {
            report.unresolved(domain, limits.reason);
            return Ok(report);
        }
    };
    for (pieces, (distance_bound, spans)) in s.pieces.into_iter().zip(s.bounds) {
        let Ok((first_uv, second_uv, lift_deviation)) =
            lift_pair(s.walls[0].side(), a, s.walls[1].side(), b, &pieces)
        else {
            report.components.clear();
            report.unresolved(domain, UnresolvedReason::BoundaryCrossing);
            return Ok(report);
        };
        report.components.push(WallSection {
            pieces,
            distance_bound,
            spans,
            first_uv,
            second_uv,
            lift_deviation,
        });
    }
    Ok(report)
}
