//! Closed finite side domains. Signs are queried at the selected root,
//! including linear degree drops and contacts exactly on either cap.
use super::*;
pub(super) struct Table {
    pub w: usize,
    pub q: Quadratic,
    first: Constraint,
    projection: Constraint,
    second: [(Ordering, Constraint); 2],
    pub axial: usize,
}
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct State {
    pub inside: bool,
    pub double: bool,
    pub tangent: bool,
    pub second_tip: bool,
    pub apex: bool,
    pub generator: bool,
    pub linear: bool,
}
impl Table {
    pub fn new(chart: &mut Chart, g: &Geometry) -> Result<Self> {
        let f = &g.eq;
        let w = &g.w;
        let z = || Ring::constant(Q::zero());
        let l = Ring::base(g.projection.clone());
        let d = Ring::constant(g.offset.clone());
        let first = f.test(
            chart,
            w,
            [
                Ring::constant(g.unit.clone()),
                z(),
                Ring::constant(-sq(&q(g.cone.height)?)),
            ],
        );
        let projection = f.test(chart, w, [z(), l.clone(), d]);
        let mut threshold = |cap: f64| -> Result<(Ordering, Constraint)> {
            let h = q(cap)?;
            Ok((
                sign(&h),
                f.test(
                    chart,
                    w,
                    [
                        l.mul(&l, w),
                        l.scale(&twice(&g.offset)),
                        Ring::constant(sq(&g.offset) - sq(&h) * &g.other_unit),
                    ],
                ),
            ))
        };
        let second = [threshold(g.limits[0])?, threshold(g.limits[1])?];
        Ok(Self {
            w: chart.add(g.w.clone()),
            q: f.register(chart, w),
            first,
            projection,
            second,
            axial: chart.add(g.projection.clone()),
        })
    }
    pub fn state(&self, g: &Geometry, row: &[Ordering], hemi: i8, side: i8) -> State {
        let mut result = State::default();
        if row[self.w] == Less {
            return result;
        }
        let x = Location {
            row,
            y: if row[self.w] == Equal {
                Equal
            } else {
                hemi.cmp(&0)
            },
        };
        let s = self.q.signs(&x);
        let branch = side.cmp(&0);
        let c = sign(&g.eq.c);
        if s.delta == Less {
            return result;
        }
        let level = if s.a == Equal {
            if s.b == Equal {
                result.generator = c == Equal;
                return result;
            }
            // Only branch=sign(b) remains finite at a degree drop.
            if s.b != branch {
                return result;
            }
            result.linear = true;
            times(c, s.b).reverse()
        } else {
            result.double = s.delta == Equal;
            let numerator = combine(
                s.b.reverse(),
                if result.double { Equal } else { branch },
                || times(s.a, c),
            );
            times(numerator, s.a)
        };
        if level == Less || self.first.at(&x, s, branch) == Greater {
            return result;
        }
        let axis = self.projection.at(&x, s, branch);
        let cmp = |i: usize| {
            let (dir, test) = &self.second[i];
            combine(axis, dir.reverse(), || test.at(&x, s, branch))
        };
        if cmp(0) == Less || cmp(1) == Greater {
            return result;
        }
        result.apex = level == Equal;
        result.second_tip = g.other_cone && axis == Equal;
        result.inside = !result.apex;
        result.tangent = result.double && !result.second_tip && self.q.derivative.sign(&x) == Equal;
        result
    }
}
