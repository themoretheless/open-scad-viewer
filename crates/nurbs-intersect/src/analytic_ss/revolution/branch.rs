//! Exact feasibility at a station and on every open interval between
//! consecutive events. Directions are kept separately from the squares.
use super::*;

struct Limit {
    station: usize,
    magnitude: usize,
    target: Ordering,
    reverse: bool,
}
impl Limit {
    fn cmp(&self, row: &[Ordering]) -> Ordering {
        let dir = if self.reverse {
            row[self.station].reverse()
        } else {
            row[self.station]
        };
        combine(dir, self.target.reverse(), || row[self.magnitude])
    }
}

pub(super) struct Section {
    shape: Profile,
    bounds: Option<[Limit; 2]>,
    square: Poly,
    derivative: Poly,
    radius_id: usize,
    slope_id: usize,
}
impl Section {
    pub(super) fn new(
        chart: &mut Chart,
        shape: Profile,
        shift: Q,
        unit: &Q,
        reverse: bool,
    ) -> Result<Self> {
        let dt = vec![-shift, q(1.)?];
        let z2 = poly::scale(&poly::square(&dt), unit);
        let (square, bounds) = match shape {
            Profile::Round { minor, .. } => (poly::minus(&[sq(&q(minor)?)], &z2), None),
            Profile::Cone { radius, height } => (
                poly::scale(&z2, &sq(&(q(radius)? / q(height)?))),
                Some([0., height]),
            ),
            Profile::Cylinder { heights, .. } => (vec![Q::zero()], Some(heights)),
        };
        let bounds = if let Some([lo, hi]) = bounds {
            let mut limit = |h: f64| -> Result<Limit> {
                let target = q(h)?;
                Ok(Limit {
                    station: chart.add(dt.clone()),
                    magnitude: chart.add(poly::minus(&z2, &[sq(&target)])),
                    target: sign(&target),
                    reverse,
                })
            };
            Some([limit(lo)?, limit(hi)?])
        } else {
            None
        };
        let derivative = if square.len() == 3 {
            vec![square[1].clone(), twice(&square[2])]
        } else {
            vec![Q::zero()]
        };
        Ok(Self {
            shape,
            bounds,
            radius_id: chart.add(square.clone()),
            slope_id: chart.add(derivative.clone()),
            square,
            derivative,
        })
    }
    fn valid(&self, row: &[Ordering]) -> bool {
        row[self.radius_id] != Less
            && self
                .bounds
                .as_ref()
                .is_none_or(|[lo, hi]| lo.cmp(row) != Less && hi.cmp(row) != Greater)
    }
}

pub(super) struct Geometry {
    profiles: [Section; 2],
    sum: Four,
    diff: Four,
    sum_dir: Ordering,
    diff_dir: Ordering,
    slope_test: usize,
    coaxial: bool,
}
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct State {
    pub valid: bool,
    /// Direction on the first circle for collinear centres. With a
    /// zero-radius first circle both choices map to the same point.
    pub generator: i8,
    pub zero: u8,
    pub tangent: bool,
    pub apex: bool,
    pub pole: bool,
}
fn direction(s: i8) -> Ordering {
    s.cmp(&0)
}
impl Geometry {
    pub(super) fn new(chart: &mut Chart, profiles: [Section; 2], d2: Q) -> Result<Self> {
        let [a, b] = &profiles;
        let (x, y) = (q(a.shape.base())?, q(b.shape.base())?);
        let mut test = |c: &Q| {
            Four::new(
                chart,
                [
                    vec![sq(c)],
                    vec![d2.clone()],
                    a.square.clone(),
                    b.square.clone(),
                ],
            )
        };
        let sum = test(&(&x + &y));
        let diff = test(&(&x - &y));
        // Compare d/dt of two signed square roots, only when both
        // denominators are nonzero. A flat cylinder has no radical.
        let slope_test = chart.add(poly::minus(
            &poly::product(&poly::square(&a.derivative), &b.square),
            &poly::product(&poly::square(&b.derivative), &a.square),
        ));
        Ok(Self {
            sum,
            diff,
            sum_dir: sign(&(&x + &y)),
            diff_dir: sign(&(&x - &y)),
            slope_test,
            coaxial: d2.is_zero(),
            profiles,
        })
    }
    fn stationary(&self, row: &[Ordering], sides: [i8; 2], sum: bool) -> bool {
        let [a, b] = &self.profiles;
        let test =
            |c: &Section| matches!(c.shape, Profile::Round { .. }) && row[c.radius_id] == Equal;
        if test(a) || test(b) {
            return test(a) && test(b);
        }
        let dir = |c: &Section, s: i8| {
            if s < 0 {
                row[c.slope_id].reverse()
            } else {
                row[c.slope_id]
            }
        };
        let d1 = dir(a, sides[0]);
        let d2 = dir(b, if sum { sides[1] } else { -sides[1] });
        combine(d1, d2, || row[self.slope_test]) == Equal
    }
    pub(super) fn at(&self, row: &[Ordering], sides: [i8; 2]) -> State {
        let mut state = State::default();
        for (i, c) in self.profiles.iter().enumerate() {
            if !c.valid(row) {
                return state;
            }
            if row[c.radius_id] == Equal {
                match c.shape {
                    Profile::Round { major, .. } => {
                        state.zero |= 1 << i;
                        state.pole |= major == 0.;
                    }
                    Profile::Cone { .. } => {
                        state.zero |= 1 << i;
                        state.apex = true;
                    }
                    Profile::Cylinder { .. } => {}
                }
            }
        }
        let [u, v] = sides.map(direction);
        let outer = self.sum.sign(row, [self.sum_dir, Less, u, v]);
        let left = self
            .diff
            .sign(row, [self.diff_dir, Greater, u, v.reverse()]);
        let right = self.diff.sign(row, [self.diff_dir, Less, u, v.reverse()]);
        if outer == Less || left == Less || right == Greater {
            return state;
        }
        state.valid = true;
        if !self.coaxial {
            state.generator = if outer == Equal || right == Equal {
                1
            } else if left == Equal {
                -1
            } else {
                0
            };
        }
        // At the horizontal tangent plane of both meridians radial
        // lines need not be collinear for a double point.
        let both_horizontal = self
            .profiles
            .iter()
            .all(|c| matches!(c.shape, Profile::Round { .. }) && row[c.radius_id] == Equal);
        state.tangent = !state.apex
            && (both_horizontal
                || (self.coaxial || state.generator != 0)
                    && self.stationary(row, sides, outer == Equal));
        state
    }
}
