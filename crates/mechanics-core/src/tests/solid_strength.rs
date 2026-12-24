use super::*;
use crate::solid_mesh::shapes::*;

const E: f64 = 2000.;
const EVEN: Limits = Limits { tension_mpa: 50., compression_mpa: 50., layer_tension_mpa: 50., layer_shear_mpa: 50. };

fn case(material: Material, limits: Limits, build_dir: [f64; 3], force_n: [f64; 3]) -> Case {
    Case { material, limits, build_dir, fixed_groups: vec![GROUP_BOTTOM], loads: vec![Load { group: GROUP_TOP, force_n }] }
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
    ] {
        assert_eq!(refused(change), "SOLID_STRENGTH_INVALID_INPUT");
    }
}
