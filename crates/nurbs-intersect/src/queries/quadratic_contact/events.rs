//! A closed-interval sign table, including roots on chart edges. In
//! particular, do not infer incidence by testing the rounded root in [0,1].
use super::*;
mod radical;
use std::cmp::Ordering;

#[derive(Clone, Copy)]
struct Range(usize, usize);
impl Range {
    fn contains(self, row: &[Ordering]) -> bool {
        // y=N/A is in the unit interval iff N and N-A have opposite
        // signs or one is zero. A shared zero is excluded before use.
        let (p, r) = (row[self.0], row[self.1]);
        p.is_eq() || r.is_eq() || p != r
    }
    fn attached(self, m: &Marks, k: usize) -> bool {
        (k > 0 && self.contains(&m.spans[k - 1]))
            || (k < m.spans.len() && self.contains(&m.spans[k]))
    }
}

/// Exact incidence in the normalized scalar equation (x free, y solved).
/// Rank counts all distinct open-edge roots, including roots incident to an
/// arc. Adjacent charts can agree on the rank without rounding either root.
pub(super) enum Location {
    Interior,
    FixedX { side: usize, y: Q },
    FixedY { side: usize, rank: usize },
}
pub(super) struct Classified {
    pub section: QuadraticSection,
    pub locations: Vec<Location>,
}

pub(super) fn resolve(
    axis: usize,
    eq: equation::Equation,
    storage: storage::Storage,
    options: Options,
    used: usize,
) -> Result<Option<Classified>> {
    let mut chart = Chart::default();
    chart.add(vec![Q::zero(), Q::one()]);
    chart.add(vec![-Q::one(), Q::one()]);
    let d = chart.add(eq.discriminant.clone());
    let a = equation::power(eq.den.clone());
    let mut ranges = Vec::new();
    for law in &eq.laws {
        ranges.push(Range(
            chart.add(law.num.clone()),
            chart.add(law.top.clone()),
        ));
    }
    let radicals = eq
        .laws
        .is_empty()
        .then(|| radical::Signs::new(&mut chart, &eq, &a, d));
    let remaining = Options {
        max_boxes: options.max_boxes - used,
        ..options
    };
    let Some(m) = chart.isolate([Q::zero(), Q::one()], remaining)? else {
        return Ok(None);
    };
    if m.coordinates.len() < 2
        || !m.coordinates[0].is_zero()
        || !m.coordinates.last().is_some_and(One::is_one)
    {
        return Ok(None);
    }
    // A simultaneous zero is an entire ruling, not an isolated graph
    // endpoint. The tensor and univariate section routes own this case.
    if ranges.iter().any(|r| {
        m.vertices
            .iter()
            .chain(&m.spans)
            .any(|row| row[r.0].is_eq() && row[r.1].is_eq())
    }) {
        return Ok(None);
    }
    let rim = m
        .vertices
        .iter()
        .map(|row| {
            if let Some(s) = &radicals {
                s.rim(row)
            } else {
                [
                    ranges.iter().any(|r| row[r.0].is_eq()),
                    ranges.iter().any(|r| row[r.1].is_eq()),
                ]
            }
        })
        .collect();
    let mut result = Builder {
        rim,
        locations: Vec::new(),
        storage,
        options,
        eq: &eq,
        den_power: a,
        out: QuadraticSection {
            axis,
            boxes_visited: used + m.work,
            points: vec![],
            branches: vec![],
        },
    };
    if let Some(census) = radicals {
        if census.resolve(&mut result, &m).is_none() {
            return Ok(None);
        }
    } else {
        for (index, (law, range)) in eq.laws.iter().zip(&ranges).enumerate() {
            for (i, row) in m.vertices.iter().enumerate() {
                if range.contains(row) && !range.attached(&m, i) {
                    // At a double root both factors are the same point. If
                    // either is incident to an arc, the point belongs to it.
                    let double = row[d].is_eq();
                    if double && (index > 0 || ranges.iter().any(|r| r.attached(&m, i))) {
                        continue;
                    }
                    let order = (if double { 2 } else { 1 }).max(law.multiplicity);
                    if result
                        .point(
                            &m,
                            i,
                            &law.num,
                            &law.controls,
                            order,
                            [range.0, range.1].iter().position(|&k| row[k].is_eq()),
                        )
                        .is_none()
                    {
                        return Ok(None);
                    }
                }
            }
            for (i, row) in m.spans.iter().enumerate() {
                if !range.contains(row) {
                    continue;
                }
                let error = radius(&m, i).max(radius(&m, i + 1));
                if result
                    .arc(law, &m.coordinates[i], &m.coordinates[i + 1], &error, 0)
                    .is_none()
                {
                    return Ok(None);
                }
            }
        }
    }
    Ok(Some(Classified {
        section: result.out,
        locations: result.locations,
    }))
}

fn radius(m: &Marks, i: usize) -> Q {
    &m.coordinates[i] - &m.bounds[i][0]
}

struct Builder<'a> {
    storage: storage::Storage,
    options: Options,
    eq: &'a equation::Equation,
    den_power: Poly,
    out: QuadraticSection,
    rim: Vec<[bool; 2]>,
    locations: Vec<Location>,
}
impl Builder<'_> {
    fn charge(&mut self) -> Option<()> {
        if self.out.boxes_visited >= self.options.max_boxes
            || self.out.branches.len() + self.out.points.len() >= 1024
        {
            return None;
        }
        self.out.boxes_visited += 1;
        Some(())
    }
    // For an exact y=N(x)/A(x) in [0,1] and the corresponding rounded
    // clock t, y-N(t)/A(t) = ((N(x)-N(t))-y(A(x)-A(t)))/A(t).
    fn speed(&self, controls: &[Q], minimum: &Q) -> Q {
        Q::one().max((equation::speed(&self.eq.den) + equation::speed(controls)) / minimum)
    }
    fn point(
        &mut self,
        m: &Marks,
        i: usize,
        num: &[Q],
        controls: &[Q],
        multiplicity: u32,
        edge: Option<usize>,
    ) -> Option<()> {
        self.charge()?;
        let x = &m.coordinates[i];
        let w = value(&self.den_power, x);
        if w.is_zero() {
            return None;
        }
        let clock = radius(m, i) * self.speed(controls, &w.abs());
        let a = w.abs();
        let pole = [x * &a, value(num, x) * w.signum(), a];
        let p = self
            .storage
            .materialize(vec![pole], clock, self.out.axis, multiplicity)?;
        let uv = |c: Curve| [c.control_points[0][0], c.control_points[0][1]];
        let first = uv(p.first);
        let second = p.second.map(uv);
        if self
            .out
            .points
            .iter()
            .any(|q| q.first == first || (second.is_some() && q.second == second))
        {
            return None;
        }
        let location = if x.is_zero() || x.is_one() {
            Location::FixedX {
                side: usize::from(x.is_one()),
                y: value(num, x) / w,
            }
        } else if let Some(side) = edge {
            let rank = self.rim[1..i].iter().filter(|flags| flags[side]).count();
            Location::FixedY { side, rank }
        } else {
            Location::Interior
        };
        self.locations.push(location);
        self.out.points.push(QuadraticPoint {
            first,
            second,
            multiplicity,
            uv_error_upper: p.uv_error_upper,
            image_error_upper: p.image_error_upper,
        });
        Some(())
    }
    fn arc(&mut self, law: &Law, lo: &Q, hi: &Q, error: &Q, depth: usize) -> Option<()> {
        self.charge()?;
        let mut poles = storage::curve(&self.eq.den, &law.controls, lo, hi);
        // Homogeneous degree elevation multiplies every weight by n+1.
        // Restore that scale before bounding the error in chart coordinates.
        // Subdivide if the retained Bernstein hull still straddles zero.
        if poles.iter().all(|h| h[2].is_negative()) {
            for h in &mut poles {
                for x in h {
                    *x = -&*x;
                }
            }
        }
        let lower = poles.iter().map(|h| &h[2]).min()? / Q::from_integer(self.eq.den.len().into());
        if lower.is_positive()
            && let Some(group) = self.storage.materialize(
                poles,
                error * self.speed(&law.controls, &lower),
                self.out.axis,
                law.multiplicity,
            )
        {
            let valid = |c: &Curve| {
                c.validate().is_ok() && c.control_points.first() != c.control_points.last()
            };
            if !valid(&group.first) || group.second.as_ref().is_some_and(|c| !valid(c)) {
                return None;
            }
            if self
                .out
                .branches
                .iter()
                .any(|b| b.first == group.first || (b.second.is_some() && b.second == group.second))
            {
                return None;
            }
            self.out.branches.push(group);
            return Some(());
        }
        // Clipping a curve to the square does not clip its control polygon.
        // A split can bring its Bernstein hull into the square. Never accept
        // a large clamp, even on a very short subarc.
        if depth >= self.options.max_depth.min(12) {
            return None;
        }
        let mid = (lo + hi) / Q::from_integer(2.into());
        self.arc(law, lo, &mid, error, depth + 1)?;
        self.arc(law, &mid, hi, error, depth + 1)
    }
}
