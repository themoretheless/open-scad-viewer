use num_rational::BigRational as Q;
use num_traits::Zero;

pub(super) type Point = [Q; 2];

pub(super) fn hull(mut points: Vec<Point>) -> Vec<Point> {
    points.sort();
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let orientation = |o: &Point, a: &Point, b: &Point| {
        (&a[0] - &o[0]) * (&b[1] - &o[1]) - (&a[1] - &o[1]) * (&b[0] - &o[0])
    };
    let mut result = Vec::new();
    for order in [
        points.iter().collect::<Vec<_>>(),
        points.iter().rev().collect(),
    ] {
        let base = result.len();
        for p in order {
            while result.len() >= base + 2
                && orientation(&result[result.len() - 2], &result[result.len() - 1], p) <= Q::zero()
            {
                result.pop();
            }
            result.push(p.clone());
        }
        result.pop();
    }
    result
}

pub(super) fn strictly_separated(a: &[Point], b: &[Point]) -> bool {
    let separated_on = |axis: Point| {
        let projection = |p: &Point| &axis[0] * &p[0] + &axis[1] * &p[1];
        let extent = |points: &[Point]| {
            let first = projection(&points[0]);
            points
                .iter()
                .skip(1)
                .fold([first.clone(), first], |[lo, hi], point| {
                    let value = projection(point);
                    [lo.min(value.clone()), hi.max(value)]
                })
        };
        let [a0, a1] = extent(a);
        let [b0, b1] = extent(b);
        a1 < b0 || b1 < a0
    };
    let zero = Q::zero();
    let one = Q::from_integer(1.into());
    separated_on([one.clone(), zero.clone()])
        || separated_on([zero, one])
        || [a, b].into_iter().any(|hull| {
            hull.iter()
                .zip(hull.iter().cycle().skip(1))
                .any(|(p, q)| separated_on([&p[1] - &q[1], &q[0] - &p[0]]))
        })
}
