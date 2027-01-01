//! Stateless CAD operations shared by the geometry bridge and a disposable
//! native process. No filesystem paths, application state or mesh fallbacks.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
use bridge_codec::{Result, Routed, Value, input, op};
mod analytic;
mod bezier;
mod bore;
mod contact;
mod derivatives;
mod direct;
mod edge_chords;
mod editing;
pub use edge_chords::edge_chord_report;
mod exchange;
pub use exchange::{document_unit, face_attributes, import_step_with_scene, trim_repairs, write_assembly};
mod faces;
mod feature_history;
mod free_edges;
pub mod full_round;
mod graph;
pub mod intersections;
mod material;
mod models;
mod moments;
pub mod patches;
mod pcurves;
mod recognition;
mod ridge_corner;
mod ruled;
mod self_surface;
mod sewing;
mod shell;
mod solids;
mod spline_keys;
mod spline_step;
pub mod step_lod0;
pub mod step_pmi;
mod subdivision_body;
mod wrap;

/// Route only the tools authored in this domain. Intersection routing in the
/// full bridge also includes its separate original-source proof operations.
pub fn dispatch(v: Value) -> Routed {
    let result = match op(&v) {
        "nurbs_patches_tessellate" => patches::request(&v),
        "nurbs_extract_bezier" => bezier::extract(&v),
        "nurbs_derivatives" => derivatives::evaluate(&v),
        "nurbs_extend_curve" | "nurbs_extend_surface" => editing::extend(&v),
        "nurbs_graph_clearance" => graph::clearance(&v),
        "brep_make_graph_solid" => graph::solid(&v),
        "subdivision_to_brep" => subdivision_body::body(&v),
        "brep_make_primitive" => solids::primitive(&v),
        "brep_move_with_clearance" => solids::move_with_clearance(v),
        "brep_turn_with_clearance" => solids::turn_with_clearance(v),
        "brep_assemble_solids" => solids::assemble(v),
        "brep_check_clearance" => solids::clearance(v),
        "brep_solid_boolean" => solids::boolean(v),
        "nurbs_quadratic_contacts" => intersections::dispatch(v),
        "nurbs_normal_margin" => self_surface::normal_margin(v),
        "nurbs_surface_self_intersection_audit" => self_surface::run(v),
        "nurbs_surface_iso_self_intersection_audit" => self_surface::run_iso(v),
        "brep_feature_history" => feature_history::run(v),
        "brep_direct_history" => direct::journal(v),
        "brep_direct_edit" => direct::run(v),
        "brep_edge_chords" => edge_chords::run(v),
        "brep_wrap_profile" => wrap::run(v),
        "brep_unwrap_wall" => wrap::unwrap(v),
        "brep_finish_bore" => bore::run(v),
        "brep_ridge_corner" => ridge_corner::run(v),
        "brep_miter_shell" => shell::miter(v),
        "nurbs_ruled_volume" => shell::volume(&v),
        "nurbs_ruled_partition" => ruled::partition(v),
        "brep_ruled_partition_boolean" => ruled::cut(v),
        "brep_ruled_slice" => ruled::slice(v),
        "brep_ruled_regions" => ruled::regions(v, false),
        "brep_ruled_slice_regions" => ruled::regions(v, true),
        "nurbs_ruled_stack" => ruled::inspect(v),
        "brep_make_ruled_solid" => ruled::solid(v),
        "brep_ruled_boolean" => ruled::boolean(v),
        "brep_thicken_surface" => shell::thicken(&v),
        "brep_full_round" => full_round::request(v),
        "brep_graph_snapshot" => graph::snapshot(v),
        "brep_graph_boolean" => graph::boolean(v),
        "nurbs_recognize_surface" => recognition::query(&v),
        "nurbs_reduce_revolved_surface" => recognition::reduce(v),
        "nurbs_analytic_section" => analytic::section(&v),
        "nurbs_graph_section" => graph::section(&v),
        "nurbs_restrict_surface" => editing::restrict(&v),
        "nurbs_lift_pcurve" => pcurves::lift(&v),
        "nurbs_verify_edge" => pcurves::verify(&v),
        "brep_sample_loop" => pcurves::sample_loop(v),
        "nurbs_partition_surface" => editing::partition(&v),
        "nurbs_compare_surfaces" => editing::compare(&v),
        "nurbs_affine_chart" => editing::chart(&v),
        "nurbs_export_step_splines" => spline_step::export(v),
        "nurbs_import_step_splines" => spline_step::import(&v),
        "brep_exchange_export" => exchange::export(v),
        "brep_step_pmi" => step_pmi::run(v),
        "brep_nurbs_export_step_lod0" => step_lod0::export(v),
        // The full bridge adds the scene.
        "brep_exchange_import" if v["scene"].as_bool() != Some(true) => exchange::import(&v),
        "brep_export_step_assembly" => exchange::export_assembly(v),
        "brep_import_step_assembly" => exchange::import_assembly(&v),
        "nurbs_trimmed_moments" => moments::surface(v),
        "brep_extract_body" => moments::extract(v),
        "brep_mass_bounds" => moments::bounds(v),
        "brep_support_contact" => contact::support(v),
        "brep_make_box" => models::cuboid(&v),
        "brep_make_uv_sheet" => models::sheet(&v),
        "brep_route_face_pairs" => faces::route(v),
        "brep_partition_face" => faces::partition(v),
        "brep_merge_faces" => faces::merge(v),
        "brep_sheet_boolean" => models::boolean(v),
        "brep_check_faces" => sewing::check_faces(v),
        "brep_inspect_defects" => sewing::diagnostics(v),
        "brep_sew" => sewing::sew(v),
        "brep_rebuild_material" => material::rebuild(v),
        "brep_qualify_closed" => material::inspect(v),
        "brep_classify_point" => material::query(v, false),
        "brep_ray_material" => material::query(v, true),
        "brep_sheet_compound" => free_edges::compound(v),
        "brep_free_edges" => free_edges::inspect(v),
        "brep_split_edge" => free_edges::split(v),
        "brep_sew_free_edges" => free_edges::sew(v),
        "brep_close_gaps" => free_edges::close(v),
        "brep_fill_holes" => free_edges::fill(v),
        "brep_verify_sewn_chain" => free_edges::verify(v),
        "brep_repair_surface_seams" => models::heal(v),
        "brep_validate_continuous" => models::validate(v),
        _ => return Routed::Unhandled(v),
    };
    Routed::Handled(result)
}

/// The native command accepts only the in-memory CAD contract. Keep the
/// same typed response envelope and operation names used by geometry-bridge.
pub fn request(v: Value) -> Result<Value> {
    match dispatch(v) {
        Routed::Handled(result) => result,
        Routed::Unhandled(v) => match op(&v) {
            "brep_nurbs_import_step_lod0" => step_lod0::import(v),
            "brep_nurbs_step_lod0_hausdorff_estimate" => step_lod0::hausdorff_estimate(v),
            name if name.starts_with("brep_intersect_")
                || name.starts_with("brep_intersection_trace_") =>
            {
                intersections::dispatch(v)
            }
            _ => Err(input("Unknown native CAD operation")),
        },
    }
}
