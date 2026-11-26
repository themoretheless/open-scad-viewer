//! Exact collapsed source-boundary strata and denominator-safe saturation.
//! A source pole proof alone is not proof that the other support meets it.
use super::polynomial::SparseSsPolynomial;
use super::*;
#[derive(Clone, Debug)]
pub struct QualifiedSsPoleStratum {
    original: QualifiedOriginalSsIdeal,
    support: usize,
    axis: usize,
    shore: usize,
    point: [Q; 3],
    limits: ExactSsAlgebraLimits,
    work: usize,
}
impl QualifiedSsPoleStratum {
    pub fn original(&self) -> &QualifiedOriginalSsIdeal {
        &self.original
    }
    pub fn support(&self) -> usize {
        self.support
    }
    pub fn axis(&self) -> usize {
        self.axis
    }
    pub fn shore(&self) -> usize {
        self.shore
    }
    pub fn point(&self) -> &[Q; 3] {
        &self.point
    }
    pub fn work(&self) -> usize {
        self.work
    }
    pub fn reverify(&self) -> Result<()> {
        self.original.reverify()?;
        let fresh = qualify_ss_pole_stratum(
            &self.original,
            self.support,
            self.axis,
            self.shore,
            self.limits,
        )?;
        check(
            self.point == fresh.point && self.work == fresh.work,
            "Original source pole boundary or its constant world image changed",
        )
    }
}
fn specialize(
    p: &ExactSsPolynomial,
    axis: usize,
    value: &Q,
    w: &mut Work,
) -> Result<ExactSsPolynomial> {
    let mut out = ExactSsPolynomial::default();
    for (e, c) in &p.terms {
        let mut coefficient = c.clone();
        for _ in 0..e[axis] {
            w.charge()?;
            coefficient *= value;
            w.coefficient(&coefficient)?;
        }
        let mut exponent = *e;
        exponent[axis] = 0;
        out.insert(exponent, coefficient, w)?;
    }
    Ok(out)
}
/// Prove that the complete closed shore of this ORIGINAL knot patch is one
/// exact world point. Arbitrary rational bases and weights are permitted.
/// Neither source regularity at the point nor SS-contact presence is asserted.
pub fn qualify_ss_pole_stratum(
    original: &QualifiedOriginalSsIdeal,
    support: usize,
    axis: usize,
    shore: usize,
    limits: ExactSsAlgebraLimits,
) -> Result<QualifiedSsPoleStratum> {
    validate_limits(limits)?;
    check(
        support < 2 && axis < 2 && shore < 2,
        "Invalid original SS pole shore",
    )?;
    let mut w = Work { used: 0, limits };
    let coordinate = 2 * support + axis;
    let value = Q::from_integer(shore.into());
    let mut origin = std::array::from_fn(|_| Q::zero());
    origin[coordinate] = value.clone();
    let h = &original.homogeneous[support];
    let weight = h[3].evaluate(&origin);
    check(
        weight > Q::zero(),
        "Original pole reference denominator is not positive",
    )?;
    let point: [Q; 3] = std::array::from_fn(|k| h[k].evaluate(&origin) / &weight);
    for k in 0..3 {
        w.coefficient(&point[k])?;
        let expected = h[3].scale_monomial([0; 4], &point[k], &mut w)?;
        let difference = h[k].subtract(&expected, &mut w)?;
        check(
            specialize(&difference, coordinate, &value, &mut w)?.is_zero(),
            "Original source shore is not one world point",
        )?;
    }
    Ok(QualifiedSsPoleStratum {
        original: original.clone(),
        support,
        axis,
        shore,
        point,
        limits,
        work: w.used,
    })
}
#[derive(Clone, Debug)]
pub struct QualifiedSsPoleSaturation {
    original: QualifiedSsDeflatedSystem,
    pole: QualifiedSsPoleStratum,
    equations: Vec<ExactSsPolynomial>,
    limits: ExactSsGroebnerLimits,
    work: usize,
    pairs: usize,
}
impl QualifiedSsPoleSaturation {
    pub fn original(&self) -> &QualifiedSsDeflatedSystem {
        &self.original
    }
    pub fn pole(&self) -> &QualifiedSsPoleStratum {
        &self.pole
    }
    pub fn equations(&self) -> &[ExactSsPolynomial] {
        &self.equations
    }
    pub fn work(&self) -> usize {
        self.work
    }
    pub fn pairs(&self) -> usize {
        self.pairs
    }
    /// All normalized rational points on the saturated pole shore, when
    /// exact triangular elimination exhausts the unit box. These are candidate
    /// limits of real branches; existence requires a separate radial proof.
    pub fn rational_shore_points(&self, limits: ExactSsAlgebraLimits) -> Result<Option<Vec<[Q; 4]>>> {
        validate_limits(limits)?;
        let mut work = Work { used: 0, limits };
        let basis = self.shore_basis(&mut work)?;
        rank_strata::rational_points(&basis, &mut work)
    }

    pub(super) fn shore_boxes(&self, limits: ExactSsAlgebraLimits) -> Result<Vec<[[Q; 2]; 4]>> {
        validate_limits(limits)?;
        let mut work = Work { used: 0, limits };
        let basis = self.shore_basis(&mut work)?;
        if let Some(points) = rank_strata::rational_points(&basis, &mut work)? {
            return Ok(points.into_iter().map(|p| p.map(|x| [x.clone(), x])).collect());
        }
        triangular_shore_boxes(&basis, &mut work)
    }

    fn shore_basis(&self, work: &mut Work) -> Result<Vec<ExactSsPolynomial>> {
        let axis = 2 * self.pole.support + self.pole.axis;
        let mut exponent = [0; 4];
        exponent[axis] = 1;
        let mut shore = division::constant(-Q::from_integer(self.pole.shore.into()));
        shore.insert(exponent, Q::one(), work)?;
        let mut equations = self.equations.clone();
        equations.push(shore);
        let (basis, _) = groebner::basis_for(&equations, self.limits.variable_order,
            self.limits.max_pairs, self.limits.max_basis, work)?;
        Ok(basis)
    }

    pub fn proves_no_off_pole_roots(&self) -> bool {
        self.equations
            .iter()
            .any(|p| p.terms.len() == 1 && p.terms.contains_key(&[0; 4]))
    }
    pub fn reverify(&self) -> Result<()> {
        self.original.reverify()?;
        self.pole.reverify()?;
        let fresh = qualify_ss_pole_saturation(&self.original, &self.pole, self.limits)?;
        check(
            self.equations == fresh.equations
                && self.work == fresh.work
                && self.pairs == fresh.pairs,
            "Original pole localization or limiting SS ideal changed",
        )
    }
}
/// Eliminate z from {source-equivalent SS equations, 1-z*r*W1*W2}.
/// Exact positive original denominators make localization root-equivalent off
/// the proved pole shore. The reduced system describes the algebraic closure
/// of off-pole branches; real-root/physical presence still requires native
/// root admission. The original pole stratum remains a separate obligation.
pub fn qualify_ss_pole_saturation(
    original: &QualifiedSsDeflatedSystem,
    pole: &QualifiedSsPoleStratum,
    limits: ExactSsGroebnerLimits,
) -> Result<QualifiedSsPoleSaturation> {
    validate_limits(limits.algebra)?;
    let mut order = limits.variable_order;
    order.sort();
    check(
        order == [0, 1, 2, 3]
            && (1..=65536).contains(&limits.max_pairs)
            && (1..=256).contains(&limits.max_basis),
        "Invalid source pole elimination work",
    )?;
    let ideal = original.original().original();
    check(
        ideal.spans == pole.original.spans
            && ideal.source.first() == pole.original.source.first()
            && ideal.source.second() == pole.original.source.second()
            && ideal.homogeneous == pole.original.homogeneous,
        "Pole stratum belongs to different original SS carriers or spans",
    )?;
    let mut w = Work {
        used: 0,
        limits: limits.algebra,
    };
    let mut coordinate = ExactSsPolynomial::default();
    let mut e = [0; 4];
    e[2 * pole.support + pole.axis] = 1;
    coordinate.insert(e, Q::one(), &mut w)?;
    coordinate.insert([0; 4], -Q::from_integer(pole.shore.into()), &mut w)?;
    let multiplier = coordinate
        .product(&ideal.homogeneous[0][3], &mut w)?
        .product(&ideal.homogeneous[1][3], &mut w)?;
    let mut input: Vec<SparseSsPolynomial<5>> = original
        .equations()
        .iter()
        .map(|p| SparseSsPolynomial {
            terms: p
                .terms
                .iter()
                .map(|(e, c)| ([e[0], e[1], e[2], e[3], 0], c.clone()))
                .collect(),
        })
        .collect();
    let mut inverse = SparseSsPolynomial::<5>::default();
    inverse.insert([0; 5], Q::one(), &mut w)?;
    for (e, c) in multiplier.terms {
        inverse.insert([e[0], e[1], e[2], e[3], 1], -c, &mut w)?;
    }
    input.push(inverse);
    let variable_order = [
        4,
        limits.variable_order[0],
        limits.variable_order[1],
        limits.variable_order[2],
        limits.variable_order[3],
    ];
    let (basis, pairs) = groebner::basis_for(
        &input,
        variable_order,
        limits.max_pairs,
        limits.max_basis,
        &mut w,
    )?;
    let equations = basis
        .into_iter()
        .filter(|p| p.terms.keys().all(|e| e[4] == 0))
        .map(|p| ExactSsPolynomial {
            terms: p
                .terms
                .into_iter()
                .map(|(e, c)| ([e[0], e[1], e[2], e[3]], c))
                .collect(),
        })
        .collect();
    Ok(QualifiedSsPoleSaturation {
        original: original.clone(),
        pole: pole.clone(),
        equations,
        limits,
        work: w.used,
        pairs,
    })
}

fn triangular_shore_boxes(basis: &[ExactSsPolynomial], work: &mut Work) -> Result<Vec<[[Q; 2]; 4]>> {
    use crate::ss_intersection::{QualifiedSsAlgebraicRootCensus, SsAlgebraicRootCensusLimits};
    let limits = work.limits;
    let mut axes = [false; 4];
    let mut boxes = vec![std::array::from_fn(|_| [Q::zero(), Q::one()])];
    let mut dependent = Vec::new();
    for f in basis {
        let vars: Vec<_> = (0..4).filter(|&k| f.terms.keys().any(|e| e[k] != 0)).collect();
        let [axis] = vars.as_slice() else { dependent.push(f); continue; };
        check(!axes[*axis], "Multiple constraints on algebraic shore axis")?;
        axes[*axis] = true;
        let degree = f.terms.keys().map(|e| e[*axis]).max().unwrap();
        let mut policy = SsAlgebraicRootCensusLimits::default();
        policy.clock.max_coefficient_bits = policy.clock.max_coefficient_bits.min(limits.max_coefficient_bits);
        check(degree <= policy.clock.max_degree, "Pole shore polynomial exceeds root isolation degree limit")?;
        let mut coefficients = vec![Q::zero(); degree + 1];
        for (e, c) in &f.terms { coefficients[e[*axis]] = c.clone(); }
        policy.clock.max_operations = policy.clock.max_operations.min(limits.max_work - work.used);
        let census = QualifiedSsAlgebraicRootCensus::isolate(coefficients, [Q::zero(), Q::one()], policy)?;
        work.used += census.work();
        let mut intervals = Vec::new();
        for root in census.roots() {
            policy.clock.max_operations = policy.clock.max_operations.min(limits.max_work - work.used);
            let enclosure = root.enclose(32, policy.clock)?;
            work.used += enclosure.operations;
            intervals.push(enclosure.bounds);
        }
        check(boxes.len() * intervals.len() <= 256, "Pole shore box count exceeds allowance")?;
        let mut next = Vec::new();
        for b in &boxes {
            for interval in &intervals {
                let mut child = b.clone();
                child[*axis] = interval.clone();
                next.push(child);
            }
        }
        boxes = next;
    }
    while !dependent.is_empty() {
        let (index, axis) = dependent.iter().enumerate().find_map(|(i, f)| {
            let mut unknown = (0..4).filter(|&k| !axes[k] && f.terms.keys().any(|e| e[k] != 0));
            let axis = unknown.next()?;
            (unknown.next().is_none() && f.terms.keys().all(|e| e[axis] <= 1)).then_some((i, axis))
        }).ok_or_else(|| crate::input("Unresolved coupled pole shore equations"))?;
        let f = dependent.swap_remove(index);
        let mut retained = Vec::new();
        for mut b in boxes {
            // A*x+B=0 has exactly one x over each previously isolated point
            // only when the interval enclosing A excludes zero.
            let mut divisor = [Q::zero(), Q::zero()];
            let mut numerator = [Q::zero(), Q::zero()];
            for (e, c) in &f.terms {
                let (factor, range) = if e[axis] == 1 { (c.clone(), &mut divisor) }
                    else { (-c, &mut numerator) };
                let mut term = [factor.clone(), factor.clone()];
                for k in 0..4 {
                    if k == axis { continue; }
                    for _ in 0..e[k] {
                        work.charge()?;
                        for end in 0..2 {
                            term[end] *= &b[k][if factor < Q::zero() { 1-end } else { end }];
                            work.coefficient(&term[end])?;
                        }
                    }
                }
                for end in 0..2 {
                    work.charge()?;
                    range[end] += &term[end];
                    work.coefficient(&range[end])?;
                }
            }
            check(divisor[1] < Q::zero() || divisor[0] > Q::zero(),
                "Dependent pole coordinate divisor may vanish")?;
            let mut quotients = Vec::with_capacity(4);
            for n in &numerator {
                for d in &divisor {
                    work.charge()?;
                    let q = n / d;
                    work.coefficient(&q)?;
                    quotients.push(q);
                }
            }
            quotients.sort();
            let range = [quotients[0].clone(), quotients[3].clone()];
            if range[1] < Q::zero() || range[0] > Q::one() { continue; }
            check(range[0] >= Q::zero() && range[1] <= Q::one(),
                "Dependent pole coordinate straddles chart boundary")?;
            b[axis] = range;
            retained.push(b);
        }
        boxes = retained;
        axes[axis] = true;
    }
    check(axes.into_iter().all(|known| known), "Pole shore is not isolated")?;
    Ok(boxes)
}

#[cfg(test)]
mod shore_tests {
    use super::*;

    #[test]
    fn triangular_roots_keep_their_dependent_coordinates() {
        let mut work = Work { used: 0, limits: Default::default() };
        let mut poly = |terms: &[([usize; 4], i32)]| {
            let mut p = ExactSsPolynomial::default();
            for &(e, n) in terms { p.insert(e, Q::from_integer(n.into()), &mut work).unwrap(); }
            p
        };
        // 8u²-8u+1=0, v=1-u, s=v², t=0.
        let basis = [
            poly(&[([0,0,1,0], 1), ([0,2,0,0], -1)]),
            poly(&[([0,1,0,0], 1), ([1,0,0,0], 1), ([0;4], -1)]),
            poly(&[([2,0,0,0], 8), ([1,0,0,0], -8), ([0;4], 1)]),
            poly(&[([0,0,0,1], 1)]),
        ];
        let mut boxes = triangular_shore_boxes(&basis, &mut work).unwrap();
        boxes.sort_by(|a,b| a[0][0].cmp(&b[0][0]));
        assert_eq!(boxes.len(), 2);
        for b in boxes {
            assert_eq!(b[1], [Q::one()-&b[0][1], Q::one()-&b[0][0]]);
            assert_eq!(b[2], [&b[1][0]*&b[1][0], &b[1][1]*&b[1][1]]);
            assert!(b[0][1] < b[1][0] || b[1][1] < b[0][0]);
        }
    }
    #[test]
    fn variable_divisor_is_checked_for_each_root() {
        let mut work = Work { used: 0, limits: Default::default() };
        let mut make = |terms: &[([usize;4], i32)]| {
            let mut p = ExactSsPolynomial::default();
            for &(e,c) in terms { p.insert(e,Q::from_integer(c.into()),&mut work).unwrap(); }
            p
        };
        let mut basis = vec![
            make(&[([2,0,0,0],8), ([1,0,0,0],-8), ([0;4],1)]),
            make(&[([1,1,0,0],-1), ([0,1,0,0],-1), ([0;4],1)]),
            make(&[([0,0,1,0],1)]), make(&[([0,0,0,1],1)]),
        ];
        let singular = make(&[([2,1,0,0],8), ([1,1,0,0],-8), ([0,1,0,0],1)]);
        let boxes = triangular_shore_boxes(&basis, &mut work).unwrap();
        assert_eq!(boxes.len(),2);
        for b in boxes {
            assert_eq!(b[1], [Q::one() / (Q::one()+&b[0][1]), Q::one() / (Q::one()+&b[0][0])]);
        }
        basis[1] = singular;
        assert!(triangular_shore_boxes(&basis, &mut work).is_err());
    }

}
