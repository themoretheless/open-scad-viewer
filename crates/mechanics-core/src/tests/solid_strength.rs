use super::*;
use crate::solid_mesh::shapes::*;

const E: f64 = 2000.;
const EVEN: Limits = Limits { tension_mpa: 50., compression_mpa: 50., layer_tension_mpa: 50., layer_shear_mpa: 50. };

fn case(material: Material, limits: Limits, build_dir: [f64; 3], force_n: [f64; 3]) -> Case {
    Case { material, limits, build_dir, fixed_groups: vec![GROUP_BOTTOM], loads: vec![Load { group: GROUP_TOP, force_n }], infill: None }
}
fn plain(poisson: f64) -> Material {
    Material::Isotropic { young_mpa: E, poisson }
}
fn bar(length: f64) -> Surface {
    extrude(&rectangle(10., 10.), 0, length)
}
fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a / b - 1.).abs() < tolerance, "{a} is not {b}");
}

#[test]
fn a_pulled_bar_has_even_stress() {
    let r = study(&bar(40.), &case(plain(0.), EVEN, [0., 0., 1.], [0., 0., 1000.]), 5.).unwrap();
    let fine = &r.levels[1];
    near(fine.max_displacement_mm, 1000. * 40. / (E * 100.), 1e-6);
    near(fine.max_use, 10. / 50., 1e-6);
    assert!(fine.balance_error < 1e-8 && r.use_change < 1e-6);
}

#[test]
fn a_bent_bar_matches_beam_theory_with_two_cells_across() {
    // Linear elements with four cells across this bar miss a fifth of the sag.
    let (length, force, nu) = (80., 10., 0.3);
    let inertia = 1e4 / 12.;
    let sag = force * f64::powi(length, 3) / (3. * E * inertia)
        + force * length * 2. * (1. + nu) / (5. / 6. * E * 100.);
    let r = study(&bar(length), &case(plain(nu), EVEN, [0., 0., 1.], [force, 0., 0.]), 5.).unwrap();
    near(r.levels[1].max_displacement_mm, sag, 0.02);
    // Away from the clamped end the bending stress is M c / I.
    let field = &r.field;
    let mut seen = 0;
    for (p, share) in field.vertices_mm.iter().zip(&field.material_use) {
        if (p[2] - 40.).abs() < 1e-6 && (p[0].abs() < 1e-6 || (p[0] - 10.).abs() < 1e-6) {
            near(share * 50., force * 40. * 5. / inertia, 0.05);
            seen += 1;
        }
    }
    assert!(seen >= 4, "{seen}");
}

#[test]
fn the_layer_direction_decides_what_fails_first() {
    let printed = Limits { tension_mpa: 50., compression_mpa: 60., layer_tension_mpa: 20., layer_shear_mpa: 25. };
    let use_of = |build: [f64; 3], force: f64| {
        let r = study(&bar(40.), &case(plain(0.), printed, build, [0., 0., force]), 5.).unwrap();
        (r.levels[1].max_use, r.levels[1].mode)
    };
    let (across, mode) = use_of([0., 0., 1.], 1000.);
    near(across, 0.5, 1e-6);
    assert_eq!(mode, Mode::LayerTension);
    let (along, mode) = use_of([1., 0., 0.], 1000.);
    near(along, 0.2, 1e-6);
    assert_eq!(mode, Mode::Tension);
    // Layers at 45 degrees slide: the shear is half of the pull.
    let (slanted, mode) = use_of([1., 0., 1.], 1000.);
    near(slanted, 5. / 20., 1e-6);
    assert_eq!(mode, Mode::LayerTension);
    let (pushed, mode) = use_of([1., 0., 1.], -1000.);
    near(pushed, 5. / 25., 1e-6);
    assert_eq!(mode, Mode::LayerShear);
}

#[test]
fn wrong_cases_are_refused_by_name() {
    let good = case(plain(0.3), EVEN, [0., 0., 1.], [0., 0., 1.]);
    let refused = |change: &dyn Fn(&mut Case)| {
        let mut wrong = good.clone();
        change(&mut wrong);
        study(&bar(20.), &wrong, 5.).unwrap_err().code
    };
    for change in [
        &(|c: &mut Case| c.fixed_groups = vec![77]) as &dyn Fn(&mut Case),
        &|c| c.fixed_groups = vec![GROUP_TOP],
        &|c| c.loads.clear(),
        &|c| c.loads[0].force_n = [0.; 3],
        &|c| c.loads[0].group = 77,
        &|c| c.limits.layer_shear_mpa = 0.,
        &|c| c.build_dir = [0.; 3],
        &|c| c.infill = Some(Infill { wall_mm: 0., density: 0.2 }),
        &|c| c.infill = Some(Infill { wall_mm: 1., density: 0.9 }),
    ] {
        assert_eq!(refused(change), "SOLID_STRENGTH_INVALID_INPUT");
    }
}

/// Load that folds a clamped-free column, with the give of the shear.
fn euler(length: f64, inertia: f64, area: f64) -> f64 {
    let ideal = std::f64::consts::PI.powi(2) * E * inertia / (4. * length * length);
    ideal / (1. + ideal / (5. / 6. * E / 2. * area))
}

#[test]
fn a_pushed_column_folds_at_the_euler_load() {
    for (width, depth, length, cell) in [(10., 10., 80., 5.), (4., 12., 60., 2.5)] {
        let body = extrude(&rectangle(width, depth), 0, length);
        let r = study(&body, &case(plain(0.), EVEN, [0., 0., 1.], [0., 0., -100.]), cell).unwrap();
        let expected = euler(length, depth * f64::powi(width, 3) / 12., width * depth) / 100.;
        assert!(r.buckling.settled);
        near(r.buckling.factor.unwrap(), expected, 0.03);
    }
    // A stout body fails by the material first.
    let cube = study(&bar(10.), &case(plain(0.3), EVEN, [0., 0., 1.], [0., 0., -100.]), 2.5).unwrap();
    assert_eq!(cube.buckling, Buckling { factor: None, settled: true });
}

#[test]
fn a_shelf_on_its_edge_tips_sideways_at_the_lateral_load() {
    // Prandtl: P = 4.013 sqrt(E I G J) / L^2 for an end load on the axis of a thin cantilever.
    let (thick, high, length, force) = (2., 10., 200., 1.);
    let body = extrude(&rectangle(high, thick), 0, length);
    let r = study(&body, &case(plain(0.), EVEN, [0., 0., 1.], [force, 0., 0.]), 2.).unwrap();
    let (weak, twist) = (high * f64::powi(thick, 3) / 12., high * f64::powi(thick, 3) / 3. * (1. - 0.63 * thick / high));
    let critical = 4.013 * (E * weak * E / 2. * twist).sqrt() / (length * length);
    near(r.buckling.factor.unwrap(), critical / force, 0.05);
    assert!(r.buckling.settled);
}

#[test]
fn a_pulled_column_does_not_fold_and_the_factor_scales_with_the_load() {
    let factor = |force: f64| {
        let r = study(&bar(80.), &case(plain(0.), EVEN, [0., 0., 1.], [0., 0., force]), 5.).unwrap();
        assert!(r.buckling.settled, "{force}");
        r.buckling.factor
    };
    near(factor(-50.).unwrap(), 2. * factor(-100.).unwrap(), 0.02);
    assert_eq!(factor(100.), None);
}

fn filled(wall_mm: f64, density: f64, force_n: [f64; 3]) -> Case {
    Case { infill: Some(Infill { wall_mm, density }), ..case(plain(0.), EVEN, [0., 0., 1.], force_n) }
}

#[test]
fn a_filled_bar_bends_as_a_box_section_with_a_weak_core() {
    // Walls thinner than a cell, as in a real print, and thicker ones.
    for (wall, density, cell) in [(1., 0.2, 2.5), (2., 0.1, 2.5), (2., 0.5, 2.)] {
        let (length, force) = (80., 10.);
        let r = study(&bar(length), &filled(wall, density, [force, 0., 0.]), cell).unwrap();
        let inner = 10. - 2. * wall;
        let weak = density * density;
        let inertia = (1e4 - (1. - weak) * f64::powi(inner, 4)) / 12.;
        // The two walls along the force carry the shear.
        let shear = 5. / 6. * (2. * wall * 10. + weak * inner * 10.);
        let sag = force * f64::powi(length, 3) / (3. * E * inertia) + force * length * 2. / (E * shear);
        println!("{wall} {density}: {} {sag} levels {:?}", r.levels[1].max_displacement_mm, r.displacement_change);
        near(r.levels[1].max_displacement_mm, sag, 0.05);
        let (hollow, body) = (inner * inner * (length - 2. * wall), 100. * length);
        near(r.levels[1].plastic_volume_mm3, body - (1. - density) * hollow, 0.03);
        assert!(r.levels[1].balance_error < 1e-8);
    }
}

#[test]
fn a_filled_column_shares_the_push_and_folds_at_its_own_euler_load() {
    let r = study(&bar(80.), &filled(2., 0.2, [0., 0., -100.]), 2.5).unwrap();
    let (inertia, area) = ((1e4 - 0.96 * f64::powi(6., 4)) / 12., 64. + 0.04 * 36.);
    println!("fold {:?} euler {}", r.buckling, euler(80., inertia, 40.) / 100.);
    near(r.buckling.factor.unwrap(), euler(80., inertia, 40.) / 100., 0.05);
    // Halfway up the walls carry the push alone but for the weak core.
    let field = &r.field;
    let middle: Vec<f64> = field.vertices_mm.iter().zip(&field.material_use).filter(|(p, _)| (p[2] - 40.).abs() < 3.).map(|(_, s)| s * 50.).collect();
    println!("stress {:?} wanted {}", middle.iter().sum::<f64>() / middle.len() as f64, 100. / area);
    near(middle.iter().sum::<f64>() / middle.len() as f64, 100. / area, 0.05);
}

#[test]
fn a_wall_as_thick_as_the_body_is_solid() {
    let solid = study(&bar(40.), &case(plain(0.), EVEN, [0., 0., 1.], [10., 0., 0.]), 5.).unwrap();
    let walls = study(&bar(40.), &filled(6., 0.1, [10., 0., 0.]), 5.).unwrap();
    near(walls.levels[1].max_displacement_mm, solid.levels[1].max_displacement_mm, 1e-9);
    near(walls.levels[1].max_use, solid.levels[1].max_use, 1e-9);
}
