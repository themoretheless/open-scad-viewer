//! Common-normal frame for nonparallel finite cylindrical walls.
use super::{radical::*, *};
use AnalyticSsComponent as C;

pub(super) fn solve(a: FiniteCylinder, b: FiniteCylinder, options: Options) -> Result<Report<C>> {
    let av = v(a.direction)?;
    let bv = v(b.direction)?;
    let d = diff(&v(b.origin)?, &v(a.origin)?);
    let (u, vv, c) = (project(&av, &av), project(&bv, &bv), project(&av, &bv));
    let det = &u * &vv - sq(&c);
    let ad = project(&av, &d);
    let bd = project(&bv, &d);
    let alpha = (&vv * &ad - &c * &bd) / &det;
    let beta = (&c * &ad - &u * &bd) / &det;
    let gap: V = std::array::from_fn(|i| &d[i] + &beta * &bv[i] - &alpha * &av[i]);
    let distance2 = project(&gap, &gap);
    let (r, s) = (q(a.radius)?, q(b.radius)?);
    let empty = || Ok(complete_report(vec![C::Empty]));
    match distance2.cmp(&sq(&(&r + &s))) {
        Greater => return empty(),
        Equal => {
            for (range, k, n) in [(a.height, &alpha, &u), (b.height, &beta, &vv)] {
                if binomial(&(-q(range[0])?), k, n) == Less
                    || binomial(&(-q(range[1])?), k, n) == Greater
                {
                    return empty();
                }
            }
            let start = v(a.origin)?;
            let foot = point(&std::array::from_fn(|i| {
                &start[i] + &alpha * &av[i] + &gap[i] * &r / (&r + &s)
            }))?;
            return checked_report(vec![C::Point {
                point: foot,
                contact: Contact::Tangent { multiplicity: 2 },
            }]);
        }
        Less => {}
    }

    // Build a rational (not necessarily unit) normal so the common-normal
    // coordinate t has rational squared radial functions on both cylinders.
    let w: V = std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        &av[j] * &bv[k] - &av[k] * &bv[j]
    });
    let magnitude = w
        .iter()
        .map(Signed::abs)
        .max()
        .ok_or_else(|| invalid("Missing common normal"))?;
    let w = w.map(|x| x / &magnitude);
    let ww = project(&w, &w);
    let offset = project(&gap, &w) / &ww;
    let scale = real(&ww)?.sqrt();
    let separation = real(&offset)? * scale;
    let sine = real(&(&det / (&u * &vv)))?.sqrt();
    let cosine = real(&(&c * &c / (&u * &vv)))?.sqrt() * if c.is_negative() { -1. } else { 1. };
    let domain = || [a.height, b.height].concat();
    // At very small angles a binary64 ordinate may swamp the requested
    // positional tolerance. Never snap such axes to parallel.
    if path::roundoff(&[a.radius, b.radius]) / sine > options.distance_tolerance {
        return Ok(incomplete_report(
            domain(),
            UnresolvedReason::NearCoincidence,
        ));
    }
    let start = v(a.origin)?;
    let origin = point(&std::array::from_fn(|i| &start[i] + &alpha * &av[i]))?;
    let axis = normalize(a.direction)?;
    let normal = normalize(point(&w)?)?;
    let direction = normalize(cross(normal, axis))?;
    let path = CrossedCylinderArc {
        origin,
        axis,
        normal,
        direction,
        sine,
        cosine,
        separation,
        radii: [a.radius, b.radius],
        sides: [1, 1],
        interval: [0.; 2],
        zero_masks: [0; 2],
    };
    let mut chart = Chart::default();
    let f = vec![sq(&r), Q::zero(), -&ww];
    let g = vec![sq(&s) - sq(&offset) * &ww, twice(&offset) * &ww, -&ww];
    let radicals = [chart.add(f.clone()), chart.add(g.clone())];
    let common = &u * &vv / &det;
    let tilt = sq(&c) / &det;
    let mut caps = vec![];
    for (index, (levels, base, len2, own, other)) in [
        (a.height, &alpha, &u, &f, &g),
        (b.height, &beta, &vv, &g, &f),
    ]
    .into_iter()
    .enumerate()
    {
        for level in levels {
            let cap = q(level)?;
            let test = Four::new(
                &mut chart,
                [
                    vec![sq(base) * len2],
                    vec![sq(&cap)],
                    scale_poly(other, &common),
                    scale_poly(own, &tilt),
                ],
            );
            caps.push(Cap {
                test,
                index,
                pivot: sign(base),
                height: sign(&cap).reverse(),
                tilt: sign(&c),
            });
        }
    }
    let marks = match chart.isolate([-twice(&r), twice(&r)], options) {
        Ok(Some(m)) => m,
        Ok(None) => {
            return Ok(incomplete_report(
                domain(),
                UnresolvedReason::BudgetExceeded,
            ));
        }
        Err(error) if error.code.contains("RESOURCE") => {
            return Ok(incomplete_report(
                domain(),
                UnresolvedReason::BudgetExceeded,
            ));
        }
        Err(e) => return Err(e),
    };
    let mut report = trace(&path, &caps, radicals, &marks, scale)?;
    report.boxes_visited = marks.work;
    Ok(report)
}

use super::partition::{Chart, Four, Marks, scale as scale_poly};

/// In the common-normal frame, each wall supplies a signed perpendicular
/// coordinate U or V. The first axial displacement is (V + cos(angle) U)
/// divided by sin(angle). The second swaps U and V. Each cap equation is
/// consequently a sum of four signed radicals including the two offsets.
#[derive(Clone, Debug)]
pub struct CrossedCylinderArc {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub normal: [f64; 3],
    pub direction: [f64; 3],
    pub sine: f64,
    pub cosine: f64,
    pub separation: f64,
    pub radii: [f64; 2],
    pub sides: [i8; 2],
    pub interval: [f64; 2],
    /// Bits 0 and 1 indicate exact zero radicands at either endpoint.
    pub zero_masks: [u8; 2],
}
impl CrossedCylinderArc {
    pub(super) fn at(&self, t: f64) -> Result<[f64; 3]> {
        let [a, b] = self.interval;
        let (x, mask) = if t == 0. {
            (a, self.zero_masks[0])
        } else if t == 1. {
            (b, self.zero_masks[1])
        } else {
            (a * (1. - t) + b * t, 0)
        };
        let root = |i: usize, z: f64| -> Result<f64> {
            if mask & (1 << i) != 0 {
                return Ok(0.);
            }
            let r = self.radii[i];
            if z.abs() > r + path::roundoff(&[r, z, self.separation]) {
                return Err(invalid("Cylinder section left its circular domain"));
            }
            Ok(f64::from(self.sides[i]) * (r - z).max(0.).sqrt() * (r + z).max(0.).sqrt())
        };
        let (u, v) = (root(0, x)?, root(1, x - self.separation)?);
        let z = self.cosine.mul_add(u, v) / self.sine;
        Ok(add(
            self.origin,
            add(
                mul(self.normal, x),
                add(mul(self.direction, u), mul(self.axis, z)),
            ),
        ))
    }
}
struct Cap {
    test: Four,
    index: usize,
    pivot: Ordering,
    height: Ordering,
    tilt: Ordering,
}
impl Cap {
    fn compare(&self, row: &[Ordering], sides: [i8; 2]) -> Ordering {
        let own = if sides[self.index] > 0 {
            self.tilt
        } else {
            self.tilt.reverse()
        };
        let other = sides[1 - self.index].cmp(&0);
        self.test.sign(row, [self.pivot, self.height, other, own])
    }
}
fn trace(
    path: &CrossedCylinderArc,
    caps: &[Cap],
    radicals: [usize; 2],
    marks: &Marks,
    scale: f64,
) -> Result<Report<C>> {
    let mask = |i: usize| {
        let [a, b] = radicals.map(|j| marks.vertices[i][j]);
        u8::from(a == Equal) | (u8::from(b == Equal) << 1)
    };
    let active = |row: &[Ordering], sides: [i8; 2]| {
        radicals.iter().all(|&k| row[k] != Less)
            && caps
                .iter()
                .enumerate()
                .all(|(i, c)| c.compare(row, sides) != if i % 2 == 0 { Less } else { Greater })
    };
    let coord = |i: usize| -> Result<f64> { Ok(real(&marks.coordinates[i])? * scale) };
    let mut parts = vec![];
    let mut points = std::collections::BTreeMap::new();
    let mut adjacent = std::collections::BTreeSet::new();
    let key = |i: usize, [a, b]: [i8; 2]| {
        (
            i,
            if mask(i) & 1 != 0 { 0 } else { a },
            if mask(i) & 2 != 0 { 0 } else { b },
        )
    };
    for sides in [[-1, -1], [-1, 1], [1, -1], [1, 1]] {
        for (i, row) in marks.vertices.iter().enumerate() {
            if active(row, sides) {
                points.insert(key(i, sides), sides);
            }
        }
        let mut i = 0;
        while i < marks.spans.len() {
            if !active(&marks.spans[i], sides) {
                i += 1;
                continue;
            }
            let start = i;
            loop {
                adjacent.insert(key(i, sides));
                i += 1;
                if i == marks.spans.len() || mask(i) != 0 || !active(&marks.spans[i], sides) {
                    break;
                }
            }
            adjacent.insert(key(i, sides));
            let interval = [coord(start)?, coord(i)?];
            if interval[0] >= interval[1] {
                return Err(invalid("Distinct cylinder contacts collapse in storage"));
            }
            parts.push(C::CrossedCylinderArc(Box::new(CrossedCylinderArc {
                sides,
                interval,
                zero_masks: [mask(start), mask(i)],
                ..path.clone()
            })));
        }
    }
    // An isolated cap event is one point, independent of a branch sign
    // at its vanishing radical. Simultaneous zeroes are double contacts.
    for (id, sides) in points {
        let i = id.0;
        let zero = mask(i);
        if zero != 3 && adjacent.contains(&id) {
            continue;
        }
        let event = CrossedCylinderArc {
            sides,
            interval: [coord(i)?; 2],
            zero_masks: [zero; 2],
            ..path.clone()
        };
        let contact = if zero == 3 {
            Contact::Tangent { multiplicity: 2 }
        } else {
            Contact::Boundary
        };
        parts.push(C::Point {
            point: event.at(0.)?,
            contact,
        });
    }
    if parts.is_empty() {
        parts.push(C::Empty);
    }
    checked_report(parts)
}
