use super::*;
#[path = "import_routes/direct_graph.rs"]
mod direct_graph;
#[path = "import_routes/edges_only.rs"]
mod edges_only;

#[path = "import_routes/agreement.rs"]
mod agreement;
#[path = "import_routes/assembly_edit.rs"]
mod assembly_edit;
#[path = "import_routes/assembly_interference.rs"]
mod assembly_interference;
#[path = "import_routes/assembly_measure.rs"]
mod assembly_measure;
#[path = "import_routes/products.rs"]
mod products;
use assembly_measure::*;
#[path = "import_routes/assembly_scene.rs"]
mod assembly_scene;
#[path = "import_routes/annotations.rs"]
mod annotations;
pub use annotations::{AnnotatedStep,StepDatumInput,StepDimensionInput,StepDimensionKind,StepToleranceInput,append_step_requirements,append_step_tolerances,append_step_presentation};
pub use products::*;

pub(super) const UNREACHABLE_ALLOWLIST: &[&str] = &[
    "DRAUGHTING_PRE_DEFINED_CURVE_FONT", "PLANE_ANGLE_UNIT", "SOLID_ANGLE_UNIT", "REPRESENTATION_CONTEXT",
    // NIST AP203 originals keep an orphaned global context next to the
    // geometry context.  An unreachable unit or uncertainty cannot influence
    // the imported geometry, so it is recorded as ignored document metadata
    // instead of refusing an otherwise complete body.
    "UNCERTAINTY_MEASURE_WITH_UNIT", "GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT",
    "LENGTH_MEASURE_WITH_UNIT", "MEASURE_WITH_UNIT", "SI_UNIT", "CONVERSION_BASED_UNIT",
    "GEOMETRIC_TOLERANCE_WITH_MODIFIERS", "GEOMETRIC_TOLERANCE_WITH_DATUM_REFERENCE", "POSITION_TOLERANCE",
    "LINE_PROFILE_TOLERANCE", "COAXIALITY_TOLERANCE", "BETWEEN_SHAPE_ASPECT",
    "DATUM_REFERENCE", "LIST_REPRESENTATION_ITEM", "SET_REPRESENTATION_ITEM",
    "SHAPE_REPRESENTATION_WITH_PARAMETERS", "GEOMETRIC_TOLERANCE_WITH_DEFINED_UNIT", "GEOMETRIC_TOLERANCE_WITH_DEFINED_AREA_UNIT",
    "GEOMETRIC_TOLERANCE_WITH_MAXIMUM_TOLERANCE",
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
    "TESSELLATED_SOLID", "TRIANGULATED_SURFACE_SET", "COMPLEX_TRIANGULATED_FACE",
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
    "ANNOTATION_PLACEHOLDER_OCCURRENCE", "ANNOTATION_PLACEHOLDER_OCCURRENCE_WITH_LEADER_LINE", "FACE_OUTER_BOUND", "ANNOTATION_CURVE_OCCURRENCE",
    "APLL_POINT", "ANNOTATION_TO_MODEL_LEADER_LINE", "V5_UUID_ATTRIBUTE",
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
    "MECHANICAL_CONTEXT", "DESIGN_CONTEXT", "CC_DESIGN_APPROVAL", "APPROVAL_DATE_TIME",
    "CC_DESIGN_DATE_AND_TIME_ASSIGNMENT", "CC_DESIGN_PERSON_AND_ORGANIZATION_ASSIGNMENT",
    "CC_DESIGN_SECURITY_CLASSIFICATION", "APPROVAL_PERSON_ORGANIZATION",
    "SECURITY_CLASSIFICATION", "SECURITY_CLASSIFICATION_LEVEL",
    "APPLIED_SECURITY_CLASSIFICATION_ASSIGNMENT", "EXTERNAL_CLASS_LIBRARY",
    "ITEM_DEFINED_TRANSFORMATION", "AXIS2_PLACEMENT_3D", "CARTESIAN_POINT", "DIRECTION",
    "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION", "CARTESIAN_TRANSFORMATION_OPERATOR_3D",
    // Views, supplemental geometry and datum definitions next to the product shape. A solid
    // that no product reaches is still refused: solids and closed shells are not listed here.
    "SHAPE_REPRESENTATION", "REPRESENTATION_RELATIONSHIP", "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION",
    "APLL_POINT_WITH_SURFACE", "AUXILIARY_LEADER_LINE", "DESCRIPTION_ATTRIBUTE", "DOCUMENT", "DOCUMENT_TYPE",
    "DIRECTED_DIMENSIONAL_LOCATION", "CENTRE_OF_SYMMETRY", "DIMENSIONAL_SIZE_WITH_DATUM_FEATURE",
    "DIMENSIONAL_SIZE_WITH_PATH", "DIMENSIONAL_LOCATION_WITH_PATH", "DIMENSIONAL_LOCATION_WITH_DATUM_FEATURE",
    "SYMMETRIC_SHAPE_ASPECT", "CONTINUOUS_SHAPE_ASPECT", "BETWEEN_SHAPE_ASPECT", "DERIVED_SHAPE_ASPECT",
    "APEX", "TANGENT", "EXTENSION", "PARALLEL_OFFSET", "PERPENDICULAR_TO", "GEOMETRIC_ALIGNMENT",
    "GEOMETRIC_INTERSECTION", "GEOMETRIC_CONTACT", "DATUM_REFERENCE_MODIFIER_WITH_VALUE",
    "RUNOUT_ZONE_DEFINITION", "RUNOUT_ZONE_ORIENTATION", "NON_UNIFORM_ZONE_DEFINITION",
    "TOLERANCE_ZONE_WITH_DATUM", "ORIENTED_TOLERANCE_ZONE",
    "SHAPE_ASPECT_DERIVING_RELATIONSHIP", "CONICAL_SURFACE", "SPHERICAL_SURFACE", "TOROIDAL_SURFACE",
    "B_SPLINE_SURFACE_WITH_KNOTS", "ELLIPSE", "VERTEX_LOOP",
    "REPRESENTATION_ITEM", "GEOMETRIC_REPRESENTATION_ITEM", "QUALIFIED_REPRESENTATION_ITEM",
    "POSITIVE_LENGTH_MEASURE", "LENGTH_MEASURE", "PLANE_ANGLE_MEASURE", "REPOSITIONED_TESSELLATED_ITEM",
    "TESSELLATED_ITEM", "CHARACTERIZED_OBJECT", "CHARACTERIZED_REPRESENTATION", "ANNOTATION_OCCURRENCE",
    "UNEQUALLY_DISPOSED_GEOMETRIC_TOLERANCE", "CURVE", "BOUNDED_CURVE", "B_SPLINE_CURVE", "RATIONAL_B_SPLINE_CURVE",
    "SURFACE", "BOUNDED_SURFACE", "B_SPLINE_SURFACE", "RATIONAL_B_SPLINE_SURFACE",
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
    "B_SPLINE_SURFACE_WITH_KNOTS", "SURFACE_OF_LINEAR_EXTRUSION", "SURFACE_OF_REVOLUTION", "AXIS1_PLACEMENT", "CURVE_BOUNDED_SURFACE", "GEOMETRIC_REPRESENTATION_CONTEXT",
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

type DirectImport = (
    Model,
    FeatureCertificate,
    StepV3Report,
    Option<Result<StepSemanticMetadata>>,
    BTreeMap<usize, Entity>,
    TopologyMapping,
);

/// One direct STEP import: the parsed graph plus the capability switches,
/// with one method per import stage.
struct DirectImportRoute<'a> {
    entities: &'a BTreeMap<usize, Entity>,
    capability: &'static str,
    analytic_surfaces: bool,
    ap242_composition: bool,
    allow_degenerate: bool,
    authored_identity: bool,
    /// Build with this many times the tolerance that the file declares.
    wider: f64,
    /// Build each repeated definition once, at its first placement.
    shared: bool,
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
    /// Source-file evidence, independent of subsequent assembly edits.
    pub trim_repairs: Vec<crate::TrimRepair>,
    definitions: Vec<Model>,
    occurrences: Vec<StepAssemblyOccurrence>,
    /// Attributes to write with the faces of each definition; may be shorter than `definitions`.
    attributes: Vec<Vec<crate::StepFaceAttributes>>,
}

impl StepSharedAssembly {
    /// Attributes that the next export writes for the faces of a definition.
    pub fn set_face_attributes(&mut self, definition: usize, rows: Vec<crate::StepFaceAttributes>) -> Result<()> {
        let model = self.definitions.get(definition).ok_or_else(|| refuse("Unknown STEP definition"))?;
        rows.iter().try_for_each(|row| row.validate(model.faces.len()))?;
        self.attributes.resize(self.definitions.len(), vec![]);
        self.attributes[definition] = rows;
        Ok(())
    }
    pub(crate) fn face_attributes(&self, definition: usize) -> &[crate::StepFaceAttributes] {
        self.attributes.get(definition).map_or(&[], Vec::as_slice)
    }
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

/// Whether the file carries authored topology identities, which replace the
/// content-derived ids the builder would otherwise compute.
pub(super) fn has_authored_identity(entities: &std::collections::BTreeMap<usize, crate::step_part21::Entity>) -> bool {
    fn named(args: &[crate::step_part21::Value]) -> bool {
        args.first().is_some_and(|arg| match arg {
            crate::step_part21::Value::String(name) => {
                crate::step_interchange_v3::identity_payload(name).is_some()
            }
            _ => false,
        })
    }
    entities.values().any(|entity| match &entity.value {
        crate::step_part21::Value::Call(_, args) => named(args),
        crate::step_part21::Value::List(parts) => parts.iter().any(|part| match part {
            crate::step_part21::Value::Call(_, args) => named(args),
            _ => false,
        }),
        _ => false,
    })
}

fn import_step_direct_impl(
    text: &str,
    analytic_surfaces: bool,
    ap242_composition: bool,
    allow_degenerate: bool,
    capability: &'static str,
    include_semantic: bool,
) -> Result<DirectImport> {
    let payload=if ap242_composition {
        validate_exchange_structure(text)?
    }else{
        if !text.to_ascii_uppercase().contains("ISO-10303-21") {
            return Err(refuse("Not an ISO-10303-21 exchange"));
        }
        text
    };
    build_direct(payload,analytic_surfaces,ap242_composition,allow_degenerate,capability,include_semantic,false)
}

fn build_direct(
    text:&str,analytic_surfaces:bool,ap242_composition:bool,allow_degenerate:bool,capability:&'static str,include_semantic:bool,shared:bool
)->Result<DirectImport>{
    let entities = parse(text)?;
    let authored_identity = has_authored_identity(&entities);
    let mut route = DirectImportRoute {
        entities: &entities, capability, analytic_surfaces, ap242_composition, allow_degenerate, authored_identity, wider: 1., shared,
    };
    let import = build_route(&route, include_semantic).or_else(|refusal| {
        // Writers miss the accuracy that they declare. One more try with a coarser tolerance
        // opens such a file; the report names both values.
        if !route.is_v9_or_later() || authored_identity {
            return Err(refusal);
        }
        route.wider = 10.;
        if let Ok(import) = build_route(&route, include_semantic) {
            return Ok(import);
        }
        let bare = edges_only::without_surface_curves(&entities);
        let mut loose = None;
        let known = match bare.as_ref().map(|_| agreement::agreement(&entities)) {
            // The first refusal may name a harmless place, this one cannot be mended.
            Some(agreement::Agreement::Broken(place)) => {
                return Err(refuse(format!("{}; {place}", refusal.message)));
            }
            Some(agreement::Agreement::Whole) => true,
            Some(agreement::Agreement::Loose(place, distance)) => {
                loose = Some((place, distance));
                false
            }
            // A curve that was not compared may contradict its edge.
            _ => refusal.message.starts_with(VERTEX_MISS),
        };
        let (bare, spare) = if known { (bare, None) } else { (None, bare) };
        let edges_first = edges_only::steps(&entities, &edges_only::WIDER, 0.)
            .into_iter()
            .filter_map(|wider| Some((bare.as_ref()?, wider)));
        // Computed curves cannot follow a seam that cuts a face; the written ones can.
        let missed = loose.as_ref().map_or(0., |(_, distance)| *distance);
        let as_written = edges_only::steps(&entities, &edges_only::WIDEST, missed)
            .into_iter()
            .map(|wider| (&entities, wider));
        // What misses by no more than the widest tolerance may as well be left out in the end.
        let edges_last = loose.as_ref().filter(|(_, distance)| *distance <= agreement::SPARED_MM).and_then(|_| {
            Some((spare.as_ref()?, *edges_only::steps(&entities, &edges_only::WIDEST, missed).last()?))
        });
        for (from, wider) in edges_first.chain(as_written).chain(edges_last) {
            let route = DirectImportRoute { entities: from, wider, ..route };
            if let Ok(mut import) = build_route(&route, include_semantic) {
                if !std::ptr::eq(from, &entities) {
                    import.2.metadata_loss.push("geometry.surface_curves_rebuilt".into());
                }
                return Ok(import);
            }
        }
        Err(match loose {
            Some((place, _)) => refuse(format!("{}; {place}", refusal.message)),
            None => refusal,
        })
    })?;
    let (model, certificate, report, semantic, identity_map) = import;
    Ok((model, certificate, report, semantic, entities, identity_map))
}

type BuiltRoute = (Model, FeatureCertificate, StepV3Report, Option<Result<StepSemanticMetadata>>, TopologyMapping);

fn build_route(route: &DirectImportRoute<'_>, include_semantic: bool) -> Result<BuiltRoute> {
    let DirectImportRoute { entities, capability, ap242_composition, authored_identity, .. } = *route;
    let (occurrences, linked, roots, ignored, has_auxiliary) = inspect_direct_graph(route)?;
    let occurrence_count = occurrences.len();
    let owners = if route.shared { route.first_placements(&occurrences)? } else { (0..occurrence_count).collect() };
    let placed = if include_semantic { assembly_scene::place(&occurrences, &owners) } else { Vec::new() };
    let (definition_identities, occurrence_identities) = route.occurrence_identities(&occurrences)?;
    let product_hierarchy = route.product_hierarchy();
    let external_references = route.external_references();
    // Units and tolerance provenance is recorded from the same reachable graph
    // that scales the geometry; a conflicting unit context is localised here,
    // before any model is built.
    let mut unit_scope = linked.clone();
    for occurrence in &occurrences {
        unit_scope.extend(occurrence.linked.iter().copied());
    }
    let length_scale_to_mm = length_scale(entities, &unit_scope, true).ok();
    let declared_uncertainty_mm = units::context_uncertainty_mm(entities, &unit_scope, false).ok().flatten();
    let (mut model, identity_map, mut trim_repairs) = if ap242_composition {
        let built = occurrences.into_iter().zip(&owners).enumerate().filter(|(index, (_, owner))| *index == **owner);
        route.build_occurrence_model(built.map(|(_, (occurrence, _))| occurrence).collect())?
    } else {
        route.build_root_model(&linked, &roots)?
    };
    let mut identity = route.identity_report(occurrence_count, &identity_map, &mut model)?;
    if authored_identity && identity.preserved {
        // Content ids were skipped; derive the change set from the restored
        // authored identities exactly as `rebuild_topology_ids` would after
        // remapping them.
        model.refresh_change_set_from_identities();
    }
    let retained_history=route.is_v9_or_later() && crate::step_history::read(entities,&mut model,identity.preserved)?;
    model.validate()?;
    let mut metadata_loss = route.metadata_loss(identity.preserved, has_auxiliary);
    let previous=trim_repairs.len();
    crate::periodic_import::poles::repair(&mut model,&identity_map,&mut identity,&mut trim_repairs)?;
    if trim_repairs.iter().any(|r| r.action.starts_with("refit")) {
        metadata_loss.push("geometry.edge_refit".into());
    }
    if previous!=trim_repairs.len(){metadata_loss.push("topology.pole_edge_split".into());}
    let sheet_faces = route.sheet_faces_left_out(&identity_map);
    if sheet_faces > 0 {
        metadata_loss.push(format!("geometry.sheet_faces_left_out:{sheet_faces}"));
    }
    if route.wider > 1. {
        metadata_loss.push("geometry.tolerance_widened".into());
    }
    let mut certificate_notes = route.certificate_notes();
    if retained_history {certificate_notes.push("product_topology_history")}
    let tolerance_mm = model.tolerance_mm;
    let semantic = include_semantic.then(|| route.semantic_metadata(&identity_map, &placed));
    if matches!(semantic, Some(Ok(_))) {
        certificate_notes.extend(["ap214_face_body_product_presentation", "typed_xde_product_attributes"]);
    }
    Ok((
        model,
        FeatureCertificate { capability, complete: true, notes: certificate_notes },
        StepV3Report {
            trim_repairs,
            identity,
            ignored_entities: ignored.into_iter().collect(),
            metadata_loss,
            instance_count: entities.len(),
            reachable_count: linked.len(),
            definition_identities,
            occurrence_identities,
            product_hierarchy,
            external_references,
            tolerance: StepToleranceProvenance {
                length_scale_to_mm,
                declared_uncertainty_mm,
                tolerance_mm,
                source: if route.wider > 1. {
                    "widened_uncertainty"
                } else if declared_uncertainty_mm.is_some() {
                    "declared_uncertainty"
                } else {
                    "default"
                },
            },
        },
        semantic,
        identity_map,
    ))
}

pub(super) fn import_step_direct(
    text: &str, analytic_surfaces: bool, ap242_composition: bool, allow_degenerate: bool, capability: &'static str,
) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    let (model, certificate, report, _, _, _) =
        import_step_direct_impl(text, analytic_surfaces, ap242_composition, allow_degenerate, capability, false)?;
    Ok((model, certificate, report))
}

pub fn import_step_v3(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report)> {
    import_step_direct(text, false, false, false, STEP_INTERCHANGE_V3_CAPABILITY)
}

pub fn import_step_v3_with_metadata(text: &str) -> Result<(Model, FeatureCertificate, StepV3Report, StepSemanticMetadata)> {
    let (model, certificate, report, semantic, _, _) =
        import_step_direct_impl(text, false, false, false, STEP_INTERCHANGE_V3_CAPABILITY, true)?;
    Ok((model, certificate, report, semantic.expect("metadata=true always returns semantic metadata")?))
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
    let certificate = certify_step_v8_topology_validated(&model)?;
    Ok((model, certificate, report))
}

/// Common Part 42 B-rep geometry, independently of product protocol.
/// Protocol-specific semantic PMI and configuration control are outside
/// this geometry path. Versioned AP242 entry points retain strict headers.
pub struct StepGeometryImport {
    pub model:Model,
    pub protocol:&'static str,
    pub report:StepV3Report,
}
pub fn import_step_geometry(text:&str)->Result<StepGeometryImport>{
    Ok(geometry_and_scene(text,false,false)?.0.0)
}

/// The same geometry with its product tree, names and colours, which can fail on their own.
pub fn import_step_geometry_with_scene(text: &str) -> Result<(StepGeometryImport, Result<StepSemanticMetadata>)> {
    let ((geometry, scene), ..) = geometry_and_scene(text, true, false)?;
    Ok((geometry, scene.expect("metadata=true always returns semantic metadata")))
}

/// An assembly whose repeated parts are built once, at their first placement. The nodes of the
/// product tree name that body from every occurrence, so the model alone is not the assembly.
/// Annotations of an AP242 file name the faces of these bodies.
pub fn import_step_shared_scene(text: &str) -> Result<(StepGeometryImport, Result<StepSemanticMetadata>, BoundPmi)> {
    let ((geometry, scene), entities, map) = geometry_and_scene(text, true, true)?;
    let pmi = if geometry.protocol == "AP242" { annotations::read(&geometry.model, &entities, &map)? } else { Ok(Default::default()) };
    Ok((geometry, scene.expect("metadata=true always returns semantic metadata"), pmi))
}

type GeometryAndScene = (StepGeometryImport, Option<Result<StepSemanticMetadata>>);
fn geometry_and_scene(text: &str, scene: bool, shared: bool) -> Result<(GeometryAndScene, BTreeMap<usize, Entity>, TopologyMapping)> {
    let (protocol,payload)=exchange_structure::retained_payload(text,false)?;
    let (model,_,mut report,semantic,entities,map)=build_direct(payload,true,true,true,STEP_INTERCHANGE_V9_CAPABILITY,scene,shared)?;
    certify_step_v8_topology_validated(&model)?;
    if protocol!="AP242" {report.metadata_loss.push(format!("{}.geometry_only",protocol.to_ascii_lowercase()));}
    Ok(((StepGeometryImport{model,protocol,report},semantic),entities,map))
}

pub fn import_step_v9(text: &str) -> Result<(Model, StepV8Certificate, StepV3Report)> {
    let (model, _, report) = import_step_direct(text, true, true, true, STEP_INTERCHANGE_V9_CAPABILITY)?;
    let mut certificate = certify_step_v8_topology_validated(&model)?;
    certificate.capability = STEP_INTERCHANGE_V9_CAPABILITY;
    certificate.notes.extend([
        "certified_interior_point_selectors", "bounded_freeform_poles",
        "general_affine_occurrences", "retained_open_shell_products",
    ]);
    Ok((model, certificate, report))
}

pub fn import_step_v9_with_metadata(text: &str) -> Result<(Model, StepV8Certificate, StepV3Report, StepSemanticMetadata)> {
    let (model, _, report, semantic, _, _) =
        import_step_direct_impl(text, true, true, true, STEP_INTERCHANGE_V9_CAPABILITY, true)?;
    let mut certificate = certify_step_v8_topology_validated(&model)?;
    certificate.capability = STEP_INTERCHANGE_V9_CAPABILITY;
    certificate.notes.extend([
        "certified_interior_point_selectors", "bounded_freeform_poles",
        "general_affine_occurrences", "retained_open_shell_products",
        "ap214_face_body_product_presentation", "typed_xde_product_attributes",
    ]);
    Ok((model, certificate, report, semantic.expect("metadata=true always returns semantic metadata")?))
}

/// Geometry with its product tree, names and colours for any retained protocol.
/// These records are common to AP203, AP214 and AP242.
pub fn import_step_scene(text: &str) -> Result<(Model, StepV8Certificate, StepV3Report, StepSemanticMetadata)> {
    let (protocol, payload) = exchange_structure::retained_payload(text, false)?;
    if protocol == "AP242" {
        return import_step_v9_with_metadata(text);
    }
    let (model, _, report, semantic, _, _) =
        build_direct(payload, true, true, true, STEP_INTERCHANGE_V9_CAPABILITY, true, false)?;
    let certificate = certify_step_v8_topology(&model)?;
    Ok((model, certificate, report, semantic.expect("metadata=true always returns semantic metadata")?))
}

fn step_v10_graph_identity(entities: &BTreeMap<usize, Entity>) -> Result<String> {
    // `/10` identity uses the Merkle content digest: the expanded-subgraph
    // text digest costs O(subtree text) per entity and dominated v10 imports.
    if let Some(identity) = crate::step_interchange_v3::cyclic_graph_identity(entities)? {
        return Ok(identity);
    }
    let mut cache = crate::step_interchange_v3::MerkleCache::new();
    let mut nodes = entities
        .keys()
        .map(|id| crate::step_interchange_v3::entity_digest_merkle_cached(entities, *id, &mut cache))
        .collect::<Result<Vec<_>>>()?;
    nodes.sort();
    Ok(hash(&nodes.join("\n")))
}

pub fn import_step_v10(text: &str) -> Result<(Model, StepV8Certificate, StepV10Document)> {
    let (model, cert, doc, ..) = read_v10(text, false)?;
    Ok((model,cert,doc))
}

/// STEP PMI is independently qualified. A malformed or ambiguous annotation
/// cannot erase otherwise importable geometry or create a guessed binding.
pub struct StepImportWithPmi {
    pub model:Model,
    pub certificate:StepV8Certificate,
    pub document:StepV10Document,
    pub pmi:BoundPmi,
}
pub type BoundPmi=crate::step_pmi::PmiResult<crate::step_pmi::StepPmiModel>;

pub fn import_step_v10_with_pmi(text:&str)->Result<StepImportWithPmi>{
    let (model,certificate,document,entities,map,_)=read_v10(text,false)?;
    let pmi=annotations::read(&model,&entities,&map)?;
    Ok(StepImportWithPmi{model,certificate,document,pmi})
}

/// The same document with its product tree, names and colours, which can fail on their own.
pub fn import_step_v10_with_scene(text: &str) -> Result<(StepImportWithPmi, Result<StepSemanticMetadata>)> {
    let (model, certificate, document, entities, map, scene) = read_v10(text, true)?;
    let pmi = annotations::read(&model, &entities, &map)?;
    let scene = scene.expect("metadata=true always returns semantic metadata");
    Ok((StepImportWithPmi { model, certificate, document, pmi }, scene))
}

type V10Read=(Model,StepV8Certificate,StepV10Document,BTreeMap<usize,Entity>,TopologyMapping,Option<Result<StepSemanticMetadata>>);
fn read_v10(text:&str,scene:bool)->Result<V10Read>{
    let (model, _, report, semantic, entities, map) =
        import_step_direct_impl(text, true, true, true, STEP_INTERCHANGE_V10_CAPABILITY, scene)?;
    let mut certificate = certify_step_v8_topology_validated(&model)?;
    certificate.notes.extend([
        "certified_interior_point_selectors", "bounded_freeform_poles",
        "general_affine_occurrences", "retained_open_shell_products",
    ]);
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
    let graph_identity = step_v10_graph_identity(&entities)?;
    let document = StepV10Document {
        trim_repairs: report.trim_repairs,
        source: text.to_string(),
        graph_identity,
        definition_identities: report.definition_identities,
        occurrence_identities: report.occurrence_identities,
        product_hierarchy: report.product_hierarchy,
        operator_identities,
        metadata_loss: report.metadata_loss,
        ignored_entities: report.ignored_entities,
    };
    Ok((model, certificate, document, entities, map, semantic))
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
