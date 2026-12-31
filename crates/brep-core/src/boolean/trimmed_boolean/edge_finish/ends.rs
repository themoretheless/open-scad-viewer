//! How far the body between an edge and its new face goes at an end of the edge.
use super::super::patches::piercings;
use super::*;

/// The face that ends a run.
pub(super) struct End {
    pub(super) face: usize,
    pub(super) normal: V3,
    /// Slope of its normal along the way out of the run.
    pub(super) turn: f64,
    pub(super) flat: bool,
}

/// Lengths along a line, angles along an arc.
#[derive(Default)]
pub(super) struct Reach {
    /// How far the tool goes past the end of the edge.
    pub(super) beyond: f64,
    /// How far past the end of the edge the lines of contact end.
    pub(super) contacts: Uv,
    pub(super) faces: Vec<usize>,
    /// What cuts the tool off.
    pub(super) limits: Vec<Limit>,
    /// Where on the way out the first point of the tool reaches the end face.
    pub(super) first: f64,
}

/// What keeps the tool on the side of its run.
#[derive(Clone, Copy)]
pub(super) enum Limit {
    /// Point of a plane and its normal towards the run.
    Plane(V3, V3),
    /// A round figure with the run inside or outside of it.
    Round(AnalyticPrimitive, bool),
}

/// Steps of the search for the end face, and how many sizes away it may be.
const STEPS: usize = 192;
const FAR: f64 = 24.;
/// Smallest slope of an end face.
pub(super) const SLOPE: f64 = 0.05;

/// Signed distance to a figure; the sign has no meaning yet.
fn away(figure: &AnalyticPrimitive, p: V3) -> f64 {
    let split = |o: V3, axis: V3| {
        let v = sub(p, o);
        let z = dot(v, axis);
        (norm(sub(v, scale(axis, z))), z)
    };
    match *figure {
        AnalyticPrimitive::Plane { normal, offset } => dot(normal, p) + offset,
        AnalyticPrimitive::Sphere { center, radius } => dist(p, center) - radius,
        AnalyticPrimitive::Cylinder {
            point,
            axis,
            radius,
        } => split(point, axis).0 - radius,
        AnalyticPrimitive::Cone {
            apex,
            axis,
            half_angle,
        } => {
            let (r, z) = split(apex, axis);
            let (s, c) = half_angle.sin_cos();
            r * c - z * s
        }
        AnalyticPrimitive::Torus {
            center,
            axis,
            major_radius,
            minor_radius,
        } => {
            let (r, z) = split(center, axis);
            (r - major_radius).hypot(z) - minor_radius
        }
    }
}

impl Tool<'_> {
    /// The way out of a run at its start or its end.
    pub(super) fn ahead(run: &Run, k: usize) -> V3 {
        let s = if k == 0 { 0. } else { run.extent };
        let on = if run.frame.turned {
            let out = sub(Self::over(run, [1., 0.], s), run.frame.origin);
            cross(run.frame.axis, out)
        } else {
            run.frame.axis
        };
        // The height over the frame does not turn with the arc.
        let on = unit(sub(on, scale(run.frame.axis, dot(on, run.frame.axis))))
            .filter(|_| run.frame.turned)
            .unwrap_or(on);
        scale(on, if k == 0 { -1. } else { 1. })
    }

    /// The faces that end a run: one, or all planes of a tip or a pit.
    pub(super) fn ends(&self, run: &Run, k: usize) -> Result<Vec<End>> {
        let ending = self.ending(run, run.tips[k])?;
        if ending.is_empty() {
            return Err(refused("The edge fades out where its faces become smooth"));
        }
        let ends = (ending.into_iter())
            .map(|(face, normal)| {
                let turn = dot(normal, Self::ahead(run, k));
                if turn.abs() < SLOPE {
                    return Err(refused("The edge ends at too flat an angle"));
                }
                let flat = self.site(face)?.carrier.is_plane();
                Ok(End {
                    face,
                    normal,
                    turn,
                    flat,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if ends.len() > 1 && !self.tip(run, run.tips[k], &ends)? {
            return Err(refused(
                "More than three faces meet at an end of the edge; leave the edge out",
            ));
        }
        Ok(ends)
    }

    pub(super) fn end(&self, run: &Run, k: usize) -> Result<End> {
        (self.ends(run, k)?.pop()).ok_or_else(|| refused("The edge has no end"))
    }

    /// Whether only planes meet at a vertex, and only outer or only inner edges.
    fn tip(&self, run: &Run, vertex: usize, ends: &[End]) -> Result<bool> {
        let inner = run.corner.inner;
        if run.frame.turned || ends.iter().any(|e| !e.flat || (e.turn < 0.) != inner) {
            return Ok(false);
        }
        for (e, record) in self.model.edges.iter().enumerate() {
            if !record.degenerate
                && record.vertices.contains(&vertex)
                && stages::is_inner(self.model, e)?.is_some_and(|x| x != inner)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Where the tool has to end, from points of its section.
    pub(super) fn reach(
        &self,
        run: &Run,
        k: usize,
        (cut, wire): (&Cut, &[Curve]),
        guard: &mut BudgetGuard,
    ) -> Result<Reach> {
        let ends = self.ends(run, k)?;
        let end = &ends[0];
        // An arc bends away from the plane of its end, a line does not.
        if ends.len() == 1 && end.flat && end.turn.abs() > 1. - 1e-12 {
            return Ok(Reach {
                faces: vec![end.face],
                ..Reach::default()
            });
        }
        let wall = (end.turn < 0.) != run.corner.inner;
        let per = run.per(cut);
        let size = run.corner.size(cut);
        let v = self.model.vertices[run.tips[k]].point;
        let figure = figure(self.model, self.site(end.face)?, end.face).ok();
        if wall && figure.is_none() {
            return Err(refused("The edge ends at a wall of a free shape"));
        }
        // Over the first of several planes that end the run.
        let bare = |p: V3| -> Result<f64> {
            if ends.len() > 1 {
                let over = |e: &End| dot(sub(p, v), e.normal) * e.turn.signum();
                return Ok(ends.iter().map(over).fold(f64::NEG_INFINITY, f64::max));
            }
            if let Some(f) = &figure {
                return Ok(away(f, p));
            }
            let site = self.site(end.face)?;
            let [uv, _] = site.carrier.foot(p, [0.; 3], site.near(p)?)?;
            Ok(dot(sub(p, site.carrier.point(uv)?), site.outward(uv)?))
        };
        // Negative on the side of the run.
        let sign = if ends.len() > 1 {
            1.
        } else {
            let probe = bare(add(v, scale(end.normal, 0.01 * size)))?;
            probe.signum() * end.turn.signum()
        };
        let (from, way) = if k == 0 { (0., -1.) } else { (run.extent, 1.) };
        let past = |at: Uv, t: f64| Self::over(run, at, from + way * t);
        let step = (FAR * size * per).min(1.5 * if run.frame.turned { 1. } else { f64::INFINITY })
            / STEPS as f64;
        let meets = |at: Uv| -> Result<f64> {
            let height = |t: f64| Ok::<_, Error>(sign * bare(past(at, t))?);
            let on = height(0.)?;
            if on.abs() <= 1e-3 * self.near {
                return Ok(0.);
            }
            let forth = if on < 0. { 1. } else { -1. };
            for i in 1..=STEPS {
                let (mut a, mut b) = ((i - 1) as f64 * step * forth, i as f64 * step * forth);
                if (height(b)? < 0.) == (on < 0.) {
                    continue;
                }
                for _ in 0..60 {
                    let m = a.midpoint(b);
                    if (height(m)? < 0.) == (on < 0.) {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                return Ok(b);
            }
            Err(refused(strip::SHORT))
        };
        let (mut rim, mut inside) = (Vec::new(), Vec::new());
        for c in wire {
            let [a, b] = c.domain();
            for i in 0..8 {
                let p = c.evaluate(a + (b - a) * f64::from(i) / 8.)?.point;
                let p = [p[0], p[1]];
                rim.push(p);
                // The walls themselves go on past the end.
                if run.corner.on_wall(p, 4. * self.near) {
                    continue;
                }
                for part in [0.3, 0.6, 0.9] {
                    let q = [0, 1].map(|x| run.corner.at[x] + part * (p[x] - run.corner.at[x]));
                    inside.push(q);
                }
            }
        }
        let mut out = Reach::default();
        let mut starts = Vec::new();
        for (i, &at) in rim.iter().chain(&inside).enumerate() {
            let t = meets(at)?;
            out.beyond = if i == 0 { t } else { out.beyond.max(t) };
            out.first = if i == 0 { t } else { out.first.min(t) };
            starts.push(t);
        }
        for (to, &at) in out.contacts.iter_mut().zip(&cut.contacts) {
            *to = meets(at)?;
        }
        out.faces = ends.iter().map(|e| e.face).collect();
        // A run around most of a circle must not reach its own start.
        let spare = if run.frame.turned {
            0.1 * (std::f64::consts::TAU - run.extent)
        } else {
            f64::INFINITY
        };
        out.beyond += (0.05 * size * per).min(spare);
        // How far the tool goes on behind the end face, along the edge.
        let behind = |to: &dyn Fn(f64) -> f64, guard: &mut BudgetGuard| -> Result<()> {
            for (at, t) in inside.iter().zip(&starts[rim.len()..]) {
                let way = [0, 1, 2, 3, 4]
                    .map(|i| past(*at, t + (to(*t) - t) * (0.01 + 0.99 * f64::from(i) / 4.)));
                self.free(&bare, way, guard)?;
            }
            Ok(())
        };
        if let Some(round) = figure.filter(|_| wall && !end.flat) {
            out.limits.push(Limit::Round(round, sign > 0.));
            return Ok(out);
        }
        if !end.flat {
            behind(&|_| out.beyond, guard)?;
            return Ok(out);
        }
        // Past the end the tool may go a little, so that no face of it lies in another;
        // where a wall stands or a gap is narrower than that, it ends exactly there.
        let more = (0.02 * size * per).min(0.4 * spare);
        let free = !wall && behind(&|t| t + 2. * more, guard).is_ok();
        for end in &ends {
            let gap = if free { more * end.turn / per } else { 0. };
            let p = add(v, scale(end.normal, gap));
            let keep = scale(end.normal, -end.turn.signum());
            out.limits.push(Limit::Plane(p, keep));
        }
        Ok(out)
    }

    /// Nothing but the surface of the end may lie where the tool goes past it.
    fn free(
        &self,
        height: &dyn Fn(V3) -> Result<f64>,
        way: [V3; 5],
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let close = || refused("Another face lies too close behind the end of the edge");
        for w in way.windows(2) {
            if dist(w[0], w[1]) <= self.near {
                continue;
            }
            let line = straight(w[0], w[1]);
            let [low, high] = super::super::nodes::around(w);
            for face in 0..self.model.faces.len() {
                let site = self.site(face)?;
                if !site.meets(low, high, self.near) {
                    continue;
                }
                let met = piercings((&line, [0., 1.]), site, (&[], self.near), guard);
                for (_, uv) in met.map_err(|_| close())? {
                    let p = site.carrier.point(uv)?;
                    if site.holds(uv)? != Some(false) && height(p)?.abs() > self.near {
                        return Err(close());
                    }
                }
            }
        }
        Ok(())
    }
}

/// A straight curve over the parameters from zero to one.
pub(super) fn straight(a: V3, b: V3) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}
