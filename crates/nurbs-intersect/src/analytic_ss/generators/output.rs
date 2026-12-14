//! Each trace owns one sheet of the direction circle and one root of the
//! second wall. Evaluate with a conjugate formula near linear degree drops.
//! Endpoints are rendered separately using the exact root signs.
use super::*;
mod common;
#[derive(Clone, Debug)]
pub struct GeneratorArc {
    pub apex: [f64; 3],
    pub axis: [f64; 3],
    pub radial: [f64; 3],
    pub slope: f64,
    /// x is the direction cosine along radial, y=hemisphere*√(1-x²).
    pub interval: [f64; 2],
    pub hemisphere: i8,
    pub branch: i8,
    /// a(x) z² + (b[0]+b[1] x+b[2] y) z + c = 0, z = axial distance.
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub c: f64,
    pub endpoints: [[f64; 3]; 2],
    pub multiplicity: u32,
}
fn solution(a: f64, b: f64, c: f64, disc: f64, side: i8) -> Result<f64> {
    let signed = f64::from(side) * disc;
    let z = if a == 0. {
        -c / b
    } else if b * signed > 0. {
        -2. * c / (b + signed)
    } else {
        (signed - b) / (2. * a)
    };
    if !z.is_finite() || z < 0. {
        return Err(invalid("Cone section lost a finite nonnegative station"));
    }
    Ok(z)
}
impl GeneratorArc {
    fn direction(&self, x: f64, y: f64) -> [f64; 3] {
        let lateral = add(mul(self.radial, x), mul(cross(self.axis, self.radial), y));
        add(self.axis, mul(lateral, self.slope))
    }
    pub(in super::super) fn at(&self, t: f64) -> Result<[f64; 3]> {
        if t == 0. {
            return Ok(self.endpoints[0]);
        }
        if t == 1. {
            return Ok(self.endpoints[1]);
        }
        let [l, h] = self.interval;
        let x = l * (1. - t) + h * t;
        let y = f64::from(self.hemisphere) * ((1. - x) * (1. + x)).max(0.).sqrt();
        let a = self.a[2].mul_add(x, self.a[1]).mul_add(x, self.a[0]);
        let b = self.b[2].mul_add(y, self.b[1].mul_add(x, self.b[0]));
        let delta = b.mul_add(b, -4. * a * self.c);
        if delta < -path::roundoff(&[b * b, 4. * a * self.c]) {
            return Err(invalid("Rounding lost a real cone section root"));
        }
        let disc = if self.multiplicity == 2 {
            0.
        } else {
            delta.max(0.).sqrt()
        };
        let z = solution(a, b, self.c, disc, self.branch)?;
        Ok(add(self.apex, mul(self.direction(x, y), z)))
    }
}
impl Geometry {
    fn prototype(&self) -> Result<GeneratorArc> {
        let [a, b, c] = &self.eq.a.p[..] else {
            return Err(invalid("Expected quadratic generator coefficient"));
        };
        let [p, q] = &self.eq.b.p[..] else {
            return Err(invalid("Expected linear generator coefficient"));
        };
        let u = &self.unit;
        let x = &self.extent2;
        let scaled = |value: &Q, f: &Q| render(&Q::zero(), value, f);
        Ok(GeneratorArc {
            apex: self.cone.apex,
            axis: normalize(point(&self.a)?)?,
            radial: normalize(point(&self.p)?)?,
            slope: self.cone.radius / self.cone.height,
            a: [real(&(a / u))?, scaled(&(b / u), x)?, real(&(c * x / u))?],
            b: [
                scaled(&(p / u), u)?,
                scaled(q, &(x / u))?,
                scaled(&(&self.eq.b.q[0] / u), x)?,
            ],
            c: real(&self.eq.c)?,
            hemisphere: 1,
            branch: 1,
            interval: [-1., 1.],
            endpoints: [[0.; 3]; 2],
            multiplicity: 1,
        })
    }
    fn apex_retained(&self) -> Result<bool> {
        if !self.eq.c.is_zero() {
            return Ok(false);
        }
        let low = q(self.limits[0])?;
        let high = q(self.limits[1])?;
        Ok(binomial(&self.offset, &(-low), &self.other_unit) != Less
            && binomial(&self.offset, &(-high), &self.other_unit) != Greater)
    }
}
struct Trace<'a> {
    g: &'a Geometry,
    table: &'a Table,
    marks: &'a Marks,
    arc: GeneratorArc,
}
impl Trace<'_> {
    fn values(&self, i: usize) -> Result<(f64, f64, Q)> {
        let t = &self.marks.coordinates[i];
        let zero = self.marks.vertices[i][self.table.w] == Equal;
        let x = if zero {
            if t.is_positive() { 1. } else { -1. }
        } else {
            real(t)? / root(&self.g.extent2)?
        };
        let w = if zero { Q::zero() } else { value(&self.g.w, t) };
        let y = f64::from(self.arc.hemisphere) * root(&(&w * &self.g.unit / &self.g.extent2))?;
        Ok((x, y, w))
    }
    fn endpoint(&self, i: usize, v: State) -> Result<[f64; 3]> {
        if v.apex {
            return Ok(self.arc.apex);
        }
        let (x, y, w) = self.values(i)?;
        let t = &self.marks.coordinates[i];
        let eq = &self.g.eq;
        let side = self.arc.hemisphere;
        let height = if v.generator {
            self.generator_limit(i, &w)?
        } else {
            let a = if v.linear {
                0.
            } else {
                eq.a.render(t, side, &w)?
            };
            let b = eq.b.render(t, side, &w)?;
            let d = if v.double {
                0.
            } else {
                eq.delta.render(t, side, &w)?.max(0.).sqrt()
            };
            solution(a, b, real(&eq.c)?, d, self.arc.branch)? * root(&self.g.unit)?
        };
        Ok(add(self.arc.apex, mul(self.arc.direction(x, y), height)))
    }
    fn attached(&self, i: usize, v: State) -> bool {
        for side in [-1, 1] {
            if !v.double && side != self.arc.branch {
                continue;
            }
            for hemi in [-1, 1] {
                if self.marks.vertices[i][self.table.w] != Equal && hemi != self.arc.hemisphere {
                    continue;
                }
                for j in [i.checked_sub(1), Some(i)].into_iter().flatten() {
                    if self
                        .marks
                        .spans
                        .get(j)
                        .is_some_and(|row| self.table.state(self.g, row, hemi, side).inside)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
    fn emit(&self, parts: &mut Vec<C>) -> Result<bool> {
        let side = self.arc.branch;
        let hemi = self.arc.hemisphere;
        let state = |r: &Vec<Ordering>| self.table.state(self.g, r, hemi, side);
        let vertices: Vec<_> = self.marks.vertices.iter().map(state).collect();
        let spans: Vec<_> = self.marks.spans.iter().map(state).collect();
        for (i, &v) in vertices.iter().enumerate() {
            if hemi > 0 && self.marks.vertices[i][self.table.w] == Equal {
                continue;
            }
            if v.generator && side < 0 {
                self.add_generator(i, parts)?;
                continue;
            }
            if !v.inside || v.double && side > 0 {
                continue;
            }
            if !v.second_tip && !v.tangent && self.attached(i, v) {
                continue;
            }
            if v.tangent
                && i > 0
                && spans.get(i).is_some_and(|s| s.inside && s.tangent)
                && spans[i - 1].inside
                && spans[i - 1].tangent
            {
                continue;
            }
            parts.push(C::Point {
                point: self.endpoint(i, v)?,
                contact: if v.tangent {
                    Contact::Tangent { multiplicity: 2 }
                } else {
                    Contact::Boundary
                },
            });
        }
        let mut start = 0;
        while start < spans.len() {
            let s = spans[start];
            if !s.inside || s.double && side > 0 {
                start += 1;
                continue;
            }
            if s.generator {
                return Ok(false);
            }
            let mut end = start + 1;
            while end < spans.len() {
                let v = vertices[end];
                if !v.inside
                    || !spans[end].inside
                    || v.double != s.double
                    || spans[end].double != s.double
                    || v.second_tip
                {
                    break;
                }
                end += 1;
            }
            let interval = [self.values(start)?.0, self.values(end)?.0];
            if interval[0] >= interval[1] || interval[0] < -1. || interval[1] > 1. {
                return Ok(false);
            }
            if [start, end].iter().any(|&i| {
                let v = vertices[i];
                !(v.inside || v.apex || v.generator)
            }) {
                return Ok(false);
            }
            let endpoints = [
                self.endpoint(start, vertices[start])?,
                self.endpoint(end, vertices[end])?,
            ];
            parts.push(C::GeneratorArc(Box::new(GeneratorArc {
                interval,
                endpoints,
                multiplicity: if s.double { 2 } else { 1 },
                ..self.arc.clone()
            })));
            start = end;
        }
        Ok(true)
    }
}
pub(super) fn components(g: &Geometry, table: &Table, marks: &Marks) -> Result<Option<Vec<C>>> {
    let mut parts = vec![];
    if g.apex_retained()? {
        parts.push(C::Point {
            point: g.cone.apex,
            contact: Contact::Boundary,
        });
    }
    let base = g.prototype()?;
    for hemisphere in [-1, 1] {
        for branch in [-1, 1] {
            let trace = Trace {
                g,
                table,
                marks,
                arc: GeneratorArc {
                    hemisphere,
                    branch,
                    ..base.clone()
                },
            };
            if !trace.emit(&mut parts)? {
                return Ok(None);
            }
        }
    }
    Ok(Some(parts))
}
