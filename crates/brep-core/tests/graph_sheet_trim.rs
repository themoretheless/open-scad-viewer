use brep_core::{
    Model,
    analysis::mass_properties,
    boolean_robustness::{SheetBooleanSemantics, boolean_with_sheet_semantics},
    cuboid,
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
};
use nurbs_core::{patches::bezier, surface::Surface};
fn rect(a: f64, b: f64, c: f64, d: f64) -> Vec<[f64; 2]> {
    vec![[a, b], [c, b], [c, d], [a, d]]
}
fn make(s: &Surface, rev: bool, regions: &[UvRegion]) -> Model {
    build_uv_region_sheet(s, regions, rev, 1e-7, SameSurfaceUvLimits::default()).unwrap()
}
fn region() -> UvRegion {
    UvRegion {
        outer: rect(0., 0., 1., 1.),
        holes: vec![],
    }
}
fn cap(h: usize, expanded: bool) -> Surface {
    let coords = if expanded {
        [-0.5, 0.5, 1.5]
    } else {
        [0., 0.5, 1.]
    };
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        let (x, y) = (coords[i], coords[j]);
                        let mut p = vec![0.; 3];
                        p[(h + 1) % 3] = x;
                        p[(h + 2) % 3] = y;
                        p[h] = 0.25 + 0.25 * x * y;
                        p
                    })
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn cut(sheet: &Model) -> nurbs_core::Result<Model> {
    let stock = cuboid([0.; 3], [1.; 3])?;
    boolean_with_sheet_semantics(&stock, sheet, SheetBooleanSemantics::TrimSolidBySheet)
}
fn verify(m: &Model, expected: f64) {
    assert_eq!(
        [
            m.faces.len(),
            m.edges.len(),
            m.vertices.len(),
            m.bodies.len()
        ],
        [6, 12, 8, 1]
    );
    assert!(m.shells.len() == 1 && m.shells[0].closed);
    m.validate_continuous(100000).unwrap();
    let props = mass_properties(m, 1e-9, 100_000).unwrap();
    assert!(
        (props.signed_volume_mm3 - expected).abs() < 1e-9,
        "{}",
        props.signed_volume_mm3
    );
}
#[test]
fn curved_cuts_close_on_every_axis_and_both_sides_conserve_volume() {
    for axis in 0..3 {
        let s = cap(axis, false);
        for reversed in [false, true] {
            let sheet = make(&s, reversed, &[region()]);
            let saved = sheet.clone();
            let part = cut(&sheet).unwrap();
            assert_eq!(part.faces[0].surface, s);
            verify(&part, if reversed { 11. / 16. } else { 5. / 16. });
            assert_eq!(sheet, saved);
        }
    }
}

#[test]
fn larger_finite_graph_is_cropped_on_the_original_knot_clock() {
    let s = cap(2, true);
    let mut r = region();
    let mut outside = rect(0.0625, 0.0625, 0.125, 0.125);
    outside.reverse();
    r.holes.push(outside);
    let part = cut(&make(&s, false, &[r])).unwrap();
    verify(&part, 5. / 16.);
    assert_eq!(
        part.faces[0].surface.knots_u,
        vec![0.25, 0.25, 0.25, 0.75, 0.75, 0.75]
    );
    for u in [0.25, 0.5, 0.75] {
        for v in [0.25, 0.5, 0.75] {
            assert_eq!(
                part.faces[0].surface.evaluate(u, v).unwrap().point,
                s.evaluate(u, v).unwrap().point
            );
        }
    }
}
#[test]
fn holes_that_enter_the_cap_missing_coverage_and_touching_stock_are_refused() {
    let s = cap(2, false);
    let mut hole = region();
    let mut inner = rect(0.25, 0.25, 0.75, 0.75);
    inner.reverse();
    hole.holes.push(inner);
    for r in [
        hole,
        UvRegion {
            outer: rect(0., 0., 0.75, 1.),
            holes: vec![],
        },
    ] {
        assert!(cut(&make(&s, false, &[r])).is_err());
    }
    let mut s = s;
    s.control_points[0][0][2] = 0.;
    assert!(cut(&make(&s, false, &[region()])).is_err());
}
#[test]
fn adjacent_sheet_faces_can_jointly_cover_the_cut() {
    let r = [
        UvRegion {
            outer: rect(0., 0., 0.5, 1.),
            holes: vec![],
        },
        UvRegion {
            outer: rect(0.5, 0., 1., 1.),
            holes: vec![],
        },
    ];
    let mut s = cap(2, false);
    s = nurbs_core::surface_edit::transpose(&s).unwrap();
    verify(&cut(&make(&s, true, &r)).unwrap(), 5. / 16.);
}
