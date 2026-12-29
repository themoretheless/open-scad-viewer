//! The bore of the sun gear of the planetary spinner is widened and its rim is finished.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::*;
use std::f64::consts::PI;

#[test]
fn a_herringbone_gear_is_bored_and_its_rim_is_finished() {
    let sun = gear(&GearSpec {
        module: 1.5,
        teeth: 32,
        height: 10.,
        helix_angle_deg: -35.,
        herringbone: true,
        clearance: 0.1,
        backlash: 0.05,
        bore: 42.,
        ..GearSpec::default()
    })
    .unwrap();
    let volume = |m: &Model| {
        let found = mass_properties(m, 1e-7, 2_000_000).unwrap();
        found.signed_volume_mm3
    };
    let tool = cylinder(22., 10.).unwrap();
    let chips = boolean(&sun, &tool, "intersection").unwrap();
    let removed = volume(&chips);
    assert!((removed - 430. * PI).abs() < 1e-5, "{removed}");
    let bored = boolean(&sun, &tool, "difference").unwrap();
    bored.validate().unwrap();
    // The flanks and the ends are not touched; the bore keeps one ring of quarters.
    assert_eq!(bored.faces.len(), 32 * 6 * 2 + 2 + 4);
    let rim: Vec<_> = (0..bored.edges.len())
        .filter(|&e| {
            bored.edges[e].vertices.iter().all(|&v| {
                let p = bored.vertices[v].point;
                (p[0].hypot(p[1]) - 22.).abs() < 1e-6 && (p[2] - 10.).abs() < 1e-6
            })
        })
        .collect();
    assert_eq!(rim.len(), 4);
    let ring = boolean(&cylinder(22.3, 10.).unwrap(), &tool, "difference").unwrap();
    for (finish, area, middle) in [
        (Finish::Bevel { distance_mm: 0.2 }, 0.02, 0.2 / 3.),
        (
            Finish::Round { radius_mm: 0.2 },
            0.04 * (1. - PI / 4.),
            0.2 * (5. / 6. - PI / 4.) / (1. - PI / 4.),
        ),
    ] {
        let done = finish_edges(&bored, &rim[..1], finish).unwrap().model;
        done.validate().unwrap();
        assert_eq!(done.faces.len(), bored.faces.len() + 4);
        // What is left of a plain ring inside the roots of the teeth tells what was cut.
        let left = boolean(&done, &ring, "intersection").unwrap();
        let before = boolean(&bored, &ring, "intersection").unwrap();
        let want = 2. * PI * (22. + middle) * area;
        let cut = volume(&before) - volume(&left);
        assert!((cut - want).abs() < 1e-5, "{cut} is not {want}");
    }
}
