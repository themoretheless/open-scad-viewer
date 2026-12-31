//! Smooth solids through sections that follow guide curves.
use brep_core::analysis::mass_properties;
use brep_core::{GuidedLoft, LoftPlane, LoftSection, guided_loft};
use nurbs_core::curve::Curve;
use std::f64::consts::{FRAC_1_SQRT_2, PI};

type V3 = [f64; 3];

fn curve(degree: usize, points: &[&[f64]], weights: &[f64]) -> Curve {
    let n = points.len();
    assert_eq!(n, degree + 1);
    Curve {
        degree,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: weights.to_vec(),
        periodic: false,
    }
}

/// Circle whose seam lies at an angle.
fn circle(centre: [f64; 2], radius: f64, seam: f64) -> Vec<Curve> {
    let at = |a: f64, r: f64| {
        let (s, c) = (seam + a).sin_cos();
        vec![centre[0] + r * c, centre[1] + r * s]
    };
    (0..4)
        .map(|i| {
            let a = f64::from(i) * PI / 2.;
            let (p, q, r) = (
                at(a, radius),
                at(a + PI / 4., radius / FRAC_1_SQRT_2),
                at(a + PI / 2., radius),
            );
            curve(2, &[&p, &q, &r], &[1., FRAC_1_SQRT_2, 1.])
        })
        .collect()
}

fn polygon(points: &[[f64; 2]]) -> Vec<Curve> {
    (0..points.len())
        .map(|i| {
            let q = points[(i + 1) % points.len()];
            curve(1, &[&points[i], &q], &[1., 1.])
        })
        .collect()
}

fn turned_back(outline: Vec<Curve>) -> Vec<Curve> {
    outline.iter().rev().map(|c| c.reverse().unwrap()).collect()
}

fn level(outline: Vec<Curve>, height: f64) -> LoftSection {
    LoftSection {
        loops: vec![outline],
        plane: LoftPlane::level(height),
    }
}

/// Smooth curve through points: cubic pieces with slopes from the neighbours.
fn through(points: &[V3]) -> Vec<Curve> {
    let n = points.len();
    let slope = |i: usize| -> V3 {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
        std::array::from_fn(|k| (points[b][k] - points[a][k]) / (b - a) as f64)
    };
    (0..n - 1)
        .map(|i| {
            let (p, q) = (points[i], points[i + 1]);
            let (a, b) = (slope(i), slope(i + 1));
            let near: V3 = std::array::from_fn(|k| p[k] + a[k] / 3.);
            let far: V3 = std::array::from_fn(|k| q[k] - b[k] / 3.);
            curve(3, &[&p, &near, &far, &q], &[1.; 4])
        })
        .collect()
}

fn checked(loft: &GuidedLoft) -> f64 {
    let model = &loft.model;
    model.validate().unwrap();
    assert!(loft.deviation_mm < 1e-4, "{}", loft.deviation_mm);
    assert!(model.shells.iter().all(|s| s.closed) && model.bodies.len() == 1);
    let volume = mass_properties(model, 1e-8, 20_000_000)
        .unwrap()
        .signed_volume_mm3;
    assert!(volume > 0., "{volume}");
    volume
}

/// Distance from points of a curve to the walls of a loft.
fn off_wall(loft: &GuidedLoft, chain: &[Curve]) -> f64 {
    let mut worst: f64 = 0.;
    for span in chain {
        for i in 0..=8 {
            let p = span.evaluate(f64::from(i) / 8.).unwrap().point;
            let mut best = f64::INFINITY;
            for face in &loft.model.faces[..loft.walls] {
                let at = |uv: [f64; 2]| {
                    let q = face.surface.evaluate(uv[0], uv[1]).unwrap().point;
                    (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt()
                };
                let mut own = ([0.; 2], f64::INFINITY);
                for a in 0..=16 {
                    for b in 0..=16 {
                        let uv = [f64::from(a) / 16., f64::from(b) / 16.];
                        if at(uv) < own.1 {
                            own = (uv, at(uv));
                        }
                    }
                }
                let mut width = 1. / 16.;
                while width > 1e-10 {
                    let from = own.0;
                    let mut better = false;
                    for (a, b) in [
                        (1., 0.),
                        (-1., 0.),
                        (0., 1.),
                        (0., -1.),
                        (1., 1.),
                        (1., -1.),
                        (-1., 1.),
                        (-1., -1.),
                    ] {
                        let uv = [
                            (from[0] + a * width).clamp(0., 1.),
                            (from[1] + b * width).clamp(0., 1.),
                        ];
                        if at(uv) < own.1 {
                            own = (uv, at(uv));
                            better = true;
                        }
                    }
                    if !better {
                        width /= 2.;
                    }
                }
                best = best.min(own.1);
            }
            worst = worst.max(best);
        }
    }
    worst
}

fn lifted(outline: &[Curve], height: f64) -> Vec<Curve> {
    let mut out = outline.to_vec();
    for p in out.iter_mut().flat_map(|c| &mut c.control_points) {
        p.push(height);
    }
    out
}

const M6: [[f64; 2]; 3] = [[10., 0.], [14., 20.], [9., 50.]];

fn m6(seams: [f64; 3], back: usize) -> Vec<LoftSection> {
    (M6.iter().zip(seams).enumerate())
        .map(|(i, ([r, z], seam))| {
            let own = circle([0.; 2], *r, seam);
            level(if i == back { turned_back(own) } else { own }, *z)
        })
        .collect()
}

fn m6_guides() -> [Vec<Curve>; 2] {
    [1., -1.].map(|s| through(&M6.map(|[r, z]| [s * r, 0., z])))
}

#[test]
fn three_circles_follow_two_guides() {
    let guides = m6_guides();
    let loft = guided_loft(&m6([0.; 3], 9), &guides, 1e-7).unwrap();
    let volume = checked(&loft);
    // Guides alike on both sides keep every section a circle: a body of revolution.
    let mut round = 0.;
    for span in &guides[0] {
        for i in 0..2000 {
            let [a, b] = [i, i + 1].map(|i| span.evaluate(f64::from(i) / 2000.).unwrap().point);
            let (r, s) = (a[0], b[0]);
            round += PI * (r * r + r * s + s * s) / 3. * (b[2] - a[2]);
        }
    }
    assert!((volume / round - 1.).abs() < 1e-6, "{volume} {round}");
    for (section, [_, z]) in m6([0.3; 3], 9).iter().zip(M6) {
        assert!(off_wall(&loft, &lifted(&section.loops[0], z)) < 1e-5);
    }
    for guide in &guides {
        assert!(off_wall(&loft, guide) < 1e-5);
    }
    // Moved seams and a section that runs backwards change nothing.
    let other = guided_loft(&m6([0.4, 2.1, -1.3], 1), &guides, 1e-7).unwrap();
    assert!((checked(&other) - volume).abs() < 1e-4 * volume.sqrt());
    // Neither does a guide that runs backwards.
    let back = [guides[0].clone(), turned_back(guides[1].clone())];
    let other = guided_loft(&m6([0.; 3], 9), &back, 1e-7).unwrap();
    assert!((checked(&other) - volume).abs() < 1e-6 * volume);
}

#[test]
fn a_moved_guide_names_the_section_that_it_misses() {
    let mut guides = m6_guides().to_vec();
    guides[1] = through(&[[-10., 0., 0.], [-14.5, 0., 20.], [-9., 0., 50.]]);
    let error = guided_loft(&m6([0.; 3], 9), &guides, 1e-7).err().unwrap();
    assert!(
        error.message.contains("Guide 2 misses section 2 by 0.5"),
        "{error}"
    );
    guides[1] = through(&[[-10., 0., 0.], [-14., 0., 20.], [-11., 0., 40.]]);
    let error = guided_loft(&m6([0.; 3], 9), &guides, 1e-7).err().unwrap();
    assert!(
        error.message.contains("Guide 2 does not reach section 3"),
        "{error}"
    );
}

#[test]
fn one_guide_and_many_guides() {
    // A bent pipe of level circles on one guide.
    let axis = [[0., 0., 0.], [6., 2., 15.], [3., -4., 30.]];
    let sections: Vec<_> = axis
        .map(|[x, y, z]| level(circle([x, y], 5., 0.2), z))
        .into();
    let guide = through(&axis.map(|[x, y, z]| [x + 5., y, z]));
    let loft = guided_loft(&sections, std::slice::from_ref(&guide), 1e-7).unwrap();
    let volume = checked(&loft);
    assert!((volume / (PI * 25. * 30.) - 1.).abs() < 1e-6, "{volume}");
    assert!(off_wall(&loft, &guide) < 1e-5);
    // Four guides pull a cylinder out of round, one more than the others.
    let ends = [0., 30.].map(|z| level(circle([0.; 2], 5., 0.), z));
    let guides: Vec<_> = [6., 6., 6., 8.]
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let (s, c) = (i as f64 * PI / 2.).sin_cos();
            through(&[
                [5. * c, 5. * s, 0.],
                [r * c, r * s, 15.],
                [5. * c, 5. * s, 30.],
            ])
        })
        .collect();
    let loft = guided_loft(&ends, &guides, 1e-7).unwrap();
    let volume = checked(&loft);
    assert!(
        volume > PI * 25. * 30. * 1.2 && volume < PI * 42. * 30.,
        "{volume}"
    );
    for guide in &guides {
        assert!(off_wall(&loft, guide) < 1e-5);
    }
}

#[test]
fn corners_stay_corners() {
    let square = |r: f64| polygon(&[[-r, -r], [r, -r], [r, r], [-r, r]]);
    let sizes = [[8., 0.], [6., 20.], [9., 45.]];
    let sections: Vec<_> = sizes.map(|[r, z]| level(square(r), z)).into();
    let guides = [1., -1.].map(|s| through(&sizes.map(|[r, z]| [s * r, s * r, z])));
    let loft = guided_loft(&sections, &guides, 1e-7).unwrap();
    checked(&loft);
    assert_eq!(loft.walls, 4);
    // Without guides the corners find each other.
    let free = guided_loft(&sections, &[], 1e-7).unwrap();
    checked(&free);
    assert_eq!(free.walls, 4);
    // A straight prism is exact.
    let prism = guided_loft(&[level(square(5.), 0.), level(square(5.), 7.)], &[], 1e-7).unwrap();
    assert!((checked(&prism) - 700.).abs() < 1e-6);
    // A circle goes over into a square.
    let mixed = [level(circle([0.; 2], 6., 0.1), 0.), level(square(6.), 20.)];
    let loft = guided_loft(&mixed, &[], 1e-7).unwrap();
    checked(&loft);
}

#[test]
fn tilted_sections_and_soft_corners() {
    let rounded = |a: f64, b: f64, r: f64| -> Vec<Curve> {
        let mut out = Vec::new();
        for (i, [x, y]) in [[a, -b], [a, b], [-a, b], [-a, -b]].into_iter().enumerate() {
            let (s, c) = (i as f64 * PI / 2. - PI / 2.).sin_cos();
            // The arc at a corner, then the side after it.
            let (cx, cy) = (x - r * x.signum(), y - r * y.signum());
            let p = [cx + r * c, cy + r * s];
            let q = [cx - r * s, cy + r * c];
            out.push(curve(2, &[&p, &[x, y], &q], &[1., FRAC_1_SQRT_2, 1.]));
            let next = [[a, b], [-a, b], [-a, -b], [a, -b]][i];
            let to = [
                next[0] - r * next[0].signum() + r * c,
                next[1] - r * next[1].signum() + r * s,
            ];
            let to = if i % 2 == 0 {
                [q[0], to[1]]
            } else {
                [to[0], q[1]]
            };
            let end = match i {
                0 => [a, b - r],
                1 => [-a + r, b],
                2 => [-a, -b + r],
                _ => [a - r, -b],
            };
            let _ = to;
            out.push(curve(1, &[&q, &end], &[1., 1.]));
        }
        out
    };
    let bend = |angle: f64, outline: Vec<Curve>| {
        let (s, c) = angle.sin_cos();
        LoftSection {
            loops: vec![outline],
            plane: LoftPlane {
                origin: [30. - 30. * c, 0., 30. * s],
                x: [c, 0., -s],
                y: [0., 1., 0.],
            },
        }
    };
    let sections = [
        bend(0., rounded(6., 4., 1.5)),
        bend(0.6, rounded(7., 5., 2.)),
        bend(1.3, rounded(6., 4., 1.)),
    ];
    let loft = guided_loft(&sections, &[], 1e-7).unwrap();
    let volume = checked(&loft);
    assert!(
        volume > 30. * 1.3 * 85. && volume < 30. * 1.3 * 140.,
        "{volume}"
    );
}

#[test]
fn walls_that_meet_are_refused() {
    // The guides cross each other between the sections.
    let ends = [0., 30.].map(|z| level(circle([0.; 2], 5., 0.), z));
    let guides =
        [1., -1.].map(|s| through(&[[5. * s, 0., 0.], [-3. * s, 0., 15.], [5. * s, 0., 30.]]));
    assert!(guided_loft(&ends, &guides, 1e-7).is_err());
    // The wall swells down behind the first section.
    let guides = [1., -1.].map(|s| {
        through(&[
            [5. * s, 0., 0.],
            [14. * s, 0., -6.],
            [14. * s, 0., 12.],
            [5. * s, 0., 30.],
        ])
    });
    let error = guided_loft(&ends, &guides, 1e-7).err().unwrap();
    assert!(
        error.message.contains("beyond the plane of section 1"),
        "{error}"
    );
}

/// A right-angled bend about the y axis with a mean radius of 30 mm.
fn elbow() -> [LoftSection; 2] {
    [0., PI / 2.].map(|a| {
        let (s, c) = a.sin_cos();
        LoftSection {
            loops: vec![circle([0.; 2], 5., 0.)],
            plane: LoftPlane {
                origin: [30. - 30. * c, 0., 30. * s],
                x: [c, 0., -s],
                y: [0., 1., 0.],
            },
        }
    })
}

#[test]
fn a_bend_through_many_sections_keeps_its_width() {
    let at = |a: f64| {
        let (s, c) = a.sin_cos();
        let [mut one, _] = elbow();
        one.plane.origin = [30. - 30. * c, 0., 30. * s];
        one.plane.x = [c, 0., -s];
        one
    };
    for (count, whole) in [(3, PI / 2.), (5, PI), (4, 1.5 * PI)] {
        let step = whole / f64::from(count - 1);
        let sections: Vec<_> = (0..count).map(|i| at(step * f64::from(i))).collect();
        let volume = checked(&guided_loft(&sections, &[], 1e-7).unwrap());
        let exact = PI * 25. * 30. * whole;
        assert!((volume / exact - 1.).abs() < 0.02, "{volume} {exact}");
    }
}

/// Quarter circle about [30, 0, 0] in the xz plane.
fn quarter(radius: f64) -> Vec<Curve> {
    let k = radius;
    vec![curve(
        2,
        &[&[30. - k, 0., 0.], &[30. - k, 0., k], &[30., 0., k]],
        &[1., FRAC_1_SQRT_2, 1.],
    )]
}

#[test]
fn a_bend_keeps_its_width() {
    let exact = PI * 25. * 30. * PI / 2.;
    for guides in [vec![quarter(35.), quarter(25.)], vec![quarter(25.)], vec![]] {
        let loft = guided_loft(&elbow(), &guides, 1e-7).unwrap();
        let volume = checked(&loft);
        assert!((volume / exact - 1.).abs() < 0.02, "{volume} {exact}");
        for guide in &guides {
            assert!(off_wall(&loft, guide) < 1e-5);
        }
    }
    // A straight cylinder with a slanted end stays straight.
    let mut ends = [
        level(circle([0.; 2], 5., 0.), 0.),
        level(circle([0.; 2], 5., 0.), 20.),
    ];
    ends[1].plane.x = [1., 0., 0.5];
    let size = 1.25_f64.sqrt();
    ends[1].plane.x = ends[1].plane.x.map(|c| c / size);
    for p in ends[1].loops[0]
        .iter_mut()
        .flat_map(|c| &mut c.control_points)
    {
        p[0] *= size;
    }
    let volume = checked(&guided_loft(&ends, &[], 1e-7).unwrap());
    assert!((volume / (PI * 25. * 20.) - 1.).abs() < 1e-3, "{volume}");
}

#[test]
fn guides_close_together_move_only_their_part() {
    let ends = [0., 30.].map(|z| level(circle([0.; 2], 5., 0.), z));
    let bulge = |degrees: f64| {
        let (s, c) = degrees.to_radians().sin_cos();
        through(&[
            [5. * c, 5. * s, 0.],
            [6. * c, 6. * s, 15.],
            [5. * c, 5. * s, 30.],
        ])
    };
    for angles in [vec![-20., 0., 20.], vec![0., 20.], vec![0., 90.]] {
        let guides: Vec<_> = angles.iter().map(|a| bulge(*a)).collect();
        let loft = guided_loft(&ends, &guides, 1e-7).unwrap();
        let volume = checked(&loft);
        assert!(
            volume > 0.99 * PI * 750. && volume < 1.45 * PI * 750.,
            "{angles:?} {volume}"
        );
        for p in loft
            .model
            .faces
            .iter()
            .flat_map(|f| &f.surface.control_points)
        {
            assert!(p.iter().all(|p| p[0] > -8. && p[1].abs() < 8.), "{p:?}");
        }
        for guide in &guides {
            assert!(off_wall(&loft, guide) < 1e-5);
        }
    }
}

#[test]
fn a_twisted_guide_keeps_the_section() {
    let ends = [0., 30.].map(|z| level(circle([0.; 2], 5., 0.), z));
    let helix = |turn: f64| {
        let points: Vec<V3> = (0..=24)
            .map(|i| f64::from(i) / 24.)
            .map(|t| [5. * (turn * t).cos(), 5. * (turn * t).sin(), 30. * t])
            .collect();
        through(&points)
    };
    let loft = guided_loft(&ends, &[helix(PI / 2.)], 1e-7).unwrap();
    let volume = checked(&loft);
    assert!((volume / (PI * 750.) - 1.).abs() < 2e-3, "{volume}");
    let error = guided_loft(&ends, &[helix(PI)], 1e-7).err().unwrap();
    assert!(error.message.contains("add a section between"), "{error}");
}

#[test]
fn slopes_rounding_and_many_sections() {
    let square = |r: f64| polygon(&[[-r, -r], [r, -r], [r, r], [-r, r]]);
    let loft = guided_loft(
        &[level(square(20.), 0.), level(square(10.), 10.)],
        &[],
        1e-7,
    )
    .unwrap();
    let exact = 10. / 3. * (1600. + 400. + 800.);
    assert!((checked(&loft) - exact).abs() < 1e-4);
    // Coordinates with four digits turn smooth joints into corners by a hair.
    let mut rough = circle([0.; 2], 5., 0.3);
    for p in rough.iter_mut().flat_map(|c| &mut c.control_points) {
        for c in p {
            *c = (*c * 1e4).round() / 1e4;
        }
    }
    let ends = [level(rough, 0.), level(circle([0.; 2], 5., 0.3), 20.)];
    let volume = checked(&guided_loft(&ends, &[], 1e-7).unwrap());
    assert!((volume / (PI * 500.) - 1.).abs() < 1e-3, "{volume}");
    let many: Vec<_> = (0..64)
        .map(|i| level(circle([0.; 2], 5., 0.), f64::from(i)))
        .collect();
    let volume = checked(&guided_loft(&many, &[], 1e-7).unwrap());
    assert!((volume / (PI * 25. * 63.) - 1.).abs() < 1e-6, "{volume}");
    // A flange: the wide part does not swell before it ends.
    let steps = [[30., 0.], [30., 5.], [10., 6.], [10., 30.]];
    let sections = steps.map(|[r, z]| level(circle([0.; 2], r, 0.), z));
    let loft = guided_loft(&sections, &[], 1e-7).unwrap();
    checked(&loft);
    for p in loft
        .model
        .faces
        .iter()
        .flat_map(|f| &f.surface.control_points)
    {
        assert!(p.iter().all(|p| p[0].hypot(p[1]) < 45.), "{p:?}");
    }
}

#[test]
fn guides_that_end_a_little_short() {
    let ends = [0., 30.].map(|z| level(circle([0.; 2], 5., 0.), z));
    let guide = through(&[[5., 0., 0.], [6., 0., 15.], [5., 0., 30. - 3e-5]]);
    let loft = guided_loft(&ends, &[guide], 1e-7).unwrap();
    checked(&loft);
    // Handles drawn back into the ends.
    let (a, b) = ([5., 0., 0.], [5., 0., 30.]);
    let still = vec![curve(3, &[&a, &a, &b, &b], &[1.; 4])];
    let loft = guided_loft(&ends, &[still], 1e-7).unwrap();
    assert!((checked(&loft) / (PI * 750.) - 1.).abs() < 1e-4);
}
