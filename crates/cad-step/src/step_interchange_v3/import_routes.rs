use super::*;
#[path = "import_routes/direct_graph.rs"]
mod direct_graph;
#[path = "import_routes/assembly_edit.rs"]
mod assembly_edit;
#[path = "import_routes/assembly_interference.rs"]
mod assembly_interference;
#[path = "import_routes/assembly_measure.rs"]
mod assembly_measure;
#[path = "import_routes/products.rs"]
mod products;
use assembly_measure::*;
pub use products::*;

pub(super) const UNREACHABLE_ALLOWLIST: &[&str] = &[
    "SURFACE_STYLE_PARAMETER_LINE", "SURFACE_STYLE_TRANSPARENT", "TESSELLATED_SHAPE_REPRESENTATION",
    "CONCENTRICITY_TOLERANCE", "PRODUCT_DEFINITION_CONTEXT_ROLE", "SYMMETRY_TOLERANCE",
    "ROUNDNESS_TOLERANCE", "CYLINDRICITY_TOLERANCE", "APPLIED_DOCUMENT_REFERENCE",
    "TOTAL_RUNOUT_TOLERANCE", "OBJECT_ROLE", "LIMITS_AND_FITS", "DOCUMENT_PRODUCT_EQUIVALENCE",
    "ROLE_ASSOCIATION", "APPLICATION_CONTEXT", "APPLICATION_PROTOCOL_DEFINITION",
    "DEFAULT_MODEL_GEOMETRIC_VIEW", "MODEL_GEOMETRIC_VIEW", "CAMERA_MODEL_D3",
    "REPRESENTATION_MAP", "PRODUCT_CATEGORY_RELATIONSHIP", "PRODUCT", "PRODUCT_DEFINITION",
    "PRODUCT_DEFINITION_FORMATION", "PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE",
    "PRODUCT_RELATED_PRODUCT_CATEGORY", "PRODUCT_CATEGORY",
    "MECHANICAL_DESIGN_AND_DRAUGHTING_RELATIONSHIP", "MAPPED_ITEM", "REAL_REPRESENTATION_ITEM",
    "PLANE", "DRAUGHTING_MODEL", "VIEW_VOLUME", "DRAUGHTING_PRE_DEFINED_CURVE_FONT",
    "DIMENSIONAL_EXPONENTS", "PRODUCT_CONTEXT", "PRODUCT_DEFINITION_CONTEXT",
    "PRODUCT_DEFINITION_SHAPE", "SHAPE_DEFINITION_REPRESENTATION",
    "ADVANCED_BREP_SHAPE_REPRESENTATION", "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
    "SHELL_BASED_SURFACE_MODEL", "COORDINATES_LIST", "TRIANGULATED_FACE", "TESSELLATED_FACE",
    "TESSELLATED_SHELL", "GEOMETRIC_MODEL_RELATIONSHIP", "GEOMETRIC_REPRESENTATION_CONTEXT",
    "GLOBAL_UNIT_ASSIGNED_CONTEXT", "SI_UNIT", "PRESENTATION_LAYER_ASSIGNMENT", "STYLED_ITEM",
    "COLOUR_RGB", "SURFACE_STYLE_USAGE", "SURFACE_SIDE_STYLE", "SURFACE_STYLE_FILL_AREA",
    "FILL_AREA_STYLE", "FILL_AREA_STYLE_COLOUR", "DRAUGHTING_PRE_DEFINED_COLOUR",
    "CAMERA_MODEL_D3_MULTI_CLIPPING", "PROPERTY_DEFINITION", "PROPERTY_DEFINITION_REPRESENTATION",
    "DESCRIPTIVE_REPRESENTATION_ITEM", "MEASURE_REPRESENTATION_ITEM", "PLANAR_BOX", "INVISIBILITY",
    "VALUE_REPRESENTATION_ITEM", "CURVE_STYLE", "DRAUGHTING_CALLOUT_RELATIONSHIP",
    "GENERAL_PROPERTY_ASSOCIATION", "PRESENTATION_STYLE_BY_CONTEXT", "PRESENTATION_STYLE_ASSIGNMENT", "DIMENSIONAL_LOCATION",
    "SURFACE_PROFILE_TOLERANCE", "LINE", "GENERAL_PROPERTY",
    "FEATURE_FOR_DATUM_TARGET_RELATIONSHIP", "SHAPE_ASPECT", "PRE_DEFINED_MARKER",
    "GEOMETRIC_TOLERANCE", "FLATNESS_TOLERANCE", "ANGULARITY_TOLERANCE", "TRIMMED_CURVE",
    "INTEGER_REPRESENTATION_ITEM", "PLACED_DATUM_TARGET_FEATURE", "ID_ATTRIBUTE", "POINT_STYLE",
    "ALL_AROUND_SHAPE_ASPECT", "TOLERANCE_ZONE_FORM", "COMPOSITE_CURVE_SEGMENT",
    "DRAUGHTING_MODEL_ITEM_ASSOCIATION", "GEOMETRIC_CURVE_SET", "GEOMETRIC_TOLERANCE_RELATIONSHIP",
    "COMPLEX_TRIANGULATED_SURFACE_SET", "DATUM_FEATURE", "ITEM_IDENTIFIED_REPRESENTATION_USAGE",
    "TOLERANCE_ZONE", "COMPOSITE_CURVE", "ANNOTATION_PLANE", "MEASURE_WITH_UNIT", "CIRCLE",
    "DATUM_REFERENCE_ELEMENT", "TESSELLATED_CURVE_SET", "VERTEX_POINT", "SHAPE_ASPECT_RELATIONSHIP",
    "ANGULAR_LOCATION", "PERPENDICULARITY_TOLERANCE", "DATUM_REFERENCE_COMPARTMENT",
    "PLANE_ANGLE_MEASURE_WITH_UNIT", "OVER_RIDING_STYLED_ITEM", "EDGE_CURVE",
    "PARALLELISM_TOLERANCE", "TESSELLATED_GEOMETRIC_SET", "COMPOSITE_GROUP_SHAPE_ASPECT", "DATUM",
    "DATUM_SYSTEM", "CONVERSION_BASED_UNIT", "CHARACTERIZED_ITEM_WITHIN_REPRESENTATION",
    "COMPOUND_REPRESENTATION_ITEM", "ORIENTED_EDGE", "TESSELLATED_ANNOTATION_OCCURRENCE",
    "TOLERANCE_VALUE", "DRAUGHTING_MODEL_ITEM_ASSOCIATION_WITH_PLACEHOLDER", "EDGE_LOOP",
    "DRAUGHTING_CALLOUT", "PLUS_MINUS_TOLERANCE", "SHAPE_DIMENSION_REPRESENTATION",
    "ANNOTATION_PLACEHOLDER_OCCURRENCE", "FACE_OUTER_BOUND", "ANNOTATION_CURVE_OCCURRENCE",
    "MEASURE_QUALIFICATION", "GEOMETRIC_ITEM_SPECIFIC_USAGE",
    "DIMENSIONAL_CHARACTERISTIC_REPRESENTATION", "GEOMETRIC_SET", "ADVANCED_FACE", "POLYLINE",
    "COMPOSITE_SHAPE_ASPECT", "CYLINDRICAL_SURFACE", "DIMENSIONAL_SIZE",
    "VALUE_FORMAT_TYPE_QUALIFIER", "OPEN_SHELL",
    "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION", "TYPE_QUALIFIER", "COLOUR",
    "LENGTH_MEASURE_WITH_UNIT", "B_SPLINE_CURVE_WITH_KNOTS", "PRE_DEFINED_POINT_MARKER_SYMBOL",
    "CONSTRUCTIVE_GEOMETRY_REPRESENTATION", "CIRCULAR_RUNOUT_TOLERANCE", "MASS_MEASURE_WITH_UNIT",
    "CONSTRUCTIVE_GEOMETRY_REPRESENTATION_RELATIONSHIP", "PROJECTED_ZONE_DEFINITION", "FACE_BOUND",
    "SURFACE_STYLE_BOUNDARY", "SURFACE_STYLE_RENDERING_WITH_PROPERTIES", "ANGULAR_SIZE",
    "STRAIGHTNESS_TOLERANCE", "PRODUCT_DEFINITION_CONTEXT_ASSOCIATION",
    "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION", "DATUM_TARGET", "VECTOR",
    "REPRESENTATION", "DERIVED_UNIT", "DERIVED_UNIT_ELEMENT", "DENSITY_UNIT", "MASS_UNIT",
    "LENGTH_UNIT", "AREA_UNIT", "VOLUME_UNIT", "NAMED_UNIT", "NAME_ATTRIBUTE",
    "MATERIAL_DESIGNATION", "APPLIED_NAME_ASSIGNMENT", "APPLIED_DESCRIPTION_TEXT_ASSIGNMENT",
    "PERSON", "ORGANIZATION", "PERSON_AND_ORGANIZATION", "PERSON_AND_ORGANIZATION_ROLE",
    "APPLIED_PERSON_AND_ORGANIZATION_ASSIGNMENT", "DATE_AND_TIME", "CALENDAR_DATE", "LOCAL_TIME",
    "COORDINATED_UNIVERSAL_TIME_OFFSET", "DATE_TIME_ROLE", "APPLIED_DATE_AND_TIME_ASSIGNMENT",
    "APPROVAL", "APPROVAL_STATUS", "APPROVAL_ROLE", "APPLIED_APPROVAL_ASSIGNMENT",
    "SECURITY_CLASSIFICATION", "SECURITY_CLASSIFICATION_LEVEL",
    "APPLIED_SECURITY_CLASSIFICATION_ASSIGNMENT", "EXTERNAL_CLASS_LIBRARY",
    "ITEM_DEFINED_TRANSFORMATION", "AXIS2_PLACEMENT_3D", "CARTESIAN_POINT", "DIRECTION",
    "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION", "CARTESIAN_TRANSFORMATION_OPERATOR_3D",
];

const EXACT_BREP_REPRESENTATION: &str = "ADVANCED_BREP_SHAPE_REPRESENTATION";
const AMBIGUOUS_EXACT_ROOTS: &str = "Ambiguous multiple exact B-rep representation roots";
const NON_UNIFORM_OPERATOR: &str = "CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM";

const REACHABLE_TYPES: &[&str] = &[
    "SHAPE_REPRESENTATION", "ADVANCED_BREP_SHAPE_REPRESENTATION", "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
    "MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "SHELL_BASED_SURFACE_MODEL", "CLOSED_SHELL", "OPEN_SHELL",
    "ORIENTED_CLOSED_SHELL", "ADVANCED_FACE", "FACE_OUTER_BOUND", "FACE_BOUND", "EDGE_LOOP", "VERTEX_LOOP",
    "ORIENTED_EDGE", "EDGE_CURVE", "VERTEX_POINT", "CARTESIAN_POINT", "DIRECTION", "VECTOR",
    "AXIS2_PLACEMENT_2D", "AXIS2_PLACEMENT_3D", "LINE", "CIRCLE", "ELLIPSE", "TRIMMED_CURVE",
    "B_SPLINE_CURVE_WITH_KNOTS", "PCURVE", "SURFACE_CURVE", "SEAM_CURVE", "DEFINITIONAL_REPRESENTATION",
    "PLANE", "CYLINDRICAL_SURFACE", "CONICAL_SURFACE", "SPHERICAL_SURFACE", "TOROIDAL_SURFACE",
    "B_SPLINE_SURFACE_WITH_KNOTS", "SURFACE_OF_LINEAR_EXTRUSION", "CURVE_BOUNDED_SURFACE", "GEOMETRIC_REPRESENTATION_CONTEXT",
    "GLOBAL_UNIT_ASSIGNED_CONTEXT", "SI_UNIT", "CONVERSION_BASED_UNIT",
    "GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT", "UNCERTAINTY_MEASURE_WITH_UNIT", "LENGTH_MEASURE_WITH_UNIT",
    "PLANE_ANGLE_MEASURE_WITH_UNIT", "MEASURE_WITH_UNIT", "DIMENSIONAL_EXPONENTS",
    "ITEM_DEFINED_TRANSFORMATION", "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION",
    "CARTESIAN_TRANSFORMATION_OPERATOR_3D", "GEOMETRIC_TOLERANCE",
    "GEOMETRIC_TOLERANCE_WITH_DATUM_REFERENCE", "POSITION_TOLERANCE", "TESSELLATED_GEOMETRIC_SET",
];

const EXTERNAL_REFERENCE_TYPES: &[&str] = &[
    "DOCUMENT_FILE", "DOCUMENT", "DOCUMENT_TYPE", "DOCUMENT_REPRESENTATION_TYPE",
    "EXTERNALLY_DEFINED_ITEM", "EXTERNAL_SOURCE", "APPLIED_EXTERNAL_IDENTIFICATION_ASSIGNMENT",
];

const BASE_CERTIFICATE_NOTES: &[&str] = &[
    "direct_part21_topology", "line_circle_ellipse_trimmed_curve",
    "plane_and_rational_multispan_bspline_surface", "periodic_analytic_surfaces_typed_refused_parameterization",
    "shared_topology_senses_holes", "multi_body_multi_cavity", "si_and_positive_conversion_units",
    "reachable_rigid_placements_only", "independent_curve_pcurve_check", "bounded_reachable_graph",
];

type DirectImport = (Model, FeatureCertificate, StepV3Report, Option<StepSemanticMetadata>);

/// One direct STEP import: the parsed graph plus the capability switches,
/// with one method per import stage.
struct DirectImportRoute<'a> {
    entities: &'a BTreeMap<usize, Entity>,
    capability: &'static str,
    analytic_surfaces: bool,
    ap242_composition: bool,
    allow_degenerate: bool,
}

fn product_hierarchy_entry(id: usize, ty: &str, args: &[Value]) -> Option<String> {
    if ty == "PRODUCT" && args.len() >= 3 {
        Some(format!(
            "product:#{}:{}:{}",
            id,
            string_value(&args[0], "product id").ok()?,
            string_value(&args[1], "product name").ok()?
        ))
    } else if matches!(ty, "PRODUCT_DEFINITION" | "PRODUCT_DEFINITION_FORMATION" | "PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE")
        && args.len() >= 2
    {
        Some(format!(
            "{}:#{}:{}:{}",
            ty.to_ascii_lowercase(),
            id,
            string_value(&args[0], "product metadata id").ok()?,
            string_value(&args[1], "product metadata description").ok()?
        ))
    } else if ty == "PRODUCT_RELATED_PRODUCT_CATEGORY" && args.len() >= 3 {
        Some(format!("product-category:#{}:{}", id, string_value(&args[0], "product category").ok()?))
    } else if ty == "PROPERTY_DEFINITION" && args.len() >= 2 {
        Some(format!("property-definition:#{}:{}", id, string_value(&args[0], "property name").ok()?))
    } else if ty == "NEXT_ASSEMBLY_USAGE_OCCURRENCE" && args.len() >= 5 {
        Some(format!(
            "assembly-use:#{}:#{}:#{}",
            id,
            one_ref(&args[3], "relating product").ok()?,
            one_ref(&args[4], "related product").ok()?
        ))
    } else {
        None
    }
}

type InspectedDirectGraph = (
    Vec<RepresentationOccurrence>, BTreeSet<usize>, Vec<usize>, Vec<String>, bool,
);

fn inspect_direct_graph(route: &DirectImportRoute<'_>) -> Result<InspectedDirectGraph> {
    let mut auxiliary_selections = BTreeSet::new();
    let representations = route.select_representations(&mut auxiliary_selections)?;
    let all_bodies = route.all_bodies();
    let graph_roots = if representations.is_empty() { all_bodies.clone() } else { representations.clone() };
    if graph_roots.is_empty() {
        return Err(refuse("STEP /3 requires a manifold advanced B-rep root"));
    }
    let occurrences = route.occurrences(&representations)?;
    let mut linked = route.linked_graph(&graph_roots, &occurrences)?;
    let roots: Vec<_> = all_bodies.into_iter().filter(|id| linked.contains(id)).collect();
    if roots.is_empty() {
        return Err(refuse("Selected representation contains no manifold B-rep body"));
    }
    route.extend_auxiliary(&representations, &mut auxiliary_selections)?;
    let auxiliary_linked = if auxiliary_selections.is_empty() {
        BTreeSet::new()
    } else {
        reachable(route.entities, &auxiliary_selections.into_iter().collect::<Vec<_>>())?
    };
    linked.retain(|id| !auxiliary_linked.contains(id));
    route.check_reachable_types(&linked)?;
    let ignored = route.ignored_entities(&linked, &auxiliary_linked)?;
    Ok((occurrences, linked, roots, ignored.into_iter().collect(), !auxiliary_linked.is_empty()))
}

/// One placement of a shared STEP definition.
#[derive(Clone, Copy, Debug)]
pub struct StepAssemblyOccurrence {
    pub definition: usize,
    pub transform: [[f64; 4]; 4],
}

/// Validated STEP geometry kept by definition. Standalone bodies are
/// materialized only when requested by a consumer.
pub struct StepSharedAssembly {
    definitions: Vec<Model>,
    occurrences: Vec<StepAssemblyOccurrence>,
}

/// Directional changes of material in assembly coordinates.
pub struct StepMaterialDelta {
    pub added: Model,
    pub removed: Model,
}

impl StepMaterialDelta {
    fn between(before: &Model, after: &Model) -> Result<Self> {
        Ok(Self {
            added: brep_core::boolean(after, before, "difference")?,
            removed: brep_core::boolean(before, after, "difference")?,
        })
    }
}

/// Inner and outer unions of positive-length material spans in ray parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct StepRayMaterialCoverage {
    pub guaranteed: Vec<[f64; 2]>,
    pub possible: Vec<[f64; 2]>,
}

/// Classification against a caller-supplied minimum material clearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepClearanceStatus {
    BelowMinimum,
    MeetsMinimum,
    Unresolved,
}

pub struct StepClearanceCheck {
    pub status: StepClearanceStatus,
    pub measurement: brep_core::solid_distance::Report,
}

/// Conservative bounds on the smallest distance between distinct occurrences.
#[derive(Debug)]
pub struct StepMinimumClearance {
    pub lower_bound_mm: f64,
    pub upper_bound_mm: Option<f64>,
    /// Pair furnishing the upper bound, which may not be the unique closest pair.
    pub upper_bound_pair: Option<[usize; 2]>,
    pub checked_pairs: usize,
    pub converged: bool,
    pub pair_errors: Vec<([usize; 2], Error)>,
}

fn import_step_direct_impl(
    text: &str,
    analytic_surfaces: bool,
    ap242_composition: bool,
    allow_degenerate: bool,
    capability: &'static str,
    include_semantic: bool,
) -> Result<DirectImport> {
    if !text.to_ascii_uppercase().contains("ISO-10303-21") {
        return Err(refuse("Not an ISO-10303-21 exchange"));
    }
    if ap242_composition {
        validate_exchange_structure(text)?;
    }
    let entities = parse(if ap242_composition { data_payload(text)? } else { text })?;
    let route = DirectImportRoute { entities: &entities, capability, analytic_surfaces, ap242_composition, allow_degenerate };
    let (occurrences, linked, roots, ignored, has_auxiliary) = inspect_direct_graph(&route)?;
    let occurrence_count = occurrences.len();
    let (definition_identities, occurrence_identities) = route.occurrence_identities(&occurrences)?;
    let product_hierarchy = route.product_hierarchy();
    let external_references = route.external_references();
    let (mut model, identity_map) = if ap242_composition {
        route.build_occurrence_model(occurrences)?
    } else {
        route.build_root_model(&linked, &roots)?
    };
    let identity = route.identity_report(occurrence_count, &identity_map, &mut model)?;
    model.validate()?;
    let metadata_loss = route.metadata_loss(identity.preserved, has_auxiliary);
    let mut certificate_notes = route.certificate_notes();
    let semantic = include_semantic.then(|| route.semantic_metadata(&identity_map)).transpose()?;
    if semantic.is_some() {
        certificate_notes.extend(["ap214_face_body_product_presentation", "typed_xde_product_attributes"]);
    }
    Ok((
        model,
        FeatureCertificate { capability, complete: true, notes: certificate_notes },
        StepV3Report {
            identity,
            ignored_entities: ignored.into_iter().collect(),
            metadata_loss,
            instance_count: entities.len(),
            reachable_count: linked.len(),
            definition_identities,
            occurrence_identities,
            product_hierarchy,
            external_references,
        },
        semantic,
    ))
}

pub(super) fn import_step_direct(
    text: &str, analytic_surfaces: bool, ap242_composition: bool, allow_degenerate: bool, capability: &'static str,
) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    let (model, certificate, report, _) = import_step_direct_impl(text, analytic_surfaces, ap242_composition, allow_degenerate, capability, false)?;
    Ok((model, certificate, report))
}

pub fn import_step_v3(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    import_step_direct(text, false, false, false, STEP_INTERCHANGE_V3_CAPABILITY)
}

pub fn import_step_v3_with_metadata(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report, StepSemanticMetadata)> {
    let (model, certificate, report, semantic) = import_step_direct_impl(text, false, false, false, STEP_INTERCHANGE_V3_CAPABILITY, true)?;
    Ok((model, certificate, report, semantic.expect("metadata=true always returns semantic metadata")))
}

pub fn import_step_v4(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    import_step_direct(text, true, false, false, STEP_INTERCHANGE_V4_CAPABILITY)
}

pub fn import_step_v5(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    import_step_direct(text, true, true, false, STEP_INTERCHANGE_V5_CAPABILITY)
}

pub fn import_step_v6(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    import_step_direct(text, true, true, true, STEP_INTERCHANGE_V6_CAPABILITY)
}

pub fn import_step_v7(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    import_step_direct(text, true, true, true, STEP_INTERCHANGE_V7_CAPABILITY)
}

pub fn import_step_v8(text: &str) -> Result<(Model, StepV8Certificate, StepV3Report)> {
    let (model, _, report) = import_step_direct(text, true, true, true, STEP_INTERCHANGE_V8_CAPABILITY)?;
    let certificate = certify_step_v8_topology(&model)?;
    Ok((model, certificate, report))
}

pub fn import_step_v9(text: &str) -> Result<(Model, StepV8Certificate, StepV3Report)> {
    let (model, _, report) = import_step_direct(text, true, true, true, STEP_INTERCHANGE_V9_CAPABILITY)?;
    let mut certificate = certify_step_v8_topology(&model)?;
    certificate.capability = STEP_INTERCHANGE_V9_CAPABILITY;
    certificate.notes.extend([
        "certified_interior_point_selectors", "bounded_freeform_poles",
        "general_affine_occurrences", "retained_open_shell_products",
    ]);
    Ok((model, certificate, report))
}

pub fn import_step_v9_with_metadata(text: &str) -> Result<(Model, StepV8Certificate, StepV3Report, StepSemanticMetadata)> {
    let (model, _, report, semantic) = import_step_direct_impl(text, true, true, true, STEP_INTERCHANGE_V9_CAPABILITY, true)?;
    let mut certificate = certify_step_v8_topology(&model)?;
    certificate.capability = STEP_INTERCHANGE_V9_CAPABILITY;
    certificate.notes.extend([
        "certified_interior_point_selectors", "bounded_freeform_poles",
        "general_affine_occurrences", "retained_open_shell_products",
        "ap214_face_body_product_presentation", "typed_xde_product_attributes",
    ]);
    Ok((model, certificate, report, semantic.expect("metadata=true always returns semantic metadata")))
}

fn step_v10_graph_identity(entities: &BTreeMap<usize, Entity>) -> Result<String> {
    let mut nodes = entities.keys().map(|id| entity_digest(entities, *id)).collect::<Result<Vec<_>>>()?;
    nodes.sort();
    Ok(hash(&nodes.join("\n")))
}

pub fn import_step_v10(text: &str) -> Result<(Model, StepV8Certificate, StepV10Document)> {
    let (model, _, report) = import_step_direct(text, true, true, true, STEP_INTERCHANGE_V10_CAPABILITY)?;
    let mut certificate = certify_step_v8_topology(&model)?;
    certificate.notes.extend([
        "certified_interior_point_selectors", "bounded_freeform_poles",
        "general_affine_occurrences", "retained_open_shell_products",
    ]);
    let entities = parse(data_payload(text)?)?;
    let mut operator_identities = Vec::new();
    for id in entities.keys() {
        if let Some((_, _, operator)) = relationship_components(&entities, *id)? && operator != 0 {
            operator_identities.push(format!("operator:{}", entity_digest(&entities, operator)?));
        }
    }
    operator_identities.sort();
    operator_identities.dedup();
    certificate.capability = STEP_INTERCHANGE_V10_CAPABILITY;
    certificate.notes.extend(["retained_affine_occurrence_graph", "exact_graph_isomorphism_identity"]);
    let document = StepV10Document {
        source: text.to_string(),
        graph_identity: step_v10_graph_identity(&entities)?,
        definition_identities: report.definition_identities,
        occurrence_identities: report.occurrence_identities,
        product_hierarchy: report.product_hierarchy,
        operator_identities,
        metadata_loss: report.metadata_loss,
    };
    Ok((model, certificate, document))
}

pub fn export_step_v10(document: &StepV10Document) -> Result<String> {
    if document.source.len() > MAX_OUTPUT_BYTES {
        return Err(refuse("STEP /10 output exceeds 16 MiB"));
    }
    let entities = parse(data_payload(&document.source)?)?;
    if step_v10_graph_identity(&entities)? != document.graph_identity {
        return Err(refuse("STEP /10 retained graph identity mismatch"));
    }
    Ok(document.source.clone())
}
