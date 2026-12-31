//! Two faces that meet in several separate curves (G-02): one runs over the seam of a
//! ring, another is a short piece at the corner of the block.
use brep_core::{Model, analysis, boolean, cuboid, solid_audit, torus, transform};

const RING: f64 = 10.;
const TUBE: f64 = 3.;

fn volume(model: &Model) -> f64 {
    let all = analysis::mass_properties(model, 1e-8, 1_000_000).unwrap();
    all.signed_volume_mm3
}

/// The ring turned about its own axis, which moves its seam and changes nothing else.
fn ring(turn: f64) -> Model {
    let (s, c) = turn.sin_cos();
    let rows = [
        [c, -s, 0., 0.],
        [s, c, 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    transform::affine(&torus(RING, TUBE).unwrap(), rows).unwrap()
}

/// Material of the ring over a rectangle of the plane and under a height, by strips.
fn material([x, y]: [[f64; 2]; 2], top: f64) -> f64 {
    const STEPS: usize = 3000;
    let step = [x, y].map(|[a, b]| (b - a) / STEPS as f64);
    let mut sum = 0.;
    for i in 0..STEPS {
        for j in 0..STEPS {
            let p = x[0] + (i as f64 + 0.5) * step[0];
            let q = y[0] + (j as f64 + 0.5) * step[1];
            let half = TUBE * TUBE - (p.hypot(q) - RING).powi(2);
            if half > 0. {
                let half = half.sqrt();
                sum += (top.min(half) + half).max(0.);
            }
        }
    }
    sum * step[0] * step[1]
}

/// Lengths of the edges between the ring and the block, in order.
fn seams(model: &Model) -> Vec<f64> {
    let mut all: Vec<f64> = (model.edges.iter())
        .filter(|e| !e.degenerate && e.curve.degree > 1)
        .map(|e| {
            let at = |i: usize| {
                let [a, b] = e.curve.domain();
                e.curve
                    .evaluate((a + (b - a) * i as f64 / 400.).min(b))
                    .unwrap()
                    .point
            };
            (0..400)
                .map(|i| {
                    let (p, q) = (at(i), at(i + 1));
                    (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt()
                })
                .sum()
        })
        .collect();
    all.sort_by(f64::total_cmp);
    all
}

#[test]
fn a_block_meets_a_ring_in_several_curves() {
    // The side x = 4 meets the tube twice. The corner of the block at y = 5.9 cuts a
    // short piece out of one of the ovals, the top at z = 2.9 a thin lens.
    let turned: [&[f64]; 3] = [&[0.7], &[0.], &[0., 2.]];
    for ((corner, top), turns) in [(20., 5.), (5.9, 5.), (5.9, 2.9)].into_iter().zip(turned) {
        let block = cuboid([4., -20., -5.], [20., corner, top]).unwrap();
        let wanted = material([[4., 13.], [-13., f64::min(corner, 13.)]], top);
        let mut lengths = Vec::new();
        for turn in turns {
            let ring = ring(*turn);
            let whole = volume(&ring);
            for [a, b] in [[&ring, &block], [&block, &ring]] {
                let common = boolean(a, b, "intersection").unwrap();
                solid_audit::audit_solid(&common).unwrap();
                let got = volume(&common);
                assert!((got / wanted - 1.).abs() < 2e-5, "{corner} {got} {wanted}");
                lengths.push(seams(&common).iter().sum::<f64>());
            }
            let rest = boolean(&ring, &block, "difference").unwrap();
            solid_audit::audit_solid(&rest).unwrap();
            assert!((volume(&rest) + wanted - whole).abs() < 2e-5 * whole);
        }
        // Swapping the operands gives the same curves.
        for pair in lengths.chunks(2) {
            assert!((pair[0] - pair[1]).abs() < 1e-6, "{lengths:?}");
        }
    }
}
