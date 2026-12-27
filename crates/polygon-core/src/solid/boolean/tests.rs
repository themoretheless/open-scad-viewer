use super::*;
pub(super) fn cube(low: Point, high: Point) -> Mesh {
    let mut positions = Vec::new();
    for [x, y, z] in [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ] {
        positions.extend([
            if x == 0 { low[0] } else { high[0] },
            if y == 0 { low[1] } else { high[1] },
            if z == 0 { low[2] } else { high[2] },
        ]);
    }
    Mesh {
        positions,
        indices: vec![
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7,
            6, 3, 0, 4, 3, 4, 7,
        ],
        uv: None,
    }
}
/// The surface of unit cubes at the given places, welded at common corners.
pub(super) fn cubes(cells: &[[i32; 3]]) -> Mesh {
    let mut mesh = crate::solid::primitives::empty();
    let mut ids = BTreeMap::new();
    for cell in cells {
        for (axis, side) in (0..3).flat_map(|axis| [(axis, 0), (axis, 1)]) {
            let mut beside = *cell;
            beside[axis] += 2 * side - 1;
            if cells.contains(&beside) {
                continue;
            }
            let mut corner = |u: i32, v: i32| {
                let mut at = *cell;
                at[axis] += side;
                at[(axis + 1) % 3] += u;
                at[(axis + 2) % 3] += v;
                let fresh = ids.len();
                *ids.entry(at).or_insert_with(|| {
                    mesh.positions.extend(at.map(f64::from));
                    fresh
                })
            };
            let [a, b, c, d] = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
            mesh.indices.extend(if side == 1 { [a, b, c, a, c, d] } else { [a, c, b, a, d, c] });
        }
    }
    mesh
}
fn run(a: &Mesh, b: &Mesh, op: Operation, volume: f64) -> BuiltMesh {
    let out = boolean(a, b, op, &Options::default()).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    assert!(
        (out.report.signed_volume_mm3 - volume).abs() < 1e-8,
        "{op:?}: {} vs {volume}",
        out.report.signed_volume_mm3
    );
    if volume > 0. {
        assert!(out.report.closed);
        assert_eq!(out.report.boundary_edges, 0);
        assert_eq!(out.report.non_manifold_edges, 0);
        assert_eq!(out.report.orientation_conflicts, 0);
        vertex_manifold(&out.mesh).unwrap();
    } else {
        assert!(out.mesh.indices.is_empty());
        assert!(out.mesh.positions.is_empty());
    }
    assert!(out.mesh.uv.is_none());
    out
}
#[test]
fn overlapping_boxes_all_operations() {
    let a = cube([0., 0., 0.], [2., 2., 2.]);
    let b = cube([1., 1., 1.], [3., 3., 3.]);
    let before = a.positions.clone();
    run(&a, &b, Operation::Union, 15.);
    run(&a, &b, Operation::Intersection, 1.);
    run(&a, &b, Operation::Difference, 7.);
    assert_eq!(a.positions, before);
}
/// How many different coordinates the vertices have along each axis.
pub(super) fn levels(mesh: &Mesh) -> [usize; 3] {
    [0, 1, 2].map(|axis| {
        let along = mesh.positions.iter().skip(axis).step_by(3);
        let mut bits: Vec<_> = along.map(|x| x.to_bits()).collect();
        bits.sort_unstable();
        bits.dedup();
        bits.len()
    })
}
#[test]
fn the_rounding_of_the_input_does_not_choose_the_triangles() {
    let boxes = [
        cube([0.; 3], [2.; 3]),
        cube([0.1, 0.2, 0.3], [2.1, 2.2, 2.3]),
    ];
    let rounded = boxes.clone().map(|mut mesh| {
        for x in &mut mesh.positions {
            *x = f64::from(*x as f32);
        }
        mesh
    });
    for (operation, expected) in [
        (Operation::Union, 4),
        (Operation::Intersection, 2),
        (Operation::Difference, 3),
    ] {
        let [mesh, other] = [&boxes, &rounded]
            .map(|[a, b]| boolean(a, b, operation, &Options::default()).unwrap().mesh);
        assert_eq!(levels(&mesh), [expected; 3], "{operation:?}");
        assert_eq!(levels(&other), [expected; 3], "{operation:?}");
        assert_eq!(mesh.indices, other.indices, "{operation:?}");
    }
}
#[test]
fn coincident_coplanar_and_empty_cases() {
    let a = cube([0.; 3], [2.; 3]);
    let empty = Mesh {
        positions: vec![],
        indices: vec![],
        uv: None,
    };
    run(&a, &a, Operation::Union, 8.);
    run(&a, &a, Operation::Intersection, 8.);
    run(&a, &a, Operation::Difference, 0.);
    run(&empty, &a, Operation::Union, 8.);
    run(&empty, &a, Operation::Difference, 0.);
    run(&a, &empty, Operation::Difference, 8.);
    run(&empty, &a, Operation::Intersection, 0.);
    run(&empty, &empty, Operation::Union, 0.);
}
#[test]
fn disjoint_and_nested_solids_with_cavity() {
    let a = cube([0.; 3], [3.; 3]);
    let b = cube([1.; 3], [2.; 3]);
    let c = cube([4.; 3], [5.; 3]);
    run(&a, &c, Operation::Union, 28.);
    run(&a, &c, Operation::Difference, 27.);
    run(&a, &c, Operation::Intersection, 0.);
    run(&a, &b, Operation::Union, 27.);
    run(&a, &b, Operation::Intersection, 1.);
    let shell = run(&a, &b, Operation::Difference, 26.);
    run(&b, &a, Operation::Difference, 0.);
    run(&shell.mesh, &b, Operation::Union, 27.);
    run(&shell.mesh, &b, Operation::Intersection, 0.);
}
#[test]
fn face_contact_is_regularized_and_lesser_contact_keeps_both_surfaces() {
    let a = cube([0.; 3], [1.; 3]);
    let face = cube([1., 0., 0.], [2., 1., 1.]);
    run(&a, &face, Operation::Union, 2.);
    run(&a, &face, Operation::Intersection, 0.);
    run(&a, &face, Operation::Difference, 1.);
    let small = cube([0.25, 0.25, 0.75], [0.75, 0.75, 1.5]);
    for corner in [[1., 1., 0.], [1.; 3]] {
        let b = cube(corner, corner.map(|x| x + 1.));
        run(&a, &b, Operation::Intersection, 0.);
        run(&a, &b, Operation::Difference, 1.);
        let both = run(&a, &b, Operation::Union, 2.);
        assert_eq!(both.report.self_intersection_status, "checked_with_tolerance");
        // Such a solid takes part in further operations.
        run(&both.mesh, &small, Operation::Union, 2. + 0.25 * 0.5);
        run(&both.mesh, &small, Operation::Difference, 2. - 0.25 * 0.25);
        run(&both.mesh, &a, Operation::Difference, 1.);
        run(&small, &both.mesh, Operation::Intersection, 0.25 * 0.25);
    }
}
#[test]
fn coplanar_partial_overlap_and_rotated_boxes() {
    let a = cube([0.; 3], [2.; 3]);
    let b = cube([1., 0., 0.], [3., 2., 2.]);
    run(&a, &b, Operation::Union, 12.);
    run(&a, &b, Operation::Intersection, 4.);
    run(&a, &b, Operation::Difference, 4.);
    let q = cube([-1.; 3], [1.; 3]);
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let rotated = q
        .transform([
            [s, -s, 0., 0.],
            [s, s, 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ])
        .unwrap();
    let overlap = 16. * (2_f64.sqrt() - 1.);
    run(&q, &rotated, Operation::Intersection, overlap);
    run(&q, &rotated, Operation::Union, 16. - overlap);
    run(&q, &rotated, Operation::Difference, 8. - overlap);
}
#[test]
fn coordinate_normalization_preserves_scale_and_translation() {
    let a = cube([0.; 3], [2.; 3]);
    let b = cube([1.; 3], [3.; 3]);
    for size in [0.01, 1000.] {
        let m = [
            [size, 0., 0., 1e6],
            [0., size, 0., -1e6],
            [0., 0., size, 2e6],
            [0., 0., 0., 1.],
        ];
        let out = boolean(
            &a.transform(m).unwrap(),
            &b.transform(m).unwrap(),
            Operation::Intersection,
            &Options::default(),
        )
        .unwrap();
        assert!((out.report.signed_volume_mm3 / size.powi(3) - 1.).abs() < 1e-6);
    }
}
#[test]
fn rejects_invalid_solids_and_exhausted_budget() {
    let a = cube([0.; 3], [1.; 3]);
    let mut open = a.clone();
    open.indices.truncate(33);
    assert_eq!(
        boolean(&open, &a, Operation::Union, &Options::default())
            .unwrap_err()
            .code,
        "POLYGON_BOOLEAN_INVALID_SOLID"
    );
    let mut inward = a.clone();
    inward.reverse_winding();
    assert!(boolean(&inward, &a, Operation::Union, &Options::default()).is_err());
    assert_eq!(
        boolean(
            &a,
            &a,
            Operation::Union,
            &Options {
                max_work: 1,
                ..Options::default()
            }
        )
        .unwrap_err()
        .code,
        "POLYGON_BOOLEAN_RESOURCE_LIMIT"
    );
    assert!(
        boolean(
            &a,
            &a,
            Operation::Union,
            &Options {
                relative_tolerance: f64::NAN,
                ..Options::default()
            }
        )
        .is_err()
    );
}

#[test]
fn analytic_box_sweep_and_chained_nonconvex_result() {
    let a = cube([0.; 3], [2.; 3]);
    for i in 0..24 {
        let t = i as f64;
        let low = [
            -0.7 + t * 0.13,
            -0.4 + (i % 7) as f64 * 0.31,
            -0.2 + (i % 5) as f64 * 0.37,
        ];
        let high = low.map(|x| x + 1.3);
        let b = cube(low, high);
        let intersection = (0..3)
            .map(|axis| (2_f64.min(high[axis]) - 0_f64.max(low[axis])).max(0.))
            .product::<f64>();
        run(
            &a,
            &b,
            Operation::Union,
            8. + 1.3_f64.powi(3) - intersection,
        );
        run(&a, &b, Operation::Intersection, intersection);
        run(&a, &b, Operation::Difference, 8. - intersection);
    }
    let b = cube([1., 1., 0.], [3., 3., 2.]);
    let joined = run(&a, &b, Operation::Union, 14.);
    let cut = cube([0.5, 0.5, -1.], [1.5, 1.5, 3.]);
    let result = run(&joined.mesh, &cut, Operation::Difference, 12.);
    run(&result.mesh, &cut, Operation::Intersection, 0.);
    assert_eq!(
        result.mesh.indices,
        boolean(
            &joined.mesh,
            &cut,
            Operation::Difference,
            &Options::default()
        )
        .unwrap()
        .mesh
        .indices
    );
}

#[test]
fn rejects_crossing_shells_and_incorrect_component_orientation() {
    fn append(a: &Mesh, b: &Mesh) -> Mesh {
        let mut m = a.clone();
        let offset = m.positions.len() / 3;
        m.positions.extend(&b.positions);
        m.indices.extend(b.indices.iter().map(|i| i + offset));
        m
    }
    let outer = cube([0.; 3], [3.; 3]);
    for bad in [
        append(&outer, &cube([2.; 3], [4.; 3])),
        append(&outer, &cube([1.; 3], [2.; 3])),
    ] {
        assert_eq!(
            boolean(&bad, &outer, Operation::Union, &Options::default())
                .unwrap_err()
                .code,
            "POLYGON_BOOLEAN_INVALID_SOLID"
        );
    }
    let mut reversed = cube([4.; 3], [5.; 3]);
    reversed.reverse_winding();
    assert!(
        boolean(
            &append(&outer, &reversed),
            &outer,
            Operation::Union,
            &Options::default()
        )
        .is_err()
    );
    // The output cap bounds clipped results; identical or separated operands
    // return whole input surfaces and are bounded by the inputs instead.
    assert_eq!(
        boolean(
            &outer,
            &cube([1.; 3], [4.; 3]),
            Operation::Union,
            &Options {
                max_output_triangles: 1,
                ..Options::default()
            }
        )
        .unwrap_err()
        .code,
        "POLYGON_BOOLEAN_RESOURCE_LIMIT"
    );
    assert!(
        boolean(
            &outer,
            &outer,
            Operation::Union,
            &Options {
                max_output_triangles: 1,
                ..Options::default()
            }
        )
        .is_ok()
    );
}

#[test]
fn coincident_solids_with_different_triangulations() {
    let a = cube([0.; 3], [2.; 3]);
    let mut b = a.clone();
    b.indices[..6].copy_from_slice(&[0, 3, 1, 1, 3, 2]);
    run(&a, &b, Operation::Union, 8.);
    run(&a, &b, Operation::Intersection, 8.);
    run(&a, &b, Operation::Difference, 0.);
}

fn translated(mesh: &Mesh, offset: [f64; 3]) -> Mesh {
    mesh.transform([
        [1., 0., 0., offset[0]],
        [0., 1., 0., offset[1]],
        [0., 0., 1., offset[2]],
        [0., 0., 0., 1.],
    ])
    .unwrap()
}

#[test]
fn separated_operands_above_the_bsp_cap_take_the_exact_fast_path() {
    let a = crate::solid::primitives::sphere(10., 96).unwrap();
    let far = translated(&a, [30., 0., 0.]);
    assert!(
        a.indices.len() / 3 + far.indices.len() / 3 > BSP_INPUT_TRIANGLES,
        "fixture must exceed the BSP admission cap"
    );
    let out = boolean(&a, &far, Operation::Union, &Options::default()).unwrap();
    assert_eq!(out.mesh.indices.len(), a.indices.len() + far.indices.len());
    assert!(out.report.closed);
    assert_eq!(out.report.self_intersection_status, "not_checked");
    let kept = boolean(&a, &far, Operation::Difference, &Options::default()).unwrap();
    assert_eq!(kept.mesh.indices.len(), a.indices.len());
    let none = boolean(&a, &far, Operation::Intersection, &Options::default()).unwrap();
    assert!(none.mesh.indices.is_empty());
    // Overlapping operands above the cap go through the arrangement.
    let near = translated(&a, [5., 0., 0.]);
    let joined = boolean(&a, &near, Operation::Union, &Options::default()).unwrap();
    let common = boolean(&a, &near, Operation::Intersection, &Options::default()).unwrap();
    let volume = |r: &BuiltMesh| r.report.signed_volume_mm3;
    let both = 2. * a.inspect().unwrap().signed_volume_mm3;
    assert!((volume(&joined) + volume(&common) - both).abs() < 1e-6);
    // Below the cap the fast path is still audited, as before.
    let small = cube([0.; 3], [1.; 3]);
    let apart = cube([3.; 3], [4.; 3]);
    let audited = boolean(&small, &apart, Operation::Union, &Options::default()).unwrap();
    assert_eq!(
        audited.report.self_intersection_status,
        "checked_with_tolerance"
    );
}

#[test]
fn an_operand_may_touch_itself() {
    // Imported voxels: four faces meet on the common edge of the first two cubes and two rings
    // of faces at the common corner of the last two.
    let voxels = cubes(&[[0, 0, 0], [1, 1, 0], [2, 2, 1]]);
    assert!(validate_solid(&voxels).is_err());
    let bite = cube([-0.5; 3], [0.5; 3]);
    let made = boolean(&voxels, &bite, Operation::Difference, &Options::default()).unwrap().mesh;
    validate_solid(&made).unwrap();
    assert!((made.volume() - 2.875).abs() < 1e-9);
    // An open surface is still no solid.
    let mut open = cube([0.; 3], [1.; 3]);
    open.indices.truncate(33);
    let refused = boolean(&open, &bite, Operation::Union, &Options::default()).unwrap_err();
    assert_eq!(refused.code, "POLYGON_BOOLEAN_INVALID_SOLID");
}
#[test]
fn diagnostic_intersection_returns_original_pair_and_world_point() {
    let mut mesh=cube([0.,0.,0.],[1.,1.,1.]);
    assert!(first_mesh_intersection(&mesh,1e-9,100_000).unwrap().is_none());
    let other=cube([0.5,0.5,0.5],[1.5,1.5,1.5]);
    let offset=mesh.positions.len()/3;
    mesh.positions.extend(other.positions);
    mesh.indices.extend(other.indices.iter().map(|i|i+offset));
    let hit=first_mesh_intersection(&mesh,1e-9,100_000).unwrap().unwrap();
    assert!(hit.triangles[0]<12 && hit.triangles[1]>=12);
    assert!(hit.point.iter().all(|v|*v>=0.5-1e-8 && *v<=1.+1e-8));
    assert!(first_mesh_intersection(&mesh,1e-9,1).is_err());
    for p in mesh.positions.as_chunks_mut::<3>().0{for v in p{*v=*v*1e-4+100.;}}
    let scaled=first_mesh_intersection(&mesh,1e-9,100_000).unwrap().unwrap();
    assert_eq!(hit.triangles,scaled.triangles);
    for i in 0..3 {assert!((scaled.point[i]-(100.+hit.point[i]*1e-4)).abs()<1e-10);}
}

#[test]
fn diagnostic_intersection_distinguishes_shared_edge_from_coplanar_overlap() {
    let mut mesh=Mesh{positions:vec![0.,0.,0., 2.,0.,0., 0.,2.,0., 2.,2.,0.],
        indices:vec![0,1,2, 1,3,2],uv:None};
    assert!(first_mesh_intersection(&mesh,1e-9,1000).unwrap().is_none());
    mesh.indices=vec![0,1,2, 0,1,2];
    assert_eq!(first_mesh_intersection(&mesh,1e-9,1000).unwrap().unwrap().triangles,[0,1]);
    mesh.indices=vec![0,0,1];
    assert!(first_mesh_intersection(&mesh,1e-9,1000).is_err());
}

#[test]
fn diagnostic_intersections_enumerates_separate_defects_and_preserves_partial_results() {
    let mut mesh=Mesh {positions:vec![],indices:vec![],uv:None};
    for x in [0.,10.,20.] {
        let n=mesh.positions.len()/3;
        mesh.positions.extend([x,0.,0.,x+2.,0.,0.,x,2.,0.]);
        mesh.indices.extend([n,n+1,n+2,n,n+1,n+2]);
    }
    let all=mesh_intersections(&mesh,1e-9,1000,100).unwrap();
    assert!(all.complete);assert_eq!(all.stop_reason,None);
    assert_eq!(all.contacts.iter().map(|c|c.triangles).collect::<Vec<_>>(),vec![[0,1],[2,3],[4,5]]);
    let capped=mesh_intersections(&mesh,1e-9,1000,1).unwrap();
    assert!(!capped.complete);assert_eq!(capped.stop_reason,Some("contact-limit"));assert_eq!(capped.contacts.len(),1);
    let partial=mesh_intersections(&mesh,1e-9,6,100).unwrap();
    assert!(!partial.complete);assert_eq!(partial.stop_reason,Some("work-limit"));assert_eq!(partial.work,6);
    assert_eq!(partial.contacts.len(),1);
    let no_result=mesh_intersections(&mesh,1e-9,1,100).unwrap();
    assert!(!no_result.complete);assert!(no_result.contacts.is_empty());
    assert!(mesh_intersections(&mesh,1e-9,100,0).is_err());
}

#[test]
fn diagnostic_intersections_matches_pairwise_checks_and_keeps_valid_adjacency() {
    let mut mesh=cube([0.,0.,0.],[1.,1.,1.]);
    assert!(mesh_intersections(&mesh,1e-9,100_000,1000).unwrap().contacts.is_empty());
    let other=cube([0.5,0.5,0.5],[1.5,1.5,1.5]);let offset=mesh.positions.len()/3;
    mesh.positions.extend(other.positions);mesh.indices.extend(other.indices.iter().map(|i|i+offset));
    let all=mesh_intersections(&mesh,1e-9,100_000,1000).unwrap();assert!(all.complete);assert!(all.contacts.len()>1);
    // Use the same global bounds and original shared indices while checking each pair.
    let mut expected=vec![];
    for a in 0..mesh.indices.len()/3 {for b in a+1..mesh.indices.len()/3 {
        let pair=Mesh {positions:mesh.positions.clone(),indices:[&mesh.indices[a*3..a*3+3],&mesh.indices[b*3..b*3+3]].concat(),uv:None};
        if first_mesh_intersection(&pair,1e-9,1000).unwrap().is_some(){expected.push([a,b]);}
    }}
    assert_eq!(all.contacts.iter().map(|c|c.triangles).collect::<Vec<_>>(),expected);
}

/// Each floor of the lattice is one face with hundreds of holes; the optional merging of its
/// triangles must not cost the result.
#[test]
fn a_lattice_of_forty_bars_joins() {
    let bar = |at: Point, size: Point| {
        let mut mesh = crate::solid::primitives::cube(size, false).unwrap();
        mesh.positions.as_chunks_mut::<3>().0.iter_mut().for_each(|p| *p = std::array::from_fn(|k| p[k] + at[k]));
        mesh
    };
    let mut lattice = crate::solid::primitives::empty();
    for i in 0..20 {
        let t = 5. * f64::from(i);
        for next in [bar([t, 0., 0.], [2., 100., 2.]), bar([0., t, 1.], [100., 2., 2.])] {
            lattice = boolean(&lattice, &next, Operation::Union, &Options::default()).unwrap().mesh;
        }
    }
    let volume = lattice.inspect().unwrap().signed_volume_mm3;
    assert!((volume - (2. * 20. * 400. - 400. * 4.)).abs() < 1e-6, "{volume}");
}

/// Bars along x and bars along y, `up` higher, as two solids of separate bars.
fn crossing_bars(count: u32, up: f64) -> [Mesh; 2] {
    let long = f64::from(count) * 4. + 4.;
    let bars = |bar: &dyn Fn(f64) -> (Point, Point)| {
        let bars: Vec<_> = (0..count)
            .map(|i| {
                let (at, size) = bar(2. + 4. * f64::from(i));
                let mut mesh = crate::solid::primitives::cube(size, false).unwrap();
                mesh.positions.as_chunks_mut::<3>().0.iter_mut().for_each(|p| *p = std::array::from_fn(|k| p[k] + at[k]));
                mesh
            })
            .collect();
        crate::solid::primitives::join(&bars).unwrap()
    };
    [bars(&|t| ([0., t, 0.], [long, 1., 2.])), bars(&|t| ([t, 0., up], [1., long, 2.]))]
}

#[test]
fn grids_of_bars_join_when_the_clipping_trees_or_the_audit_run_out_of_budget() {
    for (count, up) in [(20, 0.5), (20, 0.), (30, 0.)] {
        let [along, across] = crossing_bars(count, up);
        let grid = boolean(&along, &across, Operation::Union, &Options::default()).unwrap();
        let n = f64::from(count);
        let volume = n * 2. * 2. * (4. * n + 4.) - n * n * (2. - up);
        assert!((grid.report.signed_volume_mm3 - volume).abs() < 1e-6 * volume);
        // Flush bars share their top and bottom faces: one outline with a hole per cell.
        assert!(up > 0. || grid.mesh.indices.len() / 3 == triangles_of_a_flush_grid(count as usize));
    }
}

fn triangles_of_a_flush_grid(n: usize) -> usize {
    let (vertices, holes) = (4 * n * n + 8 * n, (n - 1) * (n - 1));
    let face = vertices + 2 * holes - 2;
    let walls = 2 * 2 * n * (n + 1) + 2 * 2 * n;
    2 * face + 2 * walls
}
