//! Inspect all 16 polynomial panels of the eight-edge qualification fan.
//! Each stdin line contains the two control counts followed by XYZ triples in row-major order.
use nurbs_core::{
    surface::{Surface, SurfaceEvaluator},
    surface_shape_operator::inspect_original_flat_pole,
};
use std::io::{self, Read};

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    assert_eq!(
        input.lines().count(),
        16,
        "expected the full eight-edge fan"
    );
    let mut shared_pole = None;
    let mut panels = Vec::new();
    let mut pole_limits = Vec::new();
    for (i, line) in input.lines().enumerate() {
        let mut tokens = line.split_whitespace();
        let mut size = || tokens.next().unwrap().parse::<usize>().unwrap();
        let (m, n) = (size(), size());
        let knots = |count| [vec![0.; count], vec![1.; count]].concat();
        let surface = Surface {
            periodic_u: false,
            periodic_v: false,
            degree_u: m - 1,
            degree_v: n - 1,
            knots_u: knots(m),
            knots_v: knots(n),
            weights: vec![vec![1.; n]; m],
            control_points: (0..m)
                .map(|_| {
                    (0..n)
                        .map(|_| {
                            (0..3)
                                .map(|_| tokens.next().unwrap().parse::<f64>().unwrap())
                                .collect()
                        })
                        .collect()
                })
                .collect(),
        };
        assert!(tokens.next().is_none());
        let radial = nurbs_intersect::transpose_surface(&surface);
        let inspection = inspect_original_flat_pole(&radial, true, 2, 1. / 256., 1024).unwrap();
        let certificate = inspection
            .certificate
            .unwrap_or_else(|| panic!("panel {i}: {}", inspection.report.reason));
        assert_eq!(
            *shared_pole.get_or_insert(certificate.pole()),
            certificate.pole()
        );
        pole_limits.push((
            certificate.normal(),
            certificate.band_normalized(),
            [
                certificate.spoke_coefficients(false).unwrap(),
                certificate.spoke_coefficients(true).unwrap(),
            ],
        ));
        let mut width = certificate.band_normalized();
        while (width * certificate.tensor_coefficient()).next_up() > 10. {
            width *= 0.5;
        }
        assert!(width > 0.);
        let mut evaluator = SurfaceEvaluator::new(&surface).unwrap();
        let mut peak = 0.0_f64;
        for a in 0..=256 {
            for b in 0..256 {
                let (k, h) = evaluator
                    .evaluate(f64::from(a) / 256., f64::from(b) / 256.)
                    .unwrap()
                    .curvatures()
                    .unwrap();
                peak = peak.max(h.abs() + (h * h - k).max(0.).sqrt());
            }
        }
        println!("{i} {width} {peak}");
        assert!(peak <= 10.);
        panels.push(surface);
    }
    for (i, left) in panels.iter().enumerate() {
        let right = &panels[(i + 1) % panels.len()];
        let (a, wa, ca) = pole_limits[i];
        let (b, wb, cb) = pole_limits[(i + 1) % panels.len()];
        assert_eq!(a, b, "inconsistent limiting spoke normals");
        let mut t = wa.min(wb);
        let normal = (ca[1][0] + cb[0][0]).next_up();
        let tensor = (ca[1][1] + cb[0][1]).next_up();
        while (((t * t).next_up()) * normal).next_up() > 1e-5 || (t * tensor).next_up() > 1e-4 {
            t *= 0.5;
        }
        assert!(t > 0.);
        println!("spoke pole band {i} {t}");
        inspect_spoke(i, left, right);
    }
}

fn inspect_spoke(i: usize, left: &Surface, right: &Surface) {
    use num_rational::BigRational as R;
    use num_traits::{Signed, ToPrimitive};
    use nurbs_core::surface_shape_operator::rectangle_bounds;
    // Degree elevation in exact rational arithmetic puts both boundary curves
    // in the same Bernstein basis, whose convex hull covers the entire spoke.
    let target = left.degree_v.max(right.degree_v);
    let coefficients = |row: &Vec<Vec<f64>>, axis: usize| {
        let mut p: Vec<R> = row
            .iter()
            .map(|point| R::from_float(point[axis]).unwrap())
            .collect();
        while p.len() <= target {
            let n = p.len();
            let old = p;
            p = vec![old[0].clone()];
            for j in 1..n {
                p.push(
                    (&old[j - 1] * R::from_integer(j.into())
                        + &old[j] * R::from_integer((n - j).into()))
                        / R::from_integer(n.into()),
                );
            }
            p.push(old[n - 1].clone());
        }
        p
    };
    let mut gap = R::from_integer(0.into());
    for axis in 0..3 {
        let a = coefficients(left.control_points.last().unwrap(), axis);
        let b = coefficients(&right.control_points[0], axis);
        gap += a
            .into_iter()
            .zip(b)
            .map(|(x, y)| (x - y).abs())
            .max()
            .unwrap();
    }
    assert!(gap < R::new(1.into(), 10_000_000.into()));
    let mut peak_normal = 0.0_f64;
    let mut peak_tensor = 0.0_f64;
    for j in 0..32 {
        let v = f64::from(j) / 32.;
        let bounds = |s: &Surface, u| rectangle_bounds(s, [[u, u], [v, v]], 1).unwrap().shape;
        let a = bounds(left, 1.);
        let b = bounds(right, 0.);
        let diff =
            |x: [f64; 2], y: [f64; 2]| ((x[0] - y[1]).abs().max((x[1] - y[0]).abs())).next_up();
        let mut normal = 0.0_f64;
        let mut tensor = 0.0_f64;
        for k in 0..3 {
            normal = (normal + diff(a.normal.unwrap()[k], b.normal.unwrap()[k])).next_up();
            for l in 0..3 {
                tensor =
                    (tensor + diff(a.tensor.unwrap()[k][l], b.tensor.unwrap()[k][l])).next_up();
            }
        }
        peak_normal = peak_normal.max(normal);
        peak_tensor = peak_tensor.max(tensor);
    }
    assert!(
        peak_normal <= 1e-5 && peak_tensor <= 1e-4,
        "spoke {i} exceeds the sampled G2 tolerances"
    );
    println!(
        "spoke {i} gap={} normal={peak_normal} tensor={peak_tensor}",
        gap.to_f64().unwrap()
    );
}
