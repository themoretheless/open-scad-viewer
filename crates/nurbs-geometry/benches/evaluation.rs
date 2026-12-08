//! cargo bench --manifest-path crates/Cargo.toml -p nurbs-geometry --bench evaluation
//!
//! Median wall time of point-only sampling versus full jet evaluation on fixed
//! fixtures. Plain `std::time` like the `nurbs-core` benches: `criterion` is
//! not in the shared lock file.
use nurbs_geometry::curve::{Curve, CurveEvaluator, CurveSampler};
use nurbs_geometry::surface::{Surface, SurfaceRefSampler};
use std::{hint::black_box, time::Instant};

const ROUNDS: usize = 7;
const SAMPLES: usize = 4096;

fn median(mut run: impl FnMut() -> f64) -> (f64, f64) {
    let mut digest = run();
    let mut times: Vec<f64> = (0..ROUNDS)
        .map(|_| {
            let start = Instant::now();
            digest += black_box(run());
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    (times[ROUNDS / 2], digest)
}

fn surface_fixture() -> Surface {
    Surface {
        degree_u: 3,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0., 0.17, 0.63, 1., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 0.31, 0.78, 1., 1., 1.],
        control_points: (0..6)
            .map(|i| {
                (0..5)
                    .map(|j| {
                        let x = i as f64;
                        let y = j as f64;
                        vec![
                            1000. + x + 0.07 * y * y,
                            -500. + y + 0.03 * x * y,
                            20. + (0.7 * x).sin() + (0.4 * y).cos(),
                        ]
                    })
                    .collect()
            })
            .collect(),
        weights: (0..6)
            .map(|i| {
                (0..5)
                    .map(|j| 0.5 + ((i * 7 + j * 3) % 11) as f64 * 0.25)
                    .collect()
            })
            .collect(),
        periodic_u: false,
        periodic_v: false,
    }
}

fn curve_fixture() -> Curve {
    Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 0.25, 0.5, 0.5, 0.75, 1., 1., 1., 1.],
        control_points: (0..8)
            .map(|i| vec![i as f64 * 0.7 - 1.2, (i * i) as f64 * 0.3, -2. + i as f64])
            .collect(),
        weights: vec![1., 0.7, 1.8, 0.5, 2.3, 0.9, 1.4, 1.],
        periodic: false,
    }
}

fn parameters() -> Vec<[f64; 2]> {
    let mut uv = Vec::with_capacity(SAMPLES);
    for j in 0..64 {
        for i in 0..64 {
            uv.push([(i as f64 + 0.37) / 64., (j as f64 + 0.61) / 64.]);
        }
    }
    uv
}

fn main() {
    let surface = surface_fixture();
    surface.validate().unwrap();
    let sampler = SurfaceRefSampler::new(&surface).unwrap();
    let uv = parameters();

    let (point_us, point_digest) = median(|| {
        let mut sum = 0.;
        for [u, v] in &uv {
            let p = sampler.point(*u, *v).unwrap();
            sum += p[0] + 2. * p[1] + 3. * p[2];
        }
        sum
    });
    let (jet_us, jet_digest) = median(|| {
        let mut sum = 0.;
        for [u, v] in &uv {
            let evaluation = sampler.evaluate(*u, *v).unwrap();
            let p = evaluation.point;
            sum += p[0] + 2. * p[1] + 3. * p[2];
        }
        sum
    });
    assert!((point_digest - jet_digest).abs() < 1e-6);

    let curve = curve_fixture();
    curve.validate().unwrap();
    let curve_sampler = CurveSampler::new(&curve).unwrap();
    let settings: Vec<f64> = (0..SAMPLES)
        .map(|i| ((i as u64 * 2654435761) % 1_000_003) as f64 / 1_000_003.)
        .collect();
    let (curve_point_us, curve_point_digest) = median(|| {
        let mut sum = 0.;
        for u in &settings {
            let p = curve_sampler.point3(*u).unwrap();
            sum += p[0] + 2. * p[1] + 3. * p[2];
        }
        sum
    });
    let (curve_jet_us, curve_jet_digest) = median(|| {
        let mut sum = 0.;
        for u in &settings {
            let evaluation = curve_sampler.evaluate(*u).unwrap();
            let p = evaluation.point;
            sum += p[0] + 2. * p[1] + 3. * p[2];
        }
        sum
    });
    assert!((curve_point_digest - curve_jet_digest).abs() < 1e-6);

    let (surface_evaluator_us, _) = {
        let mut evaluator = nurbs_geometry::surface::SurfaceEvaluator::new(&surface).unwrap();
        median(|| {
            let mut sum = 0.;
            for [u, v] in &uv {
                let evaluation = evaluator.evaluate(*u, *v).unwrap();
                let p = evaluation.point;
                sum += p[0] + 2. * p[1] + 3. * p[2];
            }
            sum
        })
    };
    let (curve_evaluator_us, curve_evaluator_digest) = {
        let mut evaluator = CurveEvaluator::new(&curve).unwrap();
        median(|| {
            let mut sum = 0.;
            for u in &settings {
                let evaluation = evaluator.evaluate(*u).unwrap();
                let p = &evaluation.point;
                sum += p[0] + 2. * p[1] + 3. * p[2];
            }
            sum
        })
    };
    assert!((curve_evaluator_digest - curve_jet_digest).abs() < 1e-6);
    println!(
        "surface point sampling: {point_us:8.1} us for {SAMPLES} points ({:.1} Msample/s), full jet: {jet_us:8.1} us ({:.1} Msample/s), speedup {:.2}x",
        SAMPLES as f64 / point_us,
        SAMPLES as f64 / jet_us,
        jet_us / point_us
    );
    println!(
        "curve point sampling:   {curve_point_us:8.1} us for {SAMPLES} points ({:.1} Msample/s), full jet: {curve_jet_us:8.1} us ({:.1} Msample/s), speedup {:.2}x",
        SAMPLES as f64 / curve_point_us,
        SAMPLES as f64 / curve_jet_us,
        curve_jet_us / curve_point_us
    );
    println!(
        "cached evaluators:      surface {surface_evaluator_us:8.1} us ({:.1} Msample/s), curve {curve_evaluator_us:8.1} us ({:.1} Msample/s)",
        SAMPLES as f64 / surface_evaluator_us,
        SAMPLES as f64 / curve_evaluator_us
    );
}
