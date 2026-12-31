//! STEP and IGES interchange for `brep-core` models: the constructor corpus
//! (`step_interchange`), AP242 topology v3–v10 (`step_interchange_v3`),
//! freeform NURBS faces and solids, IGES v2, close-topology complexes and the
//! original source-body carriers. Everything here reads `brep_core` through its
//! public API; the kernel does not depend back on this crate.
pub mod close_topology_interchange;
pub mod iges_interchange_v1;
pub mod iges_interchange_v2;
mod periodic_import;
mod bounded_wires;
pub use periodic_import::TrimRepair;
pub mod nurbs_step_interchange;
mod nurbs_step_shared;
pub mod nurbs_step_solid;
pub mod nurbs_step_trimmed;
pub mod periodic_trim_step;
pub mod source_exchange_step;
mod step_v3_export;
mod step_history;
pub mod step_pmi;
mod step_part21;
pub mod step_interchange;
pub mod step_interchange_v3;
pub use step_interchange_v3::spline_set::{StepSplineSet,StepSplineExchange,import_step_splines};
pub use step_v3_export::export_step_splines;
pub mod import_policy;

pub use close_topology_interchange::{
    CLOSE_TOPOLOGY_IGES_CAPABILITY, CLOSE_TOPOLOGY_STEP_CAPABILITY, export_complex_iges,
    export_complex_step, import_complex_iges, import_complex_step,
};
pub use iges_interchange_v1::{export_iges, import_iges};
pub use iges_interchange_v2::{
    IGES_INTERCHANGE_V2_CAPABILITY, IgesV2Report, export_iges_v2, export_iges_v2_in_units, import_iges_v2,
};
pub use nurbs_step_interchange::{
    NURBS_STEP_BICUBIC_FACE_CAPABILITY, bicubic_open_face, export_nurbs_step, import_nurbs_step,
};
pub use nurbs_step_solid::{
    NURBS_STEP_SOLID_CAPABILITY, NURBS_STEP_SOLID_V2_CAPABILITY, export_nurbs_step_solid,
    export_nurbs_step_solid_v2, freeform_cuboid_solid, freeform_cuboid_with_bump_face,
    import_nurbs_step_solid, import_nurbs_step_solid_v2,
};
pub use nurbs_step_trimmed::{
    NURBS_STEP_TRIMMED_BICUBIC_CAPABILITY, bicubic_trimmed_face, export_nurbs_step_trimmed,
    import_nurbs_step_trimmed,
};
pub use step_interchange::{
    STEP_INTERCHANGE_V2_CAPABILITY, StepIdentityReport, export_step, export_step_v2, import_step,
    import_step_v2,
};
pub use step_interchange_v3::{
    import_step_geometry,import_step_geometry_with_scene,import_step_shared_scene,BoundPmi,StepGeometryImport,
    import_step_v10_with_pmi, import_step_v10_with_scene, StepImportWithPmi,
    AnnotatedStep,StepDatumInput,StepDimensionInput,StepDimensionKind,StepToleranceInput,append_step_requirements,append_step_tolerances,append_step_presentation,
    STEP_INTERCHANGE_V3_CAPABILITY, STEP_INTERCHANGE_V4_CAPABILITY, STEP_INTERCHANGE_V5_CAPABILITY,
    STEP_INTERCHANGE_V6_CAPABILITY, STEP_INTERCHANGE_V7_CAPABILITY, STEP_INTERCHANGE_V8_CAPABILITY,
    STEP_INTERCHANGE_V9_CAPABILITY, STEP_INTERCHANGE_V10_CAPABILITY, StepRegularityEvidence,
    StepAssemblyOccurrence, StepClearanceCheck, StepClearanceStatus, StepMinimumClearance, StepMaterialDelta, StepRayMaterialCoverage, StepSharedAssembly, import_step_shared_assembly, import_step_occurrence_colours, import_named_step_assembly, import_step_product_paths, export_step_product_subassembly, replace_step_product_at_path, move_step_product_branch, step_branch_parts_list, step_branch_bounds, step_branch_mass_properties, StepBranchPartQuantity, NamedStepAssembly, StepPartsListRow, StepPartSurfaceUsage, StepPartQuantityChange,
    StepV3Report, StepV8Certificate, StepV10Document, compose_step_v7_occurrences,
    compose_step_v8_occurrences, compose_step_v9_occurrences, export_step_v3, export_step_v4,
    export_step_v5, export_step_v6, export_step_v7, export_step_v8, export_step_v9, export_step_v9_shared_points,
    export_step_v10, import_step_v3, import_step_v4, import_step_v5, import_step_v6,
    import_step_v7, import_step_v8, import_step_v9, import_step_v10,
};
pub(crate) use nurbs_core::curve::line;

/// Prism recognition and scaled lofts checked through a STEP round trip.
#[cfg(test)]
#[path = "tests/prism_imported_caps.rs"]
mod prism_imported_caps;

#[cfg(test)]
#[path = "tests/kernel_exchange.rs"]
mod kernel_exchange;

#[cfg(test)]
#[path = "tests/kernel_fixtures.rs"]
mod kernel_fixtures;

pub use step_interchange_v3::MAX_OCCURRENCES as MAX_STEP_OCCURRENCES;
pub use step_v3_export::{StepFaceAttributes, export_step_v9_measured, export_step_v9_with_attributes};
pub use step_v3_export::{StepLengthUnit, export_step_v9_in_units, export_step_shared_assembly_in_units};
pub use step_v3_export::{StepAssemblyGroup, StepOccurrenceColour, export_nested_step_assembly_in_units, export_named_styled_step_assembly, export_styled_step_assembly, export_grouped_step_assembly, export_grouped_step_assembly_in_units, export_planet_gear_occurrences_step, export_planetary_gear_set_step, export_named_step_assembly, export_step_shared_assembly};
