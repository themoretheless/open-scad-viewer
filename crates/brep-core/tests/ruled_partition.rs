//! Cross a curved datum through a saddle on an oblique extrusion field.
//! Both material and the UV trim must refer to the retained carriers.
use brep_core::{
    Model,
    analysis::mass_properties,
    boolean,
    ruled::{make_solid, partition_boolean},
};
use nurbs_core::{patches::bezier, surface::Surface};

fn sheet(z: f64, cut: bool) -> Surface {
    bezier(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        // x=8u, y=8v. Seam v=1/4+u(1-u). Difference v-h(u).
                        let d = if cut {
                            j as f64 / 2. - [0.25, 0.75, 0.25][i]
                        } else {
                            0.
                        };
                        vec![4. * i as f64, 4. * j as f64, z + (i * j) as f64 / 16. + d]
                    })
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap()
}
fn slab(a: &Surface, b: &Surface) -> Model {
    make_solid(a, b, 1e-6, 20000).unwrap().model
}
fn volume(m: &Model, v: f64) {
    m.validate_continuous(200000).unwrap();
    let x = mass_properties(m, 1e-7, 300000).unwrap().signed_volume_mm3;
    assert!((x - v).abs() < 2e-6, "volume {x}, expected {v}");
}
#[test]
fn quadratic_seam_sews_both_material_sides_without_an_internal_wall() {
    let lower = sheet(0., false);
    let upper = sheet(3., false);
    let bent = sheet(3., true);
    let a = slab(&lower, &upper);
    let b = slab(&lower, &bent);
    // Mean h=5/12 and mean h²=43/240.
    let loss = 32. * 43. / 240.;
    let gain = loss + 64. / 12.;
    for (op, v, n) in [
        ("union", 192. + gain, 1),
        ("intersection", 192. - loss, 1),
        ("difference", loss, 1),
        ("xor", loss + gain, 2),
    ] {
        let r = partition_boolean(&[&a, &b], op, 200000).unwrap();
        assert_eq!(r.model.bodies.len(), n);
        assert_eq!(r.partition.axis, 1);
        assert!(r.model.faces.iter().any(|f| f.surface == upper));
        assert!(r.model.faces.iter().any(|f| f.surface == bent));
        assert!(
            r.model
                .loops
                .iter()
                .flat_map(|l| &l.coedges)
                .any(|c| c.pcurve.degree == 2)
        );
        volume(&r.model, v);
    }
    volume(&boolean(&b, &a, "difference").unwrap(), gain);
}

#[test]
fn overlap_to_gap_splits_the_outer_vertical_ruling_and_welds_the_concave_joint() {
    let a = slab(&sheet(0., false), &sheet(3., false));
    let b = slab(&sheet(3., true), &sheet(6., false));
    let loss = 32. * 43. / 240.;
    let gain = loss + 64. / 12.;
    for (op, v, n) in [
        ("union", 384. - gain, 1),
        ("intersection", loss, 1),
        ("difference", 192. - loss, 1),
        ("xor", 384. - gain - loss, 2),
    ] {
        let r = partition_boolean(&[&a, &b], op, 200000).unwrap();
        assert_eq!(r.model.bodies.len(), n);
        if op == "union" {
            assert!(r.model.loops.iter().any(|l| l.coedges.len() > 4));
        }
        volume(&r.model, v);
    }
}
fn law(d: impl Fn(usize, usize) -> f64) -> Surface {
    let mut s = sheet(3., false);
    for (i, row) in s.control_points.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            p[2] += d(i, j);
        }
    }
    s
}
#[test]
fn adjacent_rim_exit_recovers_one_third_and_retains_a_triangular_cap() {
    let a = slab(&sheet(0., false), &sheet(3., false));
    let b = slab(
        &sheet(0., false),
        &law(|i, j| 0.75 * i as f64 + 0.5 * j as f64 - 0.5),
    );
    let r = partition_boolean(&[&a, &b], "difference", 200000).unwrap();
    assert_eq!(r.partition.seam_count, 1);
    assert_eq!(r.partition.levels.len(), 3);
    assert!(r.model.loops.iter().any(|l| l.coedges.len() == 3));
    volume(&r.model, 8. / 9.);
}
#[test]
fn intersecting_rulings_split_four_lobes_without_nonmanifold_edges() {
    let a = slab(&sheet(0., false), &sheet(3., false));
    let b = slab(
        &sheet(0., false),
        &law(|i, j| (i as f64 - 1.) * (j as f64 - 1.)),
    );
    for (op, n, v) in [
        ("difference", 2, 8.),
        ("intersection", 1, 184.),
        ("union", 1, 200.),
        ("xor", 4, 16.),
    ] {
        let r = partition_boolean(&[&a, &b], op, 200000).unwrap();
        assert_eq!(r.partition.seam_count, 4);
        assert_eq!(r.model.bodies.len(), n);
        volume(&r.model, v);
    }
}
#[test]
fn double_root_and_two_branches_recover_different_material_connectivity() {
    let a = slab(&sheet(0., false), &sheet(3., false));
    let b = slab(&sheet(0., false), &law(|_, j| [0.1875, -0.3125, 0.1875][j]));
    let c = slab(&sheet(0., false), &law(|_, j| [0.25, -0.25, 0.25][j]));
    let r = partition_boolean(&[&a, &b], "difference", 200000).unwrap();
    assert_eq!(r.partition.seam_count, 2);
    assert_eq!(r.model.bodies.len(), 1);
    volume(&r.model, 4. / 3.);
    let t = partition_boolean(&[&c, &a], "difference", 200000).unwrap();
    assert_eq!(t.partition.seam_count, 1);
    assert_eq!(t.model.bodies.len(), 2);
    volume(&t.model, 16. / 3.);
    assert!(
        partition_boolean(&[&a, &c], "difference", 200000)
            .unwrap()
            .model
            .is_empty()
    );
}

#[test]
fn a_curved_cutter_returns_both_material_halves_and_both_sheet_regions() {
    use brep_core::ruled::{Region::*, slice_solid};
    let bottom = sheet(0., false);
    let top = sheet(3., false);
    let cutter = sheet(3., true);
    let m = slab(&bottom, &top);
    let loss = 32. * 43. / 240.;
    let r = slice_solid(&m, &cutter, 200000).unwrap();
    volume(&r.below, 192. - loss);
    volume(&r.above, loss);
    assert_eq!(r.regions, [Interior, Exterior]);
    assert_eq!(r.curves.len(), 1);
    for clip in [&r.inside, &r.outside] {
        assert!(clip.bodies.is_empty());
        assert_eq!(clip.faces.len(), 1);
        assert_eq!(clip.faces[0].surface, cutter);
        assert!(!clip.shells[0].closed);
        clip.validate_continuous(100000).unwrap();
    }
    for s in [&top, &bottom] {
        let r = slice_solid(&m, s, 200000).unwrap();
        assert!(r.outside.is_empty() && r.curves.is_empty());
        assert_eq!(r.regions, [Boundary]);
        assert_eq!(r.below.is_empty(), s == &bottom);
        assert_eq!(r.above.is_empty(), s == &top);
        volume(if s == &top { &r.below } else { &r.above }, 192.);
    }
}

#[test]
fn cut_direction_follows_chart_orientation_even_on_reversed_caps() {
    use brep_core::ruled::slice_solid;
    let reverse = |z| {
        let mut s = sheet(z, false);
        s.control_points.reverse();
        s
    };
    let m = slab(&reverse(3.), &reverse(0.));
    let r = slice_solid(&m, &reverse(1.), 200000).unwrap();
    assert_eq!(r.partition.orientation, -1);
    volume(&r.below, 128.);
    volume(&r.above, 64.);
    assert!(r.outside.is_empty());
    assert_eq!(r.inside.faces[0].surface, reverse(1.));
    assert!(slice_solid(&m, &reverse(0.), 1).is_err());
    let mut off = reverse(1.);
    off.control_points[1][1][0] += 1e-12;
    assert!(slice_solid(&m, &off, 200000).is_err());
}

#[test]
fn retained_sheet_modes_reuse_the_cut_and_respect_a_reversed_face() {
    use brep_core::{
        boolean_robustness::{
            SheetBooleanSemantics::TrimSolidBySheet, boolean_with_sheet_semantics,
        },
        retained_uv_boolean::build_uv_region_sheet,
        same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
        sheet_boolean::split_sheet_by_solid,
    };
    let stock = slab(&sheet(0., false), &sheet(3., false));
    let surface = sheet(3., true);
    let cutter = |reversed, hi| {
        build_uv_region_sheet(
            &surface,
            &[UvRegion {
                outer: vec![[0., 0.], [hi, 0.], [hi, 1.], [0., 1.]],
                holes: vec![],
            }],
            reversed,
            1e-6,
            SameSurfaceUvLimits::default(),
        )
        .unwrap()
    };
    let loss = 32. * 43. / 240.;
    for rev in [true, false] {
        let s = cutter(rev, 1.);
        let r = split_sheet_by_solid(&s, &stock).unwrap();
        assert_eq!(r.curves.len(), 1);
        for m in [r.inside, r.outside] {
            assert_eq!(m.shells[0].faces[0].reversed, rev);
            assert_eq!(m.faces[0].surface, surface);
        }
        volume(
            &boolean_with_sheet_semantics(&stock, &s, TrimSolidBySheet).unwrap(),
            if rev { loss } else { 192. - loss },
        );
        let clipped = cutter(rev, 0.75);
        assert!(boolean_with_sheet_semantics(&stock, &clipped, TrimSolidBySheet).is_err());
    }
}

fn bowl(r2: f64, shear: f64) -> Surface {
    let xx = [0.25, -0.25, 0.25];
    let x = [-0.5, 0., 0.5];
    law(|i, j| xx[i] + 2. * shear * x[i] * x[j] + (1. + shear * shear) * xx[j] - r2)
}
#[test]
fn inner_oval_makes_a_two_face_lens_and_a_closed_hole_in_the_sheet() {
    use brep_core::ruled::slice_solid;
    let base = sheet(0., false);
    let lid = sheet(3., false);
    let stock = slab(&base, &lid);
    for (r2, shear) in [(1. / 16., 0.), (1. / 32., 0.5)] {
        let cap = bowl(r2, shear);
        let delta = 32. * std::f64::consts::PI * r2 * r2;
        let cut = slice_solid(&stock, &cap, 250000).unwrap();
        assert_eq!(cut.partition.seam_count, 4);
        assert_eq!(cut.curves.len(), 4);
        assert_eq!(cut.above.faces.len(), 2);
        assert_eq!(cut.above.edges.len(), 4);
        assert_eq!(cut.outside.faces[0].holes.len(), 1);
        assert!(cut.inside.faces[0].holes.is_empty());
        volume(&cut.above, delta);
        volume(&cut.below, 192. - delta);
        let tool = slab(&base, &cap);
        let lens = partition_boolean(&[&stock, &tool], "difference", 250000).unwrap();
        assert_eq!(lens.model.faces.len(), 2);
        volume(&lens.model, delta);
    }
}

#[test]
fn nested_loops_split_an_annulus_and_keep_two_separate_outer_sheet_components() {
    let (r2, s2) = (1. / 16., 1. / 64.);
    let stock = slab(&sheet(3. - r2 + s2, false), &sheet(3., false));
    let r = brep_core::ruled::slice_solid(&stock, &bowl(r2, 0.), 250000).unwrap();
    assert_eq!(r.partition.seam_count, 8);
    assert_eq!(r.curves.len(), 8);
    assert_eq!(r.inside.faces.len(), 1);
    assert_eq!(r.inside.faces[0].holes.len(), 1);
    assert_eq!(r.outside.shells.len(), 2);
    let v = 32. * std::f64::consts::PI * (r2 * r2 - s2 * s2);
    volume(&r.above, v);
    volume(&r.below, 64. * (r2 - s2) - v);
}

#[test]
fn two_dimples_have_a_bisector_and_overlap_on_a_curved_lune() {
    let dome = |u: f64, r2: f64| {
        let row = [u * u, u * u - u, (1. - u) * (1. - u)];
        law(|i, j| row[i] + [0.25, -0.25, 0.25][j] - r2)
    };
    let base = sheet(0., false);
    let stock = slab(&base, &sheet(3., false));
    let a = slab(&base, &dome(0.25, 1. / 64.));
    let b = slab(&base, &dome(0.75, 1. / 64.));
    let r = partition_boolean(&[&stock, &a, &b], "intersection", 250000).unwrap();
    // The domes also exchange order at u=1/2 outside the material.
    assert_eq!(r.partition.seam_count, 9);
    assert_eq!(r.partition.holes.iter().flatten().count(), 2);
    volume(&r.model, 192. - 64. * std::f64::consts::PI / 4096.);
    let g = slab(&base, &dome(0.375, 1. / 16.));
    let h = slab(&base, &dome(0.625, 1. / 16.));
    // Two parabolic caps of radius 1/4. Integrate the larger deficit
    // separately on each side of u=1/2. The limits in local coordinates
    // are -1 and 1/2. The irrational end ordinates must match exactly.
    let cut = partition_boolean(&[&stock, &g, &h], "intersection", 250000).unwrap();
    let loss = std::f64::consts::PI / 6. + 3. * 3f64.sqrt() / 32.;
    volume(&cut.model, 192. - loss);
    for sign in [-1., 1.] {
        let y = 4. + sign * 3f64.sqrt();
        assert_eq!(
            cut.model
                .vertices
                .iter()
                .filter(|v| (v.point[0] - 4.).abs() < 1e-10
                    && (v.point[1] - y).abs() < 1e-10
                    && v.point[2] > 3.)
                .count(),
            1
        );
    }
}

#[test]
fn separated_inner_loops_have_a_single_common_parent() {
    let block = |x: f64, shift: f64| {
        let row = [x * x, x * x - x, (1. - x) * (1. - x)];
        law(|i, j| shift + row[i] + [0.25, -0.25, 0.25][j] - 1. / 64.)
    };
    let a = sheet(0., false);
    let b = block(0.25, -3.);
    let c = sheet(3., false);
    let d = block(0.75, 0.);
    let p = nurbs_intersect::partition_ruled_surfaces(&[&a, &b, &c, &d], 250000).unwrap();
    assert_eq!(p.panels.len(), 3);
    assert_eq!(p.holes[0].len(), 2);
    assert_eq!(p.seam_count, 8);
    for i in 1..=2 {
        assert!(p.panels[i].iter().all(|r| r.adjacent_panel == Some(0)));
    }
    let near = block(0.375, 0.);
    let both = nurbs_intersect::partition_ruled_surfaces(&[&a, &b, &c, &near], 250000).unwrap();
    let order = both
        .levels
        .iter()
        .map(|v| v.iter().flatten().copied().collect::<Vec<_>>())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        order,
        std::collections::BTreeSet::from([
            vec![0, 1, 2, 3],
            vec![1, 0, 2, 3],
            vec![0, 1, 3, 2],
            vec![1, 0, 3, 2]
        ])
    );
    assert!(nurbs_intersect::partition_ruled_surfaces(&[&a, &b, &c, &near], 64).is_err());
}

fn reclock(s: &Surface) -> Surface {
    use nurbs_core::{surface::Axis, surface_edit};
    let mut s =
        surface_edit::transpose(&surface_edit::insert(s, Axis::U, 0.5, 1).unwrap()).unwrap();
    s.knots_u.iter_mut().for_each(|v| *v = 4. * *v - 3.);
    s.knots_v.iter_mut().for_each(|v| *v = 2. * *v + 8.);
    s.weights.iter_mut().flatten().for_each(|v| *v *= 4.);
    s
}
#[test]
fn transverse_seam_has_independent_native_clocks_on_each_side() {
    let bottom = sheet(0., false);
    let top = sheet(3., false);
    let stock = slab(&bottom, &top);
    let cutter = reclock(&sheet(3., true));
    let slice = brep_core::ruled::slice_solid(&stock, &cutter, 250000).unwrap();
    let map = slice.partition.maps[2];
    assert!(map.transpose && map.opposite_normals);
    assert_eq!(slice.curves.len(), 2);
    assert!(slice.inside.faces.iter().all(|face| face.surface == cutter));
    assert!(
        slice
            .inside
            .shells
            .iter()
            .flat_map(|s| &s.faces)
            .all(|f| !f.reversed)
    );
    let loss = 32. * 43. / 240.;
    volume(&slice.below, loss);
    volume(&slice.above, 192. - loss);
    let other = slab(&reclock(&bottom), &cutter);
    let r = partition_boolean(&[&stock, &other], "difference", 250000).unwrap();
    volume(&r.model, loss);
    let q = partition_boolean(&[&other, &stock], "intersection", 250000).unwrap();
    volume(&q.model, 192. - loss);
}

#[test]
fn weights_need_not_be_proportional_and_degrees_may_differ() {
    let stock = slab(&sheet(0., false), &sheet(3., false));
    let mut tool = bezier(
        [0., 2., 8.]
            .iter()
            .map(|&x| {
                [0., 8.]
                    .iter()
                    .map(|&y| vec![x, y, 1. + x * y / 256.])
                    .collect()
            })
            .collect(),
        None,
    )
    .unwrap();
    // W=1+2u. X=8u(1+2u) has Bernstein coefficients 0,4,24.
    tool.weights = vec![vec![1.; 2], vec![2.; 2], vec![3.; 2]];
    let r = brep_core::ruled::slice_solid(&stock, &tool, 250000).unwrap();
    volume(&r.below, 64.);
    volume(&r.above, 128.);
    assert_eq!(r.inside.faces[0].surface, tool);
}

#[test]
fn a_region_dag_reuses_a_cutting_lens_and_preserves_orientation() {
    use brep_core::ruled::{Rule::*, Side::*, build_regions};
    let (a, b, c) = (sheet(0., false), sheet(3., false), bowl(1. / 16., 0.));
    let sheets = [&a, &b, &c];
    let eval = |rules: &[_]| build_regions(&sheets, rules, 1e-6, 250000);
    let region = Between(0, 1, None);
    let lens = Between(1, 2, Some(Below));
    let v = std::f64::consts::PI / 8.;
    volume(&eval(&[lens]).unwrap().model, v);
    volume(
        &eval(&[region, lens, Difference(0, 1)]).unwrap().model,
        192. - v,
    );
    volume(
        &eval(&[region, lens, Difference(0, 1), Union(2, 1)])
            .unwrap()
            .model,
        192.,
    );
    volume(&eval(&[region, Clip(0, 2, Above)]).unwrap().model, v);
    assert!(
        eval(&[region, lens, Intersection(0, 1), Xor(1, 2)])
            .unwrap()
            .model
            .is_empty()
    );
    for bad in [
        vec![],
        vec![Between(0, 3, None)],
        vec![Union(0, 0)],
        vec![region, Clip(1, 0, Above)],
        vec![region; 65],
    ] {
        assert!(eval(&bad).is_err());
    }
}

#[test]
fn a_pocket_can_be_sectioned_again_through_its_remaining_stock() {
    use brep_core::ruled::{Rule::*, Side::*, slice_regions};
    let (a, b, c) = (sheet(0., false), sheet(3., false), bowl(1. / 16., 0.));
    let sheets = [&a, &b, &c];
    let cut = sheet(3. - 1. / 32., false);
    let steps = [
        Between(0, 1, None),
        Between(1, 2, Some(Below)),
        Difference(0, 1),
    ];
    let r = slice_regions(&sheets, &steps, &cut, 1e-6, 250000).unwrap();
    assert_eq!(r.partition.seam_count, 8);
    assert_eq!(r.curves.len(), 4);
    assert_eq!(r.outside.faces.len(), 1);
    let loss = std::f64::consts::PI / 8.;
    volume(&r.below, 190. - loss / 4.);
    volume(&r.above, 2. - 3. * loss / 4.);
    assert!(slice_regions(&sheets, &[Between(1, 3, None)], &cut, 1e-6, 250000).is_err());
}

#[test]
fn a_semicircular_cut_reaches_the_rim_and_has_the_right_half_volume() {
    let horizontal = [0., 0., 1.];
    let transverse = [0.25, -0.25, 0.25];
    let tool = law(|i, j| horizontal[i] + transverse[j] - 1. / 16.);
    let stock = slab(&sheet(0., false), &sheet(3., false));
    let r = brep_core::ruled::slice_solid(&stock, &tool, 250000).unwrap();
    assert_eq!(r.curves.len(), 2);
    assert!(r.partition.holes.iter().all(Vec::is_empty));
    assert_eq!(r.above.bodies.len(), 1);
    let v = std::f64::consts::PI / 16.;
    volume(&r.above, v);
    volume(&r.below, 192. - v);
}
#[test]
fn an_oval_crosses_an_inserted_knot_without_flattening_its_arc() {
    use nurbs_core::{surface::Axis, surface_edit};
    let stock = slab(&sheet(0., false), &sheet(3., false));
    let cap = surface_edit::insert(&bowl(1. / 16., 0.), Axis::U, 0.375, 1).unwrap();
    let r = brep_core::ruled::slice_solid(&stock, &cap, 250000).unwrap();
    assert!(r.curves.len() >= 4);
    assert!(r.inside.faces.iter().all(|f| f.surface == cap));
    volume(&r.above, std::f64::consts::PI / 8.);
    volume(&r.below, 192. - std::f64::consts::PI / 8.);
}

#[test]
fn an_irrational_tangent_abscissa_is_registered_on_both_sides_of_the_cut() {
    let half = [0., 0., 1.];
    let cross = [0.25, -0.25, 0.25];
    let cap = law(|i, j| half[i] + cross[j] - 1. / 32.);
    let m = slab(&sheet(0., false), &sheet(3., false));
    let r = brep_core::ruled::slice_solid(&m, &cap, 250000).unwrap();
    let v = std::f64::consts::PI / 64.;
    volume(&r.above, v);
    volume(&r.below, 192. - v);
    assert_eq!(r.curves.len(), 2);
    let x = 2f64.sqrt();
    assert!(r.curves.iter().all(|c| {
        [0, c.degree]
            .iter()
            .any(|&i| (c.control_points[i][0] - x).abs() < 1e-12 && c.control_points[i][1] == 4.)
    }));
}
#[test]
fn an_irrational_vertical_generator_and_a_rational_graph_share_one_vertex() {
    use brep_core::ruled::{Rule::*, build_regions};
    let a = sheet(3., false);
    let b = law(|i, _| [0., 0., 1.][i] - 0.5);
    let c = law(|_, j| [0., 0.5, 1.][j] - 0.5);
    let m = build_regions(
        &[&a, &b, &c],
        &[Between(0, 1, None), Between(0, 2, None), Intersection(0, 1)],
        1e-6,
        250000,
    )
    .unwrap();
    assert_eq!(m.model.bodies.len(), 2);
    m.model.validate_continuous(200000).unwrap();
    assert!(
        m.partition
            .panels
            .iter()
            .flatten()
            .any(|r| r.ranks[0] == r.ranks[1] && r.seam)
    );
}
