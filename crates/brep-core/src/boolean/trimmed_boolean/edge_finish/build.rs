//! The body between the edges of a run and their new face.
use super::super::contacts::contacts;
use super::super::patches::piercings;
use super::ends::{Limit, Reach};
use super::*;
use crate::parts::analytic::revolve_sized::revolve_sized;

/// How much of a line along which the new face starts lies on faces of the body.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    All,
    Part,
    None,
}

/// How far from its end a run starts or ends at a ball.
pub(super) struct Taken {
    pub(super) far: f64,
    pub(super) limits: Vec<Limit>,
}

/// Where edges of the body cross these lines, as parameters of the edges.
pub(super) type Crossed = BTreeMap<usize, Vec<f64>>;

impl Run {
    /// Factor from lengths to places along the run, which are angles for an arc.
    pub(super) fn per(&self, cut: &Cut) -> f64 {
        if self.frame.turned {
            1. / self.narrow(cut)
        } else {
            1.
        }
    }

    /// Smallest distance of the section from the axis of an arc. Its new face may start
    /// on the axis itself: it is a ball then.
    pub(super) fn narrow(&self, cut: &Cut) -> f64 {
        (cut.contacts.iter().chain([&self.corner.at]))
            .map(|p| p[0])
            .filter(|r| *r != 0.)
            .fold(f64::INFINITY, f64::min)
    }
}

impl Tool<'_> {
    /// The section of a run swept along it.
    pub(super) fn solid(run: &Run, wire: &[Curve], low: f64, high: f64) -> Result<Model> {
        let local = if run.frame.turned {
            let degrees = if run.closed {
                360.
            } else {
                (high - low).to_degrees()
            };
            // Rounding must not add a sliver to a whole number of quarters.
            let quarters = 90. * (degrees / 90.).round();
            let degrees = if (degrees - quarters).abs() < 1e-7 {
                quarters
            } else {
                degrees
            };
            if degrees > 360. {
                return Err(refused("The edge ends too close to its start"));
            }
            if let Some(law) = run.growth() {
                run.grown([low, high])?;
                // Its angles start where the run does.
                let body = revolve_sized(wire, &law, low, high);
                let body = body.map_err(|_| {
                    refused("The size reaches the axis of the edge; choose a smaller one")
                })?;
                return affine(&body, Self::place(run));
            }
            crate::parts::analytic::revolve_simple_wire(wire, degrees)?
        } else {
            run.tapered(prism::extrude(&[wire.to_vec()], low, high)?)?
        };
        let mut place = Self::place(run);
        if run.frame.turned && low != 0. {
            let (s, c) = low.sin_cos();
            for row in place.iter_mut().take(3) {
                let [x, y, ..] = *row;
                (row[0], row[1]) = (c * x + s * y, c * y - s * x);
            }
        }
        affine(&local, place)
    }

    /// The body of an arc that is as small as the radius: a part of a cylinder without
    /// the ball in it.
    fn turned_ball(&self, run: &Run, cut: &Cut, ends: &[Reach; 2]) -> Result<Model> {
        let (at, near) = (run.corner.at, self.near);
        let like = |p: Uv, q: Uv| (p[0] - q[0]).hypot(p[1] - q[1]) <= near;
        let center = (cut.center)
            .filter(|c| {
                let square = [[0., at[1]], [at[0], c[1]]];
                let [p, q] = cut.contacts;
                (like(p, square[0]) && like(q, square[1]))
                    || (like(p, square[1]) && like(q, square[0]))
            })
            .filter(|c| c[0] == 0. && !run.closed && run.extent < 3.1)
            .filter(|_| ends.iter().all(|e| e.beyond == 0. && e.limits.is_empty()))
            .ok_or_else(|| {
                refused("The size reaches the axis of the edge; choose a smaller one")
            })?;
        let (low, high) = (center[1].min(at[1]), center[1].max(at[1]));
        let place = Self::place(run);
        let part = prism::extrude(&[sector(at[0], run.extent)], low, high)?;
        let mut ball = place;
        let middle = Self::over(run, center, 0.);
        (0..3).for_each(|k| ball[k][3] = middle[k]);
        boolean_by_faces(
            &affine(&part, place)?,
            &affine(&crate::sphere(at[0])?, ball)?,
            "difference",
        )
    }

    /// The run around one of its ends, a little larger than the tool.
    fn cap(run: &Run, cut: &Cut, wire: &[Curve], (k, end): (usize, &Reach)) -> Result<Model> {
        let mut sides = around(&run.corner, cut, wire)?;
        if run.frame.turned {
            sides[0][0] = sides[0][0].max(0.5 * run.narrow(cut));
        }
        let more = (end.beyond - end.first).max(0.) + 0.1 * run.corner.size(cut) * run.per(cut);
        let spare = if run.frame.turned {
            0.02 * (std::f64::consts::TAU - run.extent)
        } else {
            f64::INFINITY
        };
        let (low, high) = (end.first - more, end.beyond + (0.2 * more).min(spare));
        let [low, high] = if k == 0 {
            [-high, -low]
        } else {
            [run.extent + low, run.extent + high]
        };
        Self::solid(run, &rectangle(sides), low, high)
    }

    pub(super) fn build(
        &self,
        run: &Run,
        cut: &Cut,
        (joined, taken): ([bool; 2], [Option<Taken>; 2]),
        turned: [bool; 2],
        guard: &mut BudgetGuard,
    ) -> Result<Model> {
        let wire = outline(&run.corner, cut)?;
        if run.frame.turned && run.narrow(cut) <= 16. * self.near {
            return Err(refused(
                "The size reaches the axis of the edge; choose a smaller one",
            ));
        }
        let free = [0, 1].map(|k| !run.closed && !joined[k] && taken[k].is_none());
        let mut ends = taken.map(|t| {
            t.map_or_else(Reach::default, |t| Reach {
                beyond: -t.far,
                contacts: [-t.far; 2],
                limits: t.limits,
                ..Reach::default()
            })
        });
        for k in (0..2).filter(|&k| free[k]) {
            ends[k] = self.reach(run, k, (cut, &wire), guard)?;
        }
        let mut over = false;
        let mut crossed = Crossed::new();
        let long = (0..2).all(|c| run.extent + ends[0].contacts[c] + ends[1].contacts[c] > 0.);
        if long || run.closed {
            let (held, met) = self.supported(run, cut, [0, 1].map(|k| ends[k].contacts), guard)?;
            over = held != [Held::All; 2];
            if run.corner.inner && over || held == [Held::None; 2] {
                return Err(too_far());
            }
            crossed = met;
        } else if turned != [true; 2] {
            // Between two turned corners their pieces go on from the edge itself.
            return Err(refused("The edge is too short for this size"));
        }
        if run.corner.inner {
            self.clear(run, cut, (&ends, &crossed))?;
        } else {
            self.runs_out(run, cut, (&ends, &crossed), over)?;
            for &end in ends.iter().flat_map(|e| &e.faces) {
                self.ends_whole(run, cut, end)?;
            }
        }
        let mut tool = if run.frame.turned && cut.contacts.iter().any(|p| p[0] == 0.) {
            self.turned_ball(run, cut, &ends)?
        } else {
            Self::solid(run, &wire, -ends[0].beyond, run.extent + ends[1].beyond)?
        };
        let limits = ends.iter().enumerate();
        for (k, end, limit) in limits.flat_map(|(k, e)| e.limits.iter().map(move |l| (k, e, *l))) {
            tool = match limit {
                Limit::Plane(..) if !run.frame.turned => {
                    boolean_by_faces(&tool, &block(limit, &tool)?, "intersection")?
                }
                // A round figure or the plane at the end of an arc may meet the run once
                // more elsewhere: only what goes on behind this end is taken off.
                _ => {
                    let cap = Self::cap(run, cut, &wire, (k, end))?;
                    let inside = matches!(limit, Limit::Plane(..) | Limit::Round(_, true));
                    let keep = block(limit, &cap)?;
                    let over = if inside { "difference" } else { "intersection" };
                    let over = boolean_by_faces(&cap, &keep, over)?;
                    if over.bodies.is_empty() {
                        continue;
                    }
                    boolean_by_faces(&tool, &over, "difference")?
                }
            };
        }
        tool.tolerance_mm = tool.tolerance_mm.max(self.model.tolerance_mm);
        // Beyond a narrow face the tool must not reach another part of the body.
        if over
            && boolean_by_faces(self.model, &tool, "intersection")?
                .bodies
                .len()
                != 1
        {
            return Err(too_far());
        }
        Ok(tool)
    }

    /// Whether a point of the boundary of a face lies where the face goes on smoothly.
    fn on_seam(&self, face: usize, p: V3) -> Result<bool> {
        for c in super::super::nodes::boundary(self.model, face) {
            let edge = &self.model.edges[c.edge];
            if edge.degenerate || super::super::contacts::nearest(&edge.curve, p)?.1 > self.near {
                continue;
            }
            let [x, y] = beside(self.model, c.edge, 0.5)?;
            if norm(sub(x.outward, y.outward)) <= SMOOTH {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the lines along which the new face starts lie on the faces of the body.
    fn supported(
        &self,
        run: &Run,
        cut: &Cut,
        past: [Uv; 2],
        guard: &mut BudgetGuard,
    ) -> Result<([Held; 2], Crossed)> {
        let mut all = [Held::All; 2];
        let mut crossed = Crossed::new();
        let per = run.per(cut);
        for (c, &at) in cut.contacts.iter().enumerate() {
            if run.frame.turned && at[0] == 0. {
                continue;
            }
            // A line may end next to an edge without a clear crossing.
            let less = past.map(|x| {
                if x[c] == 0. {
                    0.
                } else {
                    x[c] - 16. * self.near * per
                }
            });
            let (low, high) = (-less[0], run.extent + less[1]);
            let line = if let Some(law) = run.growth() {
                let mut line = law.line(at, low, high)?;
                let place = Self::place(run);
                for p in &mut line.control_points {
                    *p = (place[..3].iter())
                        .map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
                        .collect();
                }
                line
            } else if run.frame.turned {
                let y = scale(run.frame.axis, at[1]);
                let side = cross(run.frame.axis, run.start);
                let center = add(run.frame.origin, y);
                crate::intersections::sphere_sphere::circle_curve(center, at[0], run.start, side)
            } else {
                super::ends::straight(Self::over(run, at, low), Self::over(run, at, high))
            };
            let angle = |p: V3| {
                let v = sub(p, run.frame.origin);
                let side = cross(run.frame.axis, run.start);
                dot(v, side)
                    .atan2(dot(v, run.start))
                    .rem_euclid(std::f64::consts::TAU)
            };
            let mut near_faces = Vec::new();
            let (low_box, high_box) = super::super::nodes::reach(&line);
            let bounds = [low_box, high_box];
            for face in 0..self.model.faces.len() {
                let site = self.site(face)?;
                if site.meets(bounds[0], bounds[1], self.near) {
                    near_faces.push(face);
                }
            }
            let mut marks = line.domain().to_vec();
            let mut seen = BTreeSet::new();
            for &face in &near_faces {
                for c in super::super::nodes::boundary(self.model, face) {
                    let edge = &self.model.edges[c.edge];
                    if edge.degenerate || !seen.insert(c.edge) {
                        continue;
                    }
                    let (from, to) = super::super::nodes::reach(&edge.curve);
                    if (0..3).any(|k| {
                        from[k] > bounds[1][k] + self.near || to[k] < bounds[0][k] - self.near
                    }) {
                        continue;
                    }
                    let met = contacts(&line, &edge.curve, self.near, guard)?;
                    marks.extend(met.iter().map(|x| x[0]));
                    (crossed.entry(c.edge).or_default()).extend(met.iter().map(|x| x[1]));
                }
                // The line may also go through the inside of a face.
                let range = line.domain();
                let through = piercings((&line, range), self.site(face)?, (&[], self.near), guard);
                match through {
                    Ok(met) => marks.extend(met.iter().map(|x| x.0)),
                    Err(e) if is_cancelled(&e) => return Err(e),
                    // It lies in the face.
                    Err(_) => {}
                }
            }
            marks.sort_by(f64::total_cmp);
            let (mut some, mut none) = (false, false);
            for w in marks.windows(2) {
                let p = piece_of(&line, w[0].midpoint(w[1]))?;
                if dist(piece_of(&line, w[0])?, p) <= 4. * self.near {
                    continue;
                }
                if run.frame.turned && !run.closed {
                    let a = angle(p);
                    if a < low || a > high {
                        continue;
                    }
                }
                let mut held = false;
                for &face in &near_faces {
                    let site = self.site(face)?;
                    if held || !site.meets(p, p, self.near) {
                        continue;
                    }
                    if let Ok([uv, _]) = site.carrier.foot(p, [0.; 3], site.near(p)?)
                        && dist(site.carrier.point(uv)?, p) <= self.near
                    {
                        held = match site.holds(uv)? {
                            Some(held) => held,
                            None => self.on_seam(face, p)?,
                        };
                    }
                }
                some |= held;
                none |= !held;
            }
            all[c] = match (some, none) {
                (_, false) => Held::All,
                (true, true) => Held::Part,
                (false, true) => Held::None,
            };
        }
        Ok((all, crossed))
    }
}

/// The side of a limit where the run is, or for a run outside of a round figure the figure
/// itself, as a body that is large enough for a tool.
pub(super) fn block(limit: Limit, tool: &Model) -> Result<Model> {
    let points = || tool.vertices.iter().map(|v| v.point);
    let first = tool.vertices[0].point;
    let size = 2. * points().fold(0f64, |m, p| m.max(dist(p, first)));
    let put = |body: &Model, at: V3, up: V3| {
        let side = frame(at, up, false).ok_or_else(|| refused("An end face has no direction"))?;
        let columns = [side.across[0], side.across[1], side.axis, at];
        let to = std::array::from_fn(|i| {
            if i == 3 {
                [0., 0., 0., 1.]
            } else {
                std::array::from_fn(|k| columns[k][i])
            }
        });
        affine(body, to)
    };
    let figure = match limit {
        Limit::Plane(p, keep) => {
            let half = [2. * size, 2. * size, 2. * size];
            let body = crate::cuboid([-half[0], -half[1], 0.], half)?;
            return put(&body, p, keep);
        }
        Limit::Round(figure, _) => figure,
    };
    // Heights over a point of the axis that the tool takes.
    let span = |o: V3, axis: V3| {
        let z = |p: V3| dot(sub(p, o), axis);
        let low = points().map(z).fold(f64::INFINITY, f64::min) - size;
        let high = points().map(z).fold(f64::NEG_INFINITY, f64::max) + size;
        (low, high)
    };
    match figure {
        AnalyticPrimitive::Plane { .. } => Err(refused("An end face is no round figure")),
        AnalyticPrimitive::Sphere { center, radius } => {
            put(&crate::sphere(radius)?, center, [0., 0., 1.])
        }
        AnalyticPrimitive::Torus {
            center,
            axis,
            major_radius,
            minor_radius,
        } => put(&crate::torus(major_radius, minor_radius)?, center, axis),
        AnalyticPrimitive::Cylinder {
            point,
            axis,
            radius,
        } => {
            let (low, high) = span(point, axis);
            let foot = add(point, scale(axis, low));
            put(&crate::cylinder(radius, high - low)?, foot, axis)
        }
        AnalyticPrimitive::Cone {
            apex,
            axis,
            half_angle,
        } => {
            // The nappe where the tool is.
            let middle = scale(points().fold([0.; 3], add), 1. / tool.vertices.len() as f64);
            let axis = scale(axis, dot(sub(middle, apex), axis).signum());
            let (low, high) = span(apex, axis);
            let slope = half_angle.tan();
            let low = low.max(0.);
            let mut ring = vec![[0., high], [0., low]];
            if low > 0. {
                ring.push([low * slope, low]);
            }
            ring.push([high * slope, high]);
            let wire: Vec<Curve> = (0..ring.len())
                .map(|i| section::line(ring[i], ring[(i + 1) % ring.len()]))
                .collect();
            let body = crate::parts::analytic::revolve_simple_wire(&wire, 360.)?;
            put(&body, apex, axis)
        }
    }
}
