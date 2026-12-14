use super::super::{Net, P, Q, Work, cross, dot, integer, sub};
use super::{Hull, axis, disjoint};

fn reference(a: &[P], b: &[P], n: &P) -> bool {
    let interval = |s: &[P]| {
        let projection = s.iter().map(|p| dot(p, n)).collect::<Vec<_>>();
        [
            projection.iter().min().unwrap().clone(),
            projection.iter().max().unwrap().clone(),
        ]
    };
    let [l, r] = interval(a);
    let [s, t] = interval(b);
    r < s || t < l
}

#[test]
fn integer_axes_match_exact_projection_on_mixed_denominators_and_ties() {
    let cloud = |offset: i64| {
        (1..=7)
            .map(|i| {
                std::array::from_fn(|k| {
                    let j = i + (k as i64) * 3;
                    Q::new((offset * (j + 1) + (j * j) % 11 - 6).into(), (j + 1).into())
                })
            })
            .collect::<Vec<P>>()
    };
    let a = cloud(0);
    let sa = a.iter().map(axis::Point::new).collect::<Vec<_>>();
    for offset in [-17, -4, -1, 0, 1, 2, 17] {
        let mut b = cloud(offset);
        if offset == -4 {
            b[3] = a[3].clone();
        }
        if offset == 17 {
            b[2][1] += Q::from_float(f64::from_bits(1)).unwrap();
        }
        let sb = b.iter().map(axis::Point::new).collect::<Vec<_>>();
        for i in 0..a.len() {
            for j in 0..b.len() {
                let u = sub(&a[i], &a[0]);
                let v = sub(&b[j], &b[0]);
                let iu = sa[i].sub(&sa[0]);
                let iv = sb[j].sub(&sb[0]);
                let expected = reference(&a, &b, &cross(&u, &v));
                let axis = axis::cross(&iu, &iv);
                assert_eq!(axis::separates(&sa, &sb, &axis), expected);
                assert_eq!(axis::separates(&sb, &sa, &axis), expected);
            }
        }
    }
}

#[test]
fn positive_gap_separates_touching_and_swept_intersection_do_not() {
    let net = |z: i64| -> Net {
        let point = |x, y, w| [integer(x * w), integer(y * w), integer(z * w), integer(w)];
        vec![vec![point(0, 0, 1), point(1, 0, 3)], vec![point(0, 1, 7)]]
    };
    let lower = [net(0), net(1)];
    let upper = [net(2), net(3)];
    let touch = [net(1), net(2)];
    let crossing = [net(2), net(-1)];
    let left = Hull::new(&lower);
    let mut budget = Work::default();
    assert!(disjoint(&left, &Hull::new(&upper), 0, &mut budget).unwrap());
    assert_eq!(budget.0, 1);
    assert!(!disjoint(&left, &Hull::new(&touch), 0, &mut budget).unwrap());
    assert!(!disjoint(&left, &Hull::new(&crossing), 0, &mut budget).unwrap());
    assert!(disjoint(&left, &Hull::new(&upper), 0, &mut Work(4_000_000)).is_err());
}
