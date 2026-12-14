//! Known factorizations provide independent exact root counts and locations.
use num_bigint::BigInt;
use num_rational::BigRational as Q;
use num_traits::{One, Zero};
use nurbs_core::ss_intersection::{
    QualifiedSsAlgebraicClock as Clock, QualifiedSsAlgebraicRootCensus as Census,
    SsAlgebraicClockLimits as Limits,
};

fn q(a: i64, b: i64) -> Q {
    Q::new(a.into(), b.into())
}
fn product(roots: &[(Q, usize)], scale: Q) -> Vec<Q> {
    let mut p = vec![scale];
    for (root, n) in roots {
        for _ in 0..*n {
            let mut next = vec![Q::zero(); p.len() + 1];
            for (i, c) in p.iter().enumerate() {
                next[i] -= root * c;
                next[i + 1] += c;
            }
            p = next;
        }
    }
    p
}

#[test]
fn sign_and_content_preserve_multiple_roots_at_every_cut() {
    let roots = [
        (q(-2, 1), 1),
        (q(-1, 2), 2),
        (Q::zero(), 3),
        (q(1, 3), 4),
        (q(5, 7), 2),
        (Q::one(), 2),
        (q(2, 1), 1),
    ];
    let mut previous = None;
    for scale in [q(1, 1), q(-1, 1), q(-7, 13), q(17, 23)] {
        let p = product(&roots, scale);
        let census = Census::isolate(p.clone(), [q(-2, 1), q(2, 1)], Default::default()).unwrap();
        assert_eq!(census.roots().len(), roots.len());
        assert_eq!(census.polynomial(), p);
        census.reverify().unwrap();
        for (clock, (root, _)) in census.roots().iter().zip(&roots) {
            clock.reverify().unwrap();
            assert!(clock.equals_rational(root, Limits::default()).unwrap().0);
            let [lo, hi] = clock.enclose(80, Limits::default()).unwrap().bounds;
            assert!(lo <= *root && *root <= hi);
            assert!(hi - lo <= Q::new(1.into(), BigInt::one() << 78));
        }
        if let Some(other) = previous.take() {
            let other: Census = other;
            for (a, b) in census.roots().iter().zip(other.roots()) {
                assert!(a.equals_clock(b, Limits::default()).unwrap().0);
            }
        }
        previous = Some(census);
    }
}

#[test]
fn repeated_irrational_contacts_keep_an_exact_bracket_on_both_sides() {
    // -(7x^2 - 2)^4
    let p = vec![
        q(-16, 1),
        Q::zero(),
        q(224, 1),
        Q::zero(),
        q(-1176, 1),
        Q::zero(),
        q(2744, 1),
        Q::zero(),
        q(-2401, 1),
    ];
    let c = Census::isolate(p, [q(-1, 1), q(1, 1)], Default::default()).unwrap();
    assert_eq!(c.roots().len(), 2);
    for (i, clock) in c.roots().iter().enumerate() {
        let [mut a, mut b] = clock.enclose(96, Limits::default()).unwrap().bounds;
        if i == 0 {
            [a, b] = [-b, -a];
        }
        assert!(&a * &a < q(2, 7) && &b * &b > q(2, 7));
        assert!(b - a <= Q::new(1.into(), BigInt::one() << 95));
    }
}

#[test]
fn explicit_work_and_bit_limits_still_stop_integer_refinement() {
    let clock = Clock::qualify(
        vec![q(-1, 3), q(0, 1), q(2, 7)],
        [q(1, 1), q(2, 1)],
        Limits::default(),
    )
    .unwrap();
    for limits in [
        Limits {
            max_operations: 12,
            ..Limits::default()
        },
        Limits {
            max_coefficient_bits: 64,
            ..Limits::default()
        },
    ] {
        let err = clock.enclose(120, limits).unwrap_err();
        assert_eq!(err.code, "NURBS_RESOURCE_LIMIT");
    }
}
