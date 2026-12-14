# Незакрытые замечания архитектурного аудита

После блока локальных матриц и STEP (`f2c3a7a89`), выделения операций редактирования NURBS-поверхностей и разделения подсказок для двух вариантов спиннера было 305 замечаний. На 2026-12-12 в рабочем дереве по фактическому размеру файлов закрыто 57 из них (отмечены [x]). Остальные записи отражают исходный срез, а не число текущих ошибок. Актуальное состояние проверяется командой `node scripts/audit-architecture.mjs`.

```text
[x] crates/brep-core/src/body_analysis/analysis/exact_polyhedral_volume.rs: 1012 lines exceeds limit 800; split it — 764 строк
[x] crates/brep-core/src/body_analysis/analysis/exact_polyhedral_volume/spatial_clip.rs: 4917 lines exceeds limit 800; split it — 552 строк
[x] crates/brep-core/src/contact/face_contacts.rs: 987 lines exceeds limit 800; split it — 632 строк
[x] crates/brep-core/src/features/direct_edit/replace.rs: 1042 lines exceeds limit 800; split it — 630 строк
[x] crates/brep-core/src/features/healing/edge_sew.rs: 910 lines exceeds limit 800; split it — 594 строк
crates/brep-core/src/features/region_replacement/central_graph.rs: grew to 943 lines (pinned at 920); oversized files may only shrink
[x] crates/brep-core/src/features/region_replacement/patch_set.rs: 868 lines exceeds limit 800; split it — 676 строк
[x] crates/brep-core/src/model/mixed_root_model/closed_cut/jordan/census/sew.rs: 1082 lines exceeds limit 800; split it — 744 строк
[x] crates/brep-core/src/model/root_model/shell_charts.rs: 1302 lines exceeds limit 800; split it — 786 строк
[x] crates/brep-core/src/parts/thread.rs: 870 lines exceeds limit 800; split it — 642 строк
[x] crates/brep-core/src/parts/thread/sewing.rs: 913 lines exceeds limit 800; split it — 718 строк
[x] crates/brep-core/src/profile/prism.rs: 875 lines exceeds limit 800; split it — 432 строк
[x] crates/brep-intersect/src/sphere_torus/boolean.rs: 814 lines exceeds limit 800; split it — 683 строк
crates/brep-intersect/src/sphere_torus/completeness.rs: grew to 1261 lines (pinned at 995); oversized files may only shrink
[x] crates/brep-intersect/src/sphere_torus/tests.rs: 929 lines exceeds limit 800; split it — 618 строк
crates/cad-step/src/iges_interchange_v2.rs: grew to 2848 lines (pinned at 2688); oversized files may only shrink
crates/cad-step/src/step_interchange_v3.rs: grew to 2915 lines (pinned at 2806); oversized files may only shrink
[x] crates/cad-step/src/step_interchange_v3/import_routes.rs: 2748 lines exceeds limit 800; split it — 454 строк
[x] crates/geometry-bridge/src/abi.rs: 818 lines exceeds limit 800; split it — 648 строк
[x] crates/geometry-bridge/src/brep/nurbs.rs: 1894 lines exceeds limit 800; split it — 692 строк
[x] crates/geometry-bridge/src/brep/tessellation.rs: 805 lines exceeds limit 800; split it — 741 строк
crates/geometry-bridge/src/mesh.rs: 952 lines exceeds limit 800; split it
[x] crates/manifold-core/src/repair.rs: 1288 lines exceeds limit 800; split it — 800 строк
[x] crates/nurbs-core/src/analysis/curve_measure.rs: 8729 lines exceeds limit 800; split it — 790 строк
[x] crates/nurbs-core/src/analysis/surface_injectivity.rs: 827 lines exceeds limit 800; split it — 590 строк
[x] crates/nurbs-core/src/analysis/surface_measure.rs: 2652 lines exceeds limit 800; split it — 774 строк
[x] crates/nurbs-core/src/construct/curves/involute/gear_parameters.rs: 848 lines exceeds limit 800; split it — 769 строк
[x] crates/nurbs-core/src/editing/exact_curve_merge.rs: 1715 lines exceeds limit 800; split it — 562 строк
[x] crates/nurbs-core/src/editing/exact_periodic_surface.rs: 6360 lines exceeds limit 800; split it — 40 строк
[x] crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/mixed/graph_reduction.rs: 883 lines exceeds limit 800; split it — 661 строк
[x] crates/nurbs-core/src/transport/parametric_primitives.rs: 993 lines exceeds limit 800; split it — 577 строк
[x] crates/planar-geometry/src/monotone.rs: 1022 lines exceeds limit 800; split it — 675 строк
[x] crates/rush-frontend/src/lower/signatures.rs: 985 lines exceeds limit 800; split it — 21 строк
crates/value-codec/src/lib.rs: grew to 979 lines (pinned at 958); oversized files may only shrink
[x] scripts/check-browser-smoke.mjs: 1005 lines exceeds limit 500; split it — 413 строк
[x] scripts/check-solid-palette-navigation-browser.mjs: 720 lines exceeds limit 500; split it — 389 строк
[x] scripts/check-sweep-miter-matrix-browser.mjs: 899 lines exceeds limit 500; split it — 445 строк
[x] scripts/qualificationPathRenamesV106.mjs: 2267 lines exceeds limit 500; split it — 5 строк
src/App.svt: grew to 1069 lines (pinned at 894); oversized files may only shrink
src/app/buildCoordinator.ts: grew to 1020 lines (pinned at 911); oversized files may only shrink
src/app/directModeling.ts: 1086 lines exceeds limit 500; split it
src/app/skadisVoronoiBox/skadisScad.ts: 1409 lines exceeds limit 500; split it
src/app/skadisVoronoiBox/validation.ts: 511 lines exceeds limit 500; split it
[x] src/components/InspectPanel.svt: 422 lines exceeds limit 400; split it — 392 строк
[x] src/components/ViewCube.svt: 438 lines exceeds limit 400; split it — 294 строк
[x] src/composables/useViewportDisplayControls.ts: 509 lines exceeds limit 500; split it — 394 строк
[x] src/core/geometryExecution.ts: 3897 lines exceeds limit 500; split it — 459 строк
[x] src/core/openScad2021Contract.ts: 555 lines exceeds limit 500; split it — 463 строк
src/features/DirectModeler.svt: grew to 3843 lines (pinned at 3112); oversized files may only shrink
src/features/MeshModeler/useMeshModeler.ts: 945 lines exceeds limit 500; split it
[x] src/features/SkadisVoronoiGenerator.svt: 407 lines exceeds limit 400; split it — 387 строк
src/features/directModeler/useAdvancedPreview.ts: 572 lines exceeds limit 500; split it
src/features/directModeler/useCommandPalette.ts: 1334 lines exceeds limit 500; split it
src/features/directModeler/useMeasurements.ts: 592 lines exceeds limit 500; split it
src/features/directModeler/useNurbsMatching.ts: 816 lines exceeds limit 500; split it
src/features/directModeler/useSourceBodyTools.ts: 596 lines exceeds limit 500; split it
src/features/directModeler/useViewportLayerAndPolygons.ts: 633 lines exceeds limit 500; split it
[x] src/forma/svet-props.ts: 508 lines exceeds limit 500; split it — 370 строк
[x] src/forma/svet-vnode.ts: 538 lines exceeds limit 500; split it — 470 строк
[x] src/forma/svet.ts: 603 lines exceeds limit 500; split it — 417 строк
[x] src/kernel/geometricG2.ts: 563 lines exceeds limit 500; split it — 237 строк
[x] src/kernel/geometry/brep/core.ts: 716 lines exceeds limit 500; split it — 472 строк
[x] src/kernel/geometry/brepProfile.ts: 651 lines exceeds limit 500; split it — 306 строк
[x] src/kernel/geometry/manifoldAnalysis.ts: 557 lines exceeds limit 500; split it — 366 строк
src/kernel/geometryBuildEngine.ts: grew to 731 lines (pinned at 657); oversized files may only shrink
[x] src/kernel/geometryWorkerProtocol/isGeometryEvaluationResultPayload.ts: 722 lines exceeds limit 500; split it — 432 строк
[x] src/kernel/mainSolidProtocol.ts: 769 lines exceeds limit 500; split it — 52 строк
src/kernel/manifoldPlanBackend.ts: 535 lines exceeds limit 500; split it
[x] src/kernel/nurbsConstructors.ts: 1424 lines exceeds limit 500; split it — 20 строк
[x] src/kernel/solidFaceContacts.ts: 637 lines exceeds limit 500; split it — 495 строк
[x] src/kernel/solidGpuView.ts: 678 lines exceeds limit 500; split it — 496 строк
[x] src/kernel/solidSelfIntersection.ts: 585 lines exceeds limit 500; split it — 396 строк
src/kernel/sourceBody.ts: 584 lines exceeds limit 500; split it
[x] src/kernel/sourceWallCoverageTransport.ts: 576 lines exceeds limit 500; split it — 184 строк
src/kernel/sweep/construction/extendedBrep.ts: 801 lines exceeds limit 500; split it
[x] src/kernel/sweep/viewport/boundaryEvidence.ts: 520 lines exceeds limit 500; split it — 348 строк
[x] src/language/directionalTravelSummary.ts: 1383 lines exceeds limit 500; split it — 104 строк
src/language/openscadCompiler.ts: grew to 987 lines (pinned at 911); oversized files may only shrink
src/language/openscadParser.ts: grew to 1392 lines (pinned at 1120); oversized files may only shrink
src/language/openscadViewerExtensions.ts: 706 lines exceeds limit 500; split it
src/language/rushGraph.ts: 854 lines exceeds limit 500; split it
src/language/rushGraphNurbs.ts: 10878 lines exceeds limit 500; split it
src/language/rushGraphNurbsKernel/createOwnNurbsResolver.ts: 4244 lines exceeds limit 500; split it
src/language/semantic/openScadStablePrimitiveSemantics.ts: 614 lines exceeds limit 500; split it
src/language/semantic/openscadSemanticLowerer/evalNode.ts: 690 lines exceeds limit 500; split it
src/language/semantic/semanticProgramValidator/validateOccurrenceProduction.ts: grew to 935 lines (pinned at 648); oversized files may only shrink
src/language/semantic/semanticProgramValidator/validateSemanticProgramV1.ts: 539 lines exceeds limit 500; split it
src/language/trabecularLattice.ts: 1703 lines exceeds limit 500; split it
src/mcp/directGeometryProtocol/isDirectGeometryBuildRequest.ts: 516 lines exceeds limit 500; split it
src/mcp/manifoldPlanQualificationSupervisor.ts: 503 lines exceeds limit 500; split it
src/render/framePassEncoder/encodeAndSubmitFrame.ts: 548 lines exceeds limit 500; split it
[x] src/render/gpuCsgPrimitives.ts: 573 lines exceeds limit 500; split it — 438 строк
[x] src/render/gpuPicker.ts: 527 lines exceeds limit 500; split it — 434 строк
src/render/recordingRenderer.ts: 693 lines exceeds limit 500; split it
src/render/webgpuRenderer.ts: grew to 2405 lines (pinned at 2274); oversized files may only shrink
[x] src/workers/geometry.worker.ts: 521 lines exceeds limit 500; split it — 449 строк
crates/brep-core/src/body_analysis/shell_distance.rs::distance_between_face_sets@1: function grew to 277 lines (pinned at 274); long functions may only shrink
crates/brep-core/src/body_analysis/shell_thickness/network.rs::construct@1: function grew to 158 lines (pinned at 156); long functions may only shrink
crates/brep-core/src/body_analysis/shell_thickness/planar_network/topology.rs::discover@1: function grew to 171 lines (pinned at 164); long functions may only shrink
crates/brep-core/src/boolean/face_cut/closed.rs::partition_closed@1: function grew to 295 lines (pinned at 263); long functions may only shrink
crates/brep-core/src/boolean/face_cut/fiber_branches.rs::partition_fiber_branches_at_face@1: function grew to 190 lines (pinned at 188); long functions may only shrink
crates/brep-core/src/boolean/face_cut/fiber_network.rs::partition_fiber_network_impl@1: function grew to 156 lines (pinned at 155); long functions may only shrink
crates/brep-core/src/boolean/operations/coincident_faces.rs::merge_coplanar_faces@1: function has 182 lines, limit 150; split it
crates/brep-core/src/boolean/tolerant_boolean/boolean.rs::boolean@1: function grew to 220 lines (pinned at 218); long functions may only shrink
crates/brep-core/src/boolean/trim_sew/authorized_heal_plan.rs::apply_authorized_heal_checked@1: function grew to 171 lines (pinned at 166); long functions may only shrink
crates/brep-core/src/contact/boundary_embedding.rs::advance_inner@1: function grew to 155 lines (pinned at 151); long functions may only shrink
crates/brep-core/src/contact/contact_graft.rs::attach_with_charts@1: function grew to 393 lines (pinned at 386); long functions may only shrink
crates/brep-core/src/contact/sweep_smoothness/complete.rs::all_closed_torus_joins_are_inspected_and_source_edge_mutations_refuse@1: function has 152 lines, limit 150; split it
crates/brep-core/src/contact/sweep_smoothness/complete/interiors/geometric/tests.rs::full_and_classified_g2_join_a_closed_torus_of_two_periodic_bands@1: function has 174 lines, limit 150; split it
crates/brep-core/src/features/edge_partition.rs::partition_all_at_face@1: function grew to 162 lines (pinned at 160); long functions may only shrink
crates/brep-core/src/features/feature_ops/profile_blend.rs::assemble@1: function grew to 164 lines (pinned at 162); long functions may only shrink
crates/brep-core/src/features/feature_ops/region_pattern/qualification.rs::verify_impl@1: function grew to 155 lines (pinned at 151); long functions may only shrink
crates/brep-core/src/features/healing/canonical_cast.rs::cast_canonical_surfaces@1: function grew to 184 lines (pinned at 160); long functions may only shrink
crates/brep-core/src/features/healing/edge_sew.rs::build@1: function has 248 lines, limit 150; split it
crates/brep-core/src/features/healing/edge_sew.rs::verify_sewn_chain@1: function has 311 lines, limit 150; split it
crates/brep-core/src/features/healing_report/algorithm_auto_repair_impl.rs::auto_repair_impl@1: function grew to 192 lines (pinned at 185); long functions may only shrink
crates/brep-core/src/features/region_replacement/central_loft/tests.rs::unequal_radius_center_preserves_the_whole_rim_and_stays_inside_original_stock@1: function grew to 236 lines (pinned at 226); long functions may only shrink
crates/brep-core/src/features/region_replacement/end_runout/body_model.rs::axial_body_model@1: function has 162 lines, limit 150; split it
crates/brep-core/src/features/region_replacement/trihedral_skins.rs::build_strips@1: function grew to 371 lines (pinned at 369); long functions may only shrink
crates/brep-core/src/intersection/ss_face_membership/coedge_roots/cuts/partition/open.rs::qualify_open_ss_path@1: function grew to 159 lines (pinned at 154); long functions may only shrink
crates/brep-core/src/intersection/ss_face_membership/coedge_roots/cuts/partition/open/network.rs::partition_open_ss_network@1: function grew to 199 lines (pinned at 197); long functions may only shrink
crates/brep-core/src/intersection/ss_face_membership/coedge_roots/cuts/partition/open/network/bridges.rs::try_pair@1: function grew to 195 lines (pinned at 193); long functions may only shrink
crates/brep-core/src/minkowski/minkowski3d/curved/atlas/region_brep/model_pocket.rs::certify_model_pocket@1: function has 161 lines, limit 150; split it
crates/brep-core/src/model/face_domain.rs::restricted_periodic_wire_uses_exact_seam_lifts@1: function has 193 lines, limit 150; split it
crates/brep-core/src/model/root_model/chord_boundary.rs::qualify@1: function has 152 lines, limit 150; split it
crates/brep-core/src/model/root_model/face_split.rs::split_impl@1: function has 163 lines, limit 150; split it
crates/brep-core/src/model/root_model/shell_flux.rs::integrate_shell_flux@1: function has 160 lines, limit 150; split it
crates/brep-core/src/parts/analytic/fibered_body.rs::inspect@1: function has 332 lines, limit 150; split it
crates/brep-core/src/profile/prism.rs::extrude_impl@1: function has 263 lines, limit 150; split it
crates/brep-core/src/profile/prism.rs::side_is_proven@1: function grew to 160 lines (pinned at 153); long functions may only shrink
crates/brep-core/src/source_body/source_projective_edge.rs::nonlinear_rational_root_candidates_admit_shared_edge_and_replay@1: function grew to 218 lines (pinned at 214); long functions may only shrink
crates/brep-core/src/source_body/source_wall_coverage.rs::qualify_with_mixed_pair_pass@1: function grew to 382 lines (pinned at 381); long functions may only shrink
crates/brep-core/src/sweep_offset/retained_annular_cap/source_filling.rs::inspect_source@1: function has 194 lines, limit 150; split it
crates/brep-core/src/sweep_offset/retained_annular_cap/source_filling/smooth_tests.rs::smooth_hollow_filled_caps_cover_oblique_rmf_and_curved_frames@1: function has 178 lines, limit 150; split it
crates/brep-core/src/sweep_offset/sweep_boundary_owned/closed/capped_material/tests.rs::different_nonplanar_caps_bind_the_same_hollow_material_and_exact_wall_jets@1: function grew to 213 lines (pinned at 193); long functions may only shrink
crates/brep-core/src/sweep_offset/sweep_boundary_owned/closed/classified.rs::construct_impl@1: function grew to 254 lines (pinned at 252); long functions may only shrink
crates/brep-core/src/sweep_offset/sweep_boundary_owned/closed/classified/tests.rs::run_profiles@1: function grew to 398 lines (pinned at 397); long functions may only shrink
crates/brep-core/src/sweep_offset/sweep_boundary_owned/closed/rational.rs::rational_closed_impl@1: function has 459 lines, limit 150; split it
crates/brep-intersect/src/cone_torus/cone_torus_component.rs::intersect_cone_torus@1: function grew to 230 lines (pinned at 208); long functions may only shrink
crates/brep-intersect/src/cylinder_torus/cylinder_torus_component.rs::intersect_cylinder_torus@1: function grew to 194 lines (pinned at 172); long functions may only shrink
crates/brep-intersect/src/sphere_cone/sphere_cone_component.rs::intersect_sphere_cone@1: function has 156 lines, limit 150; split it
crates/brep-intersect/src/sphere_cone/sphere_cone_component.rs::off_axis@1: function has 205 lines, limit 150; split it
crates/brep-intersect/src/sphere_torus.rs::intersect_sphere_torus@1: function has 185 lines, limit 150; split it
crates/brep-intersect/src/sphere_torus/boolean.rs::pair_boolean@1: function has 188 lines, limit 150; split it
crates/brep-intersect/src/sphere_torus/completeness.rs::crossings@3: function has 178 lines, limit 150; split it
crates/brep-intersect/src/sphere_torus/drill.rs::cylinder_drill_boolean@1: function has 202 lines, limit 150; split it
crates/brep-intersect/src/torus_torus/torus_torus_component.rs::intersect_torus_torus@1: function has 153 lines, limit 150; split it
crates/bridge-svg/src/svg/preflight_inner.rs::preflight_inner@1: function grew to 578 lines (pinned at 573); long functions may only shrink
crates/cad-step/src/iges_interchange_v2/composite_join.rs::join_segments@1: function has 156 lines, limit 150; split it
crates/cad-step/src/step_interchange_v3.rs::surface_v5@1: function has 161 lines, limit 150; split it
crates/cad-step/src/step_pmi/import.rs::import_parsed_pmi@1: function grew to 267 lines (pinned at 266); long functions may only shrink
crates/cad-step/src/step_v3_export.rs::export_step_direct_impl@1: function grew to 580 lines (pinned at 419); long functions may only shrink
crates/gcode-core/src/job.rs::emit_job_widths@1: function has 158 lines, limit 150; split it
crates/geometry-bridge/src/brep/nurbs.rs::exact_periodic_trim_patch_set_density_request@1: function has 440 lines, limit 150; split it
crates/geometry-bridge/src/cad_expression_shell.rs::restore_inner@1: function grew to 275 lines (pinned at 260); long functions may only shrink
crates/geometry-bridge/src/cad_miter_owned.rs::place@1: function grew to 192 lines (pinned at 190); long functions may only shrink
crates/geometry-bridge/src/cad_source_body.rs::restore_using@1: function grew to 448 lines (pinned at 437); long functions may only shrink
crates/geometry-bridge/src/dispatch/brep_spatial_trace.rs::measure@1: function has 509 lines, limit 150; split it
crates/geometry-bridge/src/dispatch/interchange.rs::handle@1: function grew to 492 lines (pinned at 451); long functions may only shrink
crates/geometry-bridge/src/dispatch/nurbs_2.rs::handle@1: function has 180 lines, limit 150; split it
crates/geometry-bridge/src/mesh_analysis.rs::field@1: function has 164 lines, limit 150; split it
crates/manifold-ops/src/decimate.rs::decimate@1: function has 156 lines, limit 150; split it
crates/manifold-ops/src/hull.rs::hull_of@1: function has 183 lines, limit 150; split it
crates/mechanics-core/src/solid_fem.rs::solve@1: function has 197 lines, limit 150; split it
crates/mechanics-core/src/solid_mesh.rs::mesh_surface@1: function has 206 lines, limit 150; split it
crates/nurbs-core/src/analysis/curve_measure.rs::partition_rotating_profiled_obstacles@1: function has 156 lines, limit 150; split it
crates/nurbs-core/src/analysis/surface_correspondence.rs::inspect@1: function grew to 173 lines (pinned at 155); long functions may only shrink
crates/nurbs-core/src/core/integration_tests.rs::unclamped_exact_blossoms_certify_hollow_original_domains@1: function grew to 213 lines (pinned at 181); long functions may only shrink
crates/nurbs-core/src/editing/constrained_surface/adaptive.rs::run@1: function grew to 284 lines (pinned at 280); long functions may only shrink
crates/nurbs-core/src/editing/constrained_surface/network.rs::solve_impl@1: function grew to 218 lines (pinned at 215); long functions may only shrink
crates/nurbs-core/src/editing/constrained_surface/rational.rs::run@1: function grew to 219 lines (pinned at 217); long functions may only shrink
crates/nurbs-core/src/editing/constrained_surface/unparameterized.rs::run@1: function grew to 239 lines (pinned at 235); long functions may only shrink
crates/nurbs-core/src/intersection/certified_curve_surface/original_patch_contacts.rs::original_affine_patch_contacts@1: function grew to 343 lines (pinned at 341); long functions may only shrink
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/closed_branches/cycle/discovery.rs::walk@1: function has 159 lines, limit 150; split it
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/closed_branches/trace/replay.rs::verify@1: function grew to 181 lines (pinned at 176); long functions may only shrink
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/components.rs::connect_mixed_fiber_cover@1: function has 164 lines, limit 150; split it
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/components/discovery.rs::connect_mixed_fiber_cover_automatic@1: function grew to 200 lines (pinned at 172); long functions may only shrink
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/physical_branches/trace.rs::construct_physical_fiber_trace@1: function has 197 lines, limit 150; split it
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/physical_branches/trace/replay.rs::verify@1: function has 222 lines, limit 150; split it
crates/nurbs-core/src/intersection/ss_intersection/fiber_coverage/transition/discovery.rs::discover_fiber_transition@1: function has 159 lines, limit 150; split it
crates/nurbs-core/src/join/radius_transition.rs::run@1: function grew to 238 lines (pinned at 236); long functions may only shrink
crates/nurbs-core/src/join/surface_g1_pcurves.rs::inspect@1: function has 154 lines, limit 150; split it
crates/nurbs-core/src/sweeps/progressive_miter.rs::preview_retained_at@1: function grew to 183 lines (pinned at 175); long functions may only shrink
crates/nurbs-core/src/sweeps/progressive_sweep/approximate.rs::preview_uncached@1: function has 155 lines, limit 150; split it
crates/nurbs-core/src/sweeps/progressive_sweep/authored_error/arc_frame_owned.rs::original_frame_arc_length_section_interpolation_with_rmf_steps@1: function grew to 434 lines (pinned at 405); long functions may only shrink
crates/nurbs-core/src/sweeps/progressive_sweep/authored_error/arc_position_owned.rs::original_arc_length_section_interpolation_with_chord@1: function grew to 267 lines (pinned at 201); long functions may only shrink
crates/nurbs-core/src/sweeps/progressive_sweep/authored_error/guided_interpolation_owned.rs::guided_section_interpolation_mode_with_pose@1: function grew to 420 lines (pinned at 365); long functions may only shrink
crates/nurbs-core/src/sweeps/progressive_sweep/original_smoothness.rs::certify_original_frame_smoothness@1: function grew to 194 lines (pinned at 192); long functions may only shrink
crates/nurbs-core/src/tessellation/shared_tessellation.rs::tessellate_with@1: function has 203 lines, limit 150; split it
crates/nurbs-core/src/tessellation/surface_tessellation.rs::tessellate_with@1: function has 162 lines, limit 150; split it
crates/nurbs-core/src/transport/core_queries.rs::dispatch@1: function has 191 lines, limit 150; split it
crates/nurbs-core/src/transport/curvature_contour_requests.rs::inspect@1: function has 223 lines, limit 150; split it
crates/nurbs-core/src/transport/loft_requests.rs::dispatch@1: function grew to 257 lines (pinned at 178); long functions may only shrink
crates/nurbs-core/src/transport/parametric_primitives.rs::try_dispatch@1: function has 175 lines, limit 150; split it
crates/nurbs-core/src/transport/parametric_primitives.rs::try_dispatch_affine_pipes_and_helicoids@1: function has 196 lines, limit 150; split it
crates/nurbs-core/src/transport/periodic_surface_edits.rs::dispatch@1: function has 230 lines, limit 150; split it
crates/nurbs-core/src/transport/planar_wire_requests.rs::measure_face@1: function has 170 lines, limit 150; split it
crates/nurbs-core/src/transport/plane_branch_queries.rs::inspect@1: function has 245 lines, limit 150; split it
crates/nurbs-core/src/transport/sweep_requests.rs::dispatch@1: function grew to 357 lines (pinned at 352); long functions may only shrink
crates/nurbs-intersect/src/queries/curve_plane.rs::curve_plane@1: function grew to 228 lines (pinned at 212); long functions may only shrink
crates/photogrammetry-core/src/dense/estimation/host_sweep_view.rs::estimate_prepared@1: function grew to 303 lines (pinned at 288); long functions may only shrink
crates/photogrammetry-core/src/pipeline/grow.rs::grow@1: function grew to 268 lines (pinned at 267); long functions may only shrink
crates/rush-frontend/src/lower/operation/signature_ops.rs::lower_signature_argument@1: function has 157 lines, limit 150; split it
crates/rush-frontend/src/lower/signatures.rs::signature@1: function grew to 985 lines (pinned at 175); long functions may only shrink
crates/rush-runtime/src/nurbs/compile.rs::normalize@1: function grew to 171 lines (pinned at 161); long functions may only shrink
crates/rush-runtime/src/nurbs/compile.rs::visit@1: function has 166 lines, limit 150; split it
crates/rush-runtime/src/nurbs/compile.rs::compile@1: function grew to 249 lines (pinned at 178); long functions may only shrink
crates/rush-runtime/src/nurbs/compile_text.rs::compile_text@1: function grew to 497 lines (pinned at 370); long functions may only shrink
crates/rush-runtime/src/schema/node.rs::node@1: function grew to 207 lines (pinned at 204); long functions may only shrink
crates/rush-runtime/src/schema/validate.rs::rule@1: function grew to 313 lines (pinned at 299); long functions may only shrink
crates/rush-runtime/src/sketch.rs::solve@1: function has 207 lines, limit 150; split it
crates/sketch-core/src/dr.rs::plan_dr@1: function grew to 234 lines (pinned at 220); long functions may only shrink
crates/slicer-core/src/adhesion_and_support.rs::plan_layers_core@1: function has 234 lines, limit 150; split it
src/app/directModeling.ts::directDocumentValidation@1: function grew to 359 lines (pinned at 180); long functions may only shrink
src/app/modelingSnaps.ts::resolveModelingSnap@1: function has 194 lines, limit 150; split it
src/app/skadisVoronoiBox/skadisScad.ts::emitPanelsAndCorners@1: function has 208 lines, limit 150; split it
src/app/skadisVoronoiBox/skadisScad.ts::emitSkadisVoronoiScad@1: function has 800 lines, limit 150; split it
src/composables/useBuildAndRendererLifecycle.ts::useBuildAndRendererLifecycle@1: function grew to 385 lines (pinned at 304); long functions may only shrink
src/composables/useBuildAndRendererLifecycle/rendererOperations.ts::createRendererOperations@1: function grew to 350 lines (pinned at 309); long functions may only shrink
src/composables/useViewportDisplayControls.ts::useViewportDisplayControls@1: function grew to 456 lines (pinned at 423); long functions may only shrink
src/composables/useWorkspaceFileActions.ts::useWorkspaceFileActions@1: function grew to 379 lines (pinned at 224); long functions may only shrink
src/composables/useWorkspaceModes.ts::useWorkspaceModes@1: function has 151 lines, limit 150; split it
src/core/valueBinaryCodec.ts::encodeBinary@1: function has 156 lines, limit 150; split it
src/exchange/glbExport.ts::encodeGlb@1: function has 164 lines, limit 150; split it
src/exchange/openScadImport/parseOpenScadDxfQueryMetadata.ts::parseOpenScadDxfIntermediate@1: function grew to 182 lines (pinned at 154); long functions may only shrink
src/exchange/openScadImport/parseXml.ts::parseXml@1: function grew to 238 lines (pinned at 188); long functions may only shrink
src/features/MeshModeler/useMeshModeler.ts::useMeshModeler@1: function grew to 915 lines (pinned at 386); long functions may only shrink
src/features/MeshModeler/useMeshModeler.ts::(anonymous)@30: function has 157 lines, limit 150; split it
src/features/MeshModeler/useMeshModeler/meshCommands.ts::createMeshCommands@1: function grew to 434 lines (pinned at 315); long functions may only shrink
src/features/MeshModeler/useMeshModeler/meshInteraction.ts::createMeshInteraction@1: function has 249 lines, limit 150; split it
src/features/directModeler/useAdvancedPreview.ts::useAdvancedPreview@1: function has 279 lines, limit 150; split it
src/features/directModeler/useBooleanOperations.ts::useBooleanOperations@1: function has 209 lines, limit 150; split it
src/features/directModeler/useCommandPalette.ts::useCommandPalette@1: function grew to 1013 lines (pinned at 179); long functions may only shrink
src/features/directModeler/useCommandPalette.ts::(anonymous)@8: function has 720 lines, limit 150; split it
src/features/directModeler/useDiagnostics.ts::useDiagnostics@1: function has 333 lines, limit 150; split it
src/features/directModeler/useDisplayAndSnapQueues.ts::useDisplayAndSnapQueues@1: function grew to 363 lines (pinned at 349); long functions may only shrink
src/features/directModeler/useDraftPersistence.ts::useDraftPersistence@1: function grew to 412 lines (pinned at 381); long functions may only shrink
src/features/directModeler/useFileExchange.ts::useFileExchange@1: function grew to 399 lines (pinned at 340); long functions may only shrink
src/features/directModeler/useMeasurements.ts::useMeasurements@1: function grew to 560 lines (pinned at 176); long functions may only shrink
src/features/directModeler/useNurbsMatching.ts::useNurbsMatching@1: function grew to 593 lines (pinned at 164); long functions may only shrink
src/features/directModeler/usePrimitives.ts::usePrimitives@1: function has 283 lines, limit 150; split it
src/features/directModeler/useSourceBodyTools.ts::useSourceBodyTools@1: function grew to 568 lines (pinned at 177); long functions may only shrink
src/features/directModeler/useSourceDisplay.ts::useSourceDisplay@1: function has 197 lines, limit 150; split it
src/features/directModeler/useSvgExchange.ts::useSvgExchange@1: function grew to 169 lines (pinned at 158); long functions may only shrink
src/features/directModeler/useViewportLayerAndPolygons.ts::useViewportLayerAndPolygons@1: function grew to 565 lines (pinned at 433); long functions may only shrink
src/features/directModeler/useViewportLayerAndPolygons/viewportOperations.ts::createViewportOperations@1: function grew to 333 lines (pinned at 295); long functions may only shrink
src/forma/svet-component.ts::createComponentOperations@1: function grew to 315 lines (pinned at 295); long functions may only shrink
src/forma/svet-component.ts::mountComponent@1: function grew to 201 lines (pinned at 195); long functions may only shrink
src/kernel/brepDiagnosticProtocol.ts::sceneMatches@1: function has 164 lines, limit 150; split it
src/kernel/brepSemanticScene.ts::buildBrepSemanticScene@1: function has 162 lines, limit 150; split it
src/kernel/cadWorkbench.ts::cadOperation@1: function has 164 lines, limit 150; split it
src/kernel/geometryWorkerProtocol/isGeometryEvaluationResultPayload.ts::hasSafeSuccessPayload@1: function has 156 lines, limit 150; split it
src/kernel/geometryWorkerProtocol/isGeometryEvaluationResultPayload.ts::isGeometryWorkerEvent@1: function has 276 lines, limit 150; split it
src/kernel/mainSolidProtocol/mainSolidExpectation.ts::mainSolidExpectation@1: function has 308 lines, limit 150; split it
src/kernel/mainSolidProtocol/results/minkowski.ts::validMinkowskiResult@1: function has 243 lines, limit 150; split it
src/kernel/mainSolidProtocol/results/offsetContact.ts::validOffsetContact@1: function has 304 lines, limit 150; split it
src/kernel/mainSolidWorkerClient.ts::run@1: function has 203 lines, limit 150; split it
src/kernel/mainSolidWorkerRuntime.ts::execute@1: function has 235 lines, limit 150; split it
src/kernel/manifoldPlanQualificationWorkerLane.ts::evaluate@1: function grew to 244 lines (pinned at 218); long functions may only shrink
src/kernel/manifoldPlanQualificationWorkerLane.ts::(anonymous)@3: function grew to 196 lines (pinned at 166); long functions may only shrink
src/kernel/meshInstances.ts::draw@1: function has 164 lines, limit 150; split it
src/kernel/originalPatchContactsProtocol.ts::isOriginalPatchContactsReport@1: function has 154 lines, limit 150; split it
src/kernel/originalQuadricGraphProtocol.ts::isOriginalQuadricGraphReport@1: function has 162 lines, limit 150; split it
src/kernel/solid/brepRecorder.ts::createBrepRecordingKernelOps@1: function grew to 248 lines (pinned at 197); long functions may only shrink
src/kernel/solidCurveOffset.ts::offsetSolidCurve@1: function has 190 lines, limit 150; split it
src/kernel/solidDistance.ts::validSolidDistance@1: function has 187 lines, limit 150; split it
src/kernel/solidFaceContacts.ts::validFaceContacts@1: function has 442 lines, limit 150; split it
src/kernel/solidMaterialVolume.ts::validMaterial@1: function has 166 lines, limit 150; split it
src/kernel/solidSelfIntersection.ts::validSelfIntersection@1: function has 241 lines, limit 150; split it
src/kernel/sourceBody.ts::validSourceBody@1: function has 204 lines, limit 150; split it
src/kernel/sourceWallCoverageTransport.ts::validCoverage@1: function has 399 lines, limit 150; split it
src/kernel/sweep/viewport/boundaryEvidence.ts::readSweepPatchViewportEvidence@1: function has 183 lines, limit 150; split it
src/language/directionalTravelSummary.ts::curveMeasurementLabel@1: function has 1002 lines, limit 150; split it
src/language/directionalTravelSummary.ts::directionalTravelSummary@1: function has 379 lines, limit 150; split it
src/language/openScadText/renderOpenScadText.ts::renderOpenScadText@1: function grew to 222 lines (pinned at 207); long functions may only shrink
src/language/openscadParser.ts::evalNode@1: function grew to 497 lines (pinned at 461); long functions may only shrink
src/language/openscadParser.ts::parseInternal@1: function grew to 250 lines (pinned at 193); long functions may only shrink
src/language/openscadViewerExtensions.ts::emitCoupledRustFloor@1: function has 163 lines, limit 150; split it
src/language/openscadViewerExtensions.ts::evalViewerVoronoi@1: function has 229 lines, limit 150; split it
src/language/rushGraph.ts::createRushGraphSchemas@1: function has 487 lines, limit 150; split it
src/language/rushGraphNurbsKernel/createOwnNurbsResolver.ts::createOwnNurbsResolver@1: function grew to 4056 lines (pinned at 468); long functions may only shrink
src/language/rushGraphNurbsKernel/createOwnNurbsResolver.ts::get@1: function grew to 4000 lines (pinned at 450); long functions may only shrink
src/language/semantic/openscadSemanticLowerer/evalNode.ts::evalNode@1: function grew to 622 lines (pinned at 473); long functions may only shrink
src/language/semantic/openscadSemanticLowerer/evalUserModule.ts::canonicalizeCompletedDag@1: function grew to 194 lines (pinned at 192); long functions may only shrink
src/language/semantic/openscadSemanticLowerer/lowerOpenSCADToSemanticProgramUnchecked.ts::lowerOpenSCADToSemanticProgramUnchecked@1: function grew to 164 lines (pinned at 159); long functions may only shrink
src/language/semantic/openscadSemanticLowerer/semanticValueType.ts::registerOperations@1: function grew to 165 lines (pinned at 160); long functions may only shrink
src/language/semantic/semanticProgramExecutor/executeSemanticProgram.ts::executeSemanticProgram@1: function grew to 288 lines (pinned at 236); long functions may only shrink
src/language/semantic/semanticProgramValidator/isChildrenExpansionContinuation.ts::validateOccurrences@1: function grew to 274 lines (pinned at 198); long functions may only shrink
src/language/semantic/semanticProgramValidator/isChildrenExpansionContinuation.ts::(anonymous)@5: function has 164 lines, limit 150; split it
src/language/semantic/semanticProgramValidator/validateNodes.ts::validateNodes@1: function grew to 262 lines (pinned at 188); long functions may only shrink
src/language/semantic/semanticProgramValidator/validateNodes.ts::(anonymous)@1: function grew to 258 lines (pinned at 184); long functions may only shrink
src/language/semantic/semanticProgramValidator/validateOccurrenceProduction.ts::validateOccurrenceProduction@1: function grew to 918 lines (pinned at 641); long functions may only shrink
src/language/semantic/semanticProgramValidator/validateOccurrenceProduction.ts::evaluate@1: function grew to 660 lines (pinned at 446); long functions may only shrink
src/language/semantic/semanticProgramValidator/validateResult.ts::validateExecution@1: function grew to 262 lines (pinned at 186); long functions may only shrink
src/language/trabecularLattice.ts::emitCoupledVoronoiFloor@1: function has 246 lines, limit 150; split it
src/mcp/manifoldPlanQualificationSupervisor.ts::evaluate@1: function grew to 329 lines (pinned at 304); long functions may only shrink
src/mcp/manifoldPlanQualificationSupervisor.ts::(anonymous)@2: function grew to 274 lines (pinned at 245); long functions may only shrink
src/render/framePassEncoder/encodeAndSubmitFrame.ts::encodeAndSubmitFrame@1: function grew to 513 lines (pinned at 363); long functions may only shrink
src/render/gpuCsgPrimitives.ts::generateUnitCube@1: function has 179 lines, limit 150; split it
src/render/gpuMarchingCubes.ts::referenceMarchingTetrahedra@1: function grew to 204 lines (pinned at 185); long functions may only shrink
src/render/gpuNurbsReference.ts::referenceNurbsTessellate@1: function has 170 lines, limit 150; split it
src/render/gpuNurbsReference.ts::referenceNurbsTessellateAsync@1: function has 175 lines, limit 150; split it
src/render/meshBufferManager.ts::stageSceneMeshes@1: function has 197 lines, limit 150; split it
src/render/pickingController.ts::findHitCandidatesForRay@1: function has 159 lines, limit 150; split it
src/workers/geometry.worker.ts::runBuild@1: function grew to 255 lines (pinned at 170); long functions may only shrink
```
