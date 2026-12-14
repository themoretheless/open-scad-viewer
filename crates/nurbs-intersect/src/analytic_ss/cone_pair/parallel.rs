//! Section of two parallel cones at station z is a pair of circles with
//! affine radii r and s. Their intersection is real exactly where
//! r+s>=d, d+r>=s and d+s>=r. All three are linear half spaces in z.
//! Axial offset and radial separation can be independent square roots.
use super::*;

#[derive(Clone)]
struct Level {
    rational: Q,
    along: Q,
    separation: Q,
}
struct Basis<'a> {
    p: &'a Projection,
}
impl Basis<'_> {
    fn cmp(&self, a: &Level, b: &Level) -> Ordering {
        trinomial(
            &(&a.rational - &b.rational),
            &(&a.along - &b.along),
            &self.p.length2,
            &(&a.separation - &b.separation),
            &self.p.radial2,
        )
    }
    fn render(&self, a: &Level) -> Result<f64> {
        // Levels from the original caps have no separation term. Levels
        // from contact equations have no independent rational term.
        if a.separation.is_zero() {
            render(&a.rational, &a.along, &self.p.length2)
        } else {
            let inner = render(
                &a.along,
                &a.separation,
                &(&self.p.radial2 / &self.p.length2),
            )?;
            Ok(inner * real(&self.p.length2)?.sqrt())
        }
    }
}
fn plain(x: Q) -> Level {
    Level {
        rational: x,
        along: Q::zero(),
        separation: Q::zero(),
    }
}
pub(super) fn solve(a: FiniteCone, b: FiniteCone, delta: &V, opposite: bool) -> Result<Report<C>> {
    let axis = normalize(a.axis)?;
    let p = Projection::new(a.axis, delta)?;
    let k = q(a.radius)? / q(a.height)?;
    let m = q(b.radius)? / q(b.height)? * q(if opposite { -1. } else { 1. })?;
    let basis = Basis { p: &p };
    let z0 = p.scale();
    let other = |offset: Q| Level {
        rational: offset,
        along: z0.clone(),
        separation: Q::zero(),
    };
    let mut left = plain(Q::zero());
    let mut right = plain(q(a.height)?);
    let [base, top] = if opposite {
        [other(-q(b.height)?), other(Q::zero())]
    } else {
        [other(Q::zero()), other(q(b.height)?)]
    };
    if basis.cmp(&base, &left) == Greater {
        left = base;
    }
    if basis.cmp(&top, &right) == Less {
        right = top;
    }
    if basis.cmp(&left, &right) == Greater {
        return empty();
    }
    let at = |z: f64| add(a.apex, mul(axis, z));
    let slope = real(&k)?;
    if p.radial2.is_zero() {
        return coaxial(a, axis, &basis, [k, m], [left, right]);
    }
    let mut gens = [0i8; 2];
    let mut common = 0;
    // f = c*z + a*sqrt(length²) + d*sqrt(radial²). At equality
    // the point lies on the positive or negative X generator of cone A.
    for (c, t, d, g) in [
        (&k + &m, -&m * &z0, -1., 1i8),
        (&k - &m, &m * &z0, 1., -1),
        (&m - &k, -&m * &z0, 1., 1),
    ] {
        let d = q(d)?;
        if c.is_zero() {
            match trinomial(&Q::zero(), &t, &p.length2, &d, &p.radial2) {
                Less => return empty(),
                Equal => common = g,
                Greater => {}
            }
            continue;
        }
        let cross = Level {
            rational: Q::zero(),
            along: -t / &c,
            separation: -d / &c,
        };
        let (end, i, discard) = if c.is_positive() {
            (&mut left, 0, Less)
        } else {
            (&mut right, 1, Greater)
        };
        if basis.cmp(&cross, end) != discard {
            *end = cross;
            gens[i] = g;
        }
    }
    let order = basis.cmp(&left, &right);
    if order == Greater {
        return empty();
    }
    let lo = basis.render(&left)?;
    let hi = basis.render(&right)?;
    let radial = normalize(point(&p.radial)?)?;
    let gen_point = |z: f64, g: i8| add(at(z), mul(radial, z * slope * f64::from(g)));
    if order == Equal && (common != 0 || gens != [0; 2]) {
        let g = if common != 0 {
            common
        } else if gens[0] != 0 {
            gens[0]
        } else {
            gens[1]
        };
        return boundary(gen_point(lo, g));
    }
    if order == Less && lo >= hi {
        return Err(invalid("Two cone contacts round to the same height"));
    }
    if common != 0 {
        return checked_report(vec![C::TangentLine {
            start: gen_point(lo, common),
            end: gen_point(hi, common),
            multiplicity: 2,
        }]);
    }
    let d = real(&p.radial2)?.sqrt();
    let mm = sq(&m);
    let x = [
        real(&(&p.radial2 - &mm * sq(&z0) * &p.length2))? / (2. * d),
        real(&mm)? * p.station()? / d,
        real(&(sq(&k) - mm))? / (2. * d),
    ];
    let mut parts = vec![];
    for side in [-1, 1] {
        let arc = AxialArc {
            origin: a.apex,
            axis,
            radial,
            radius: [0., slope],
            x,
            side,
            heights: [lo, hi],
            generators: gens,
        };
        if order == Equal {
            parts.push(C::Point {
                point: arc.at(0.)?,
                contact: Contact::Boundary,
            });
        } else {
            parts.push(C::AxialArc(arc));
        }
    }
    checked_report(parts)
}

fn coaxial(
    a: FiniteCone,
    axis: [f64; 3],
    basis: &Basis<'_>,
    [k, m]: [Q; 2],
    [mut left, mut right]: [Level; 2],
) -> Result<Report<C>> {
    let p = basis.p;
    let z0 = p.scale();
    let slope = real(&k)?;
    let at = |z: f64| add(a.apex, mul(axis, z));
    let same = k == m;
    if same && !p.along.is_zero() {
        return empty();
    }
    if !same {
        let level = Level {
            rational: Q::zero(),
            along: &m * &z0 / (&m - &k),
            separation: Q::zero(),
        };
        if basis.cmp(&left, &level) == Greater || basis.cmp(&level, &right) == Greater {
            return empty();
        }
        left = level.clone();
        right = level;
    }
    let lo = basis.render(&left)?;
    if basis.cmp(&left, &right) == Equal {
        if lo == 0. {
            return boundary(a.apex);
        }
        return checked_report(vec![C::Circle {
            center: at(lo),
            normal: axis,
            radius: slope * lo,
        }]);
    }
    let hi = basis.render(&right)?;
    if lo >= hi {
        return Err(invalid("Distinct cone caps cannot be stored"));
    }
    return checked_report(vec![C::CoincidentBand {
        origin: a.apex,
        axis,
        heights: [lo, hi],
        radii: [slope * lo, slope * hi],
    }]);
}
