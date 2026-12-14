use super::*;
use brep_core::healing::edge_sew::{FreeSewBudget, sew_free_edges_bounded};

fn budget() -> FreeSewBudget {
    FreeSewBudget {
        user_cap_mm: 1e-4,
        cumulative_cap_mm: 1e-4,
        max_candidates: 64,
        max_pair_checks: 10_000,
        require_closed: true,
    }
}

#[test]
fn lid_closure_is_atomic_under_both_caps() {
    let tol = cuboid().tolerance_mm;
    let gap = 0.25 * tol;
    let model = lid_box(gap);
    let immutable = model.clone();
    let (output, report) = sew_free_edges_bounded(&model, budget(), None).unwrap();
    assert_eq!(
        (
            report.stage.fixed,
            report.stage.skipped,
            report.stage.remaining
        ),
        (4, 0, 0)
    );
    assert_eq!(
        report
            .records
            .iter()
            .map(|r| r.proof.merges.len())
            .sum::<usize>(),
        4
    );
    assert!(report.records.iter().all(|r| r.proof.cells > 0
        && r.proof.curve_upper_mm >= gap * 0.99
        && r.proof.curve_upper_mm <= r.proof.tolerance_mm
        && r.proof.tolerance_mm <= tol));
    assert!((report.cumulative_upper_mm - 4. * gap).abs() < 1e-13);
    assert_ne!(report.input_hash, report.output_hash);
    assert!((volume(&output) - 24.).abs() < 1e-4);
    for narrower in [
        FreeSewBudget {
            user_cap_mm: gap / 2.,
            ..budget()
        },
        FreeSewBudget {
            cumulative_cap_mm: gap * 3.5,
            ..budget()
        },
        FreeSewBudget {
            max_pair_checks: 1,
            ..budget()
        },
        FreeSewBudget {
            max_candidates: 3,
            ..budget()
        },
    ] {
        assert!(sew_free_edges_bounded(&model, narrower, None).is_err());
    }
    assert_eq!(model, immutable);
    let (unchanged, report) = sew_free_edges_bounded(
        &model,
        FreeSewBudget {
            user_cap_mm: gap / 2.,
            require_closed: false,
            ..budget()
        },
        None,
    )
    .unwrap();
    assert_eq!(unchanged, model);
    assert_eq!(
        (
            report.stage.fixed,
            report.stage.skipped,
            report.stage.remaining
        ),
        (0, 4, 8)
    );
    assert_eq!(report.input_hash, report.output_hash);
}

#[test]
fn explicit_t_joint_inherits_the_strictest_local_limit_and_reports_cuts() {
    let mut model = t_box();
    let tol = model.tolerance_mm;
    model
        .1
        .local_tolerances_mm
        .insert(model.1.edges[13], tol * 0.8);
    model
        .1
        .local_tolerances_mm
        .insert(model.1.edges[0], tol * 0.5);
    let (out, report) = sew_free_edges_bounded(
        &model,
        FreeSewBudget {
            cumulative_cap_mm: 0.,
            ..budget()
        },
        Some((13, &[0, 12])),
    )
    .unwrap();
    assert_eq!(report.cumulative_upper_mm, 0.);
    let record = &report.records[0];
    assert_eq!(record.dropped, model.1.edges[13]);
    assert_eq!(record.kept, [model.1.edges[0], model.1.edges[12]]);
    assert_eq!(record.cuts.len(), 1);
    assert!((record.cuts[0] - 0.25).abs() < 1e-9);
    assert_eq!(out.1.local_tolerances_mm[&record.kept[0]], tol * 0.5);
    assert_eq!(out.1.local_tolerances_mm[&record.kept[1]], tol * 0.8);
    let mut tampered = out.clone();
    tampered.1.local_tolerances_mm.clear();
    let (_, chain) = sew_edge_chain(&model, 13, &[0, 12]).unwrap();
    assert!(verify_sewn_chain(&model, &chain, &tampered).is_err());
    assert!(sew_free_edges_bounded(&model, budget(), Some((13, &[12, 0]))).is_err());
}

#[test]
fn independent_occurrences_preserve_names_limits_and_sewn_markers() {
    let mut part = slit_box();
    let limit = part.tolerance_mm * 0.75;
    let edge = part.1.edges[1];
    part.1.local_tolerances_mm.insert(edge, limit);
    part.1.sewed_edges.insert(edge);
    let join = || Model::sheet_compound(vec![part.clone(), part.clone()]).unwrap();
    let (combined, remaps) = join();
    assert!(remaps[0].is_empty());
    let duplicate = remaps[1][&edge];
    assert_ne!(edge, duplicate);
    assert_eq!(combined.1.edges[1 + part.edges.len()], duplicate);
    for id in [edge, duplicate] {
        assert_eq!(combined.1.local_tolerances_mm[&id], limit);
        assert!(combined.1.sewed_edges.contains(&id));
    }
    assert!(combined.persistent_naming_complete());
    assert_eq!((combined.clone(), remaps), join());
    let (safe, report) = sew_free_edges_bounded(
        &combined,
        FreeSewBudget {
            require_closed: false,
            ..budget()
        },
        None,
    )
    .unwrap();
    assert_eq!(safe, combined);
    assert_eq!(report.stage.fixed, 0);
    assert!(report.stage.skipped > 0);
    assert!(Model::sheet_compound(vec![cuboid()]).is_err());
    assert!(Model::sheet_compound(Vec::new()).is_err());
}

#[test]
fn adjacent_planar_sheets_sew_without_replacing_surfaces() {
    use brep_core::{
        retained_uv_boolean::build_uv_region_sheet,
        same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
    };
    let base = cuboid();
    let surface = &base.faces[0].surface;
    let sheet = |a, b| {
        build_uv_region_sheet(
            surface,
            &[UvRegion {
                outer: vec![[a, 0.], [b, 0.], [b, 1.], [a, 1.]],
                holes: vec![],
            }],
            false,
            base.tolerance_mm,
            SameSurfaceUvLimits::default(),
        )
        .unwrap()
    };
    let (model, _) = Model::sheet_compound(vec![sheet(0., 0.5), sheet(0.5, 1.)]).unwrap();
    let (sewn, report) = sew_free_edges_bounded(
        &model,
        FreeSewBudget {
            require_closed: false,
            ..budget()
        },
        None,
    )
    .unwrap();
    assert_eq!(
        (report.stage.fixed, report.stage.remaining),
        (1, 6),
        "{:?}",
        report.stage
    );
    assert_eq!(
        (
            sewn.faces.len(),
            sewn.shells.len(),
            sewn.vertices.len(),
            sewn.edges.len()
        ),
        (2, 1, 6, 7)
    );
    assert_eq!(sewn.faces, model.faces);
    assert!(sewn.persistent_naming_complete());
    sewn.validate_continuous(100_000).unwrap();
    assert!(sew_free_edges_bounded(&model, budget(), None).is_err());
}
