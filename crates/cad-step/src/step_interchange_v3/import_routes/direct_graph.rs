use super::*;

/// Exact identity placement: transforming by it is a no-op, and validation is
/// deferred to the aggregate model built by the caller.
fn is_identity_placement(matrix: [[f64; 4]; 4]) -> bool {
    matrix
        == [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ]
}

impl DirectImportRoute<'_> {
    pub(super) fn is_v9_or_later(&self) -> bool {
        matches!(self.capability, STEP_INTERCHANGE_V9_CAPABILITY | STEP_INTERCHANGE_V10_CAPABILITY)
    }

    fn whole_domain_proofs(&self) -> bool {
        matches!(
            self.capability,
            STEP_INTERCHANGE_V7_CAPABILITY
                | STEP_INTERCHANGE_V8_CAPABILITY
                | STEP_INTERCHANGE_V9_CAPABILITY
                | STEP_INTERCHANGE_V10_CAPABILITY
        )
    }

    fn allow_open_shells(&self) -> bool {
        self.is_v9_or_later()
    }

    fn skips_non_uniform_operators(&self) -> bool {
        self.allow_degenerate && self.capability != STEP_INTERCHANGE_V8_CAPABILITY
    }

    fn tolerance(&self, linked: &BTreeSet<usize>) -> Result<Option<f64>> {
        if !self.is_v9_or_later() {
            return uncertainty_mm(self.entities, linked);
        }
        let declared = coarse_uncertainty_mm(self.entities, linked)?;
        Ok(declared.map(|value| if self.wider > 1. { units::widened_mm(value, self.wider) } else { value }))
    }

    fn is_type(&self, id: usize, ty: &str) -> bool {
        call(self.entities, id).is_ok_and(|(found, _)| found == ty)
    }

    pub(super) fn build_options(&self, ap242_composition: bool) -> DirectBuildOptions {
        self.build_options_with_placement(ap242_composition, false)
    }

    /// Root builds with a reachable placement transform need content-derived
    /// ids before the affine transform validates the model.
    pub(super) fn build_options_with_placement(
        &self,
        ap242_composition: bool,
        placement: bool,
    ) -> DirectBuildOptions {
        DirectBuildOptions {
            tolerance_mm: DEFAULT_STEP_TOLERANCE_MM,
            analytic_surfaces: self.analytic_surfaces,
            ap242_composition,
            allow_degenerate: self.allow_degenerate,
            whole_domain_proofs: self.whole_domain_proofs(),
            interior_point_selectors: self.is_v9_or_later(),
            allow_open_shells: self.allow_open_shells(),
            preserve_authored_charts: self.capability == STEP_INTERCHANGE_V6_CAPABILITY,
            widened: self.wider > 1.,
            repair_pcurves: self.capability == STEP_INTERCHANGE_V10_CAPABILITY,
            ids: if !ap242_composition && self.authored_identity && !placement {
                // Authored `/3`/`/4` identities replace content-derived ids.
                crate::step_interchange_v3::BuildIds::Deferred
            } else if ap242_composition {
                // Occurrence components are assembled and rebuilt by the
                // aggregate model, which installs the content identities.
                crate::step_interchange_v3::BuildIds::Placeholder
            } else {
                crate::step_interchange_v3::BuildIds::Content
            },
        }
    }

    pub(super) fn select_representations(&self, auxiliary: &mut BTreeSet<usize>) -> Result<Vec<usize>> {
        if !self.ap242_composition {
            return Ok(self
                .entities
                .keys()
                .copied()
                .filter(|id| self.is_type(*id, EXACT_BREP_REPRESENTATION))
                .collect());
        }
        let mut selected = self.shape_definition_selections(auxiliary)?;
        if self.is_v9_or_later() && selected.iter().any(|id| self.is_type(*id, EXACT_BREP_REPRESENTATION)) {
            selected.retain(|id| {
                let construction = self.is_construction_geometry(*id);
                if construction {
                    auxiliary.insert(*id);
                }
                !construction
            });
        }
        if self.capability != STEP_INTERCHANGE_V10_CAPABILITY {
            self.check_admitted_products(&selected)?;
            return self.resolve_linked_exact_bodies(selected, auxiliary);
        }
        if assembly_occurrences::single_product_assembly(self.entities, &selected)? {
            self.check_admitted_products(&selected)?;
            return Ok(selected);
        }
        self.select_exact_root(selected, auxiliary)
    }

    /// AP203 (and some AP214) producers keep the exact B-rep in its own
    /// `ADVANCED_BREP_SHAPE_REPRESENTATION` and relate it to an otherwise
    /// empty product `SHAPE_REPRESENTATION` that holds only a placement
    /// frame.  The product container is not geometry: select the related
    /// body instead of importing the frame as an empty assembly.  Assembly
    /// files keep their occurrence graph through the ordinary walk.
    fn resolve_linked_exact_bodies(
        &self,
        selected: Vec<usize>,
        auxiliary: &mut BTreeSet<usize>,
    ) -> Result<Vec<usize>> {
        if assembly_occurrences::has_product_assembly(self.entities)? {
            return Ok(selected);
        }
        let mut resolved = Vec::with_capacity(selected.len());
        for id in selected {
            if self.is_type(id, EXACT_BREP_REPRESENTATION) || self.holds_direct_exact_body(id) {
                resolved.push(id);
                continue;
            }
            let incoming = self
                .untransformed_edges()
                .filter_map(|(from, to)| {
                    (to == id && self.is_type(from, EXACT_BREP_REPRESENTATION)).then_some(from)
                })
                .collect::<Vec<_>>();
            match incoming.as_slice() {
                [body] => {
                    auxiliary.insert(id);
                    resolved.push(*body);
                }
                _ => resolved.push(id),
            }
        }
        resolved.sort_unstable();
        resolved.dedup();
        Ok(resolved)
    }

    fn shape_definition_selections(&self, auxiliary: &mut BTreeSet<usize>) -> Result<Vec<usize>> {
        let style_contexts: BTreeSet<_> = self.entities.values().filter_map(|entity| {
            if let Value::Call(kind, args) = &entity.value
                && kind == "PRESENTATION_STYLE_BY_CONTEXT"
                && let [_, Value::Ref(context)] = args.as_slice() {
                return Some(*context);
            }
            None
        }).collect();
        let mut selected = Vec::<usize>::new();
        for entity in self.entities.values() {
            if let Value::Call(name, args) = &entity.value
                && name == "SHAPE_DEFINITION_REPRESENTATION"
                && let [_, representation] = args.as_slice()
            {
                let rep = one_ref(representation, "selected shape representation")?;
                if style_contexts.contains(&rep)
                    && let ("SHAPE_REPRESENTATION", [_, Value::List(items), _]) = call(self.entities, rep)?
                    && let [Value::Ref(frame)] = items.as_slice()
                    && self.is_type(*frame, "AXIS2_PLACEMENT_3D")
                    && let ("PRODUCT_DEFINITION_SHAPE", [_, _, Value::Ref(usage)]) =
                        call(self.entities, one_ref(&args[0], "occurrence style shape")?)?
                    && self.is_type(*usage, "NEXT_ASSEMBLY_USAGE_OCCURRENCE")
                {
                    auxiliary.insert(rep);
                    continue;
                }
                if self.is_v9_or_later() && self.describes_product_part(one_ref(&args[0], "represented definition")?) {
                    continue;
                }
                selected.push(rep);
            }
        }
        selected.sort_unstable();
        selected.dedup();
        if selected.is_empty() {
            return Err(refuse("AP242 import requires SHAPE_DEFINITION_REPRESENTATION selection"));
        }
        Ok(selected)
    }

    /// Datum targets and supplemental geometry are shapes of an aspect of the
    /// product: a property of a `SHAPE_ASPECT`, not the shape of the product.
    fn describes_product_part(&self, definition: usize) -> bool {
        matches!(call(self.entities, definition), Ok(("PROPERTY_DEFINITION", [_, _, Value::Ref(of)]))
            if call(self.entities, *of).is_ok_and(|(ty, _)| ty != "PRODUCT_DEFINITION" && ty != "PRODUCT_DEFINITION_SHAPE"))
    }

    /// A wireframe, or a product that is only a coordinate frame, next to the exact body.
    fn is_construction_geometry(&self, id: usize) -> bool {
        match call(self.entities, id) {
            Ok(("GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION", _)) => true,
            Ok(("SHAPE_REPRESENTATION", [_, Value::List(items), _])) => {
                items.iter().all(|item| matches!(item, Value::Ref(item) if self.is_type(*item, "AXIS2_PLACEMENT_3D")))
                    && !self.entities.keys().any(|other| {
                        relationship_components(self.entities, *other)
                            .is_ok_and(|link| link.is_some_and(|(from, to, _)| from == id || to == id))
                    })
            }
            _ => false,
        }
    }

    fn check_admitted_products(&self, selected: &[usize]) -> Result<()> {
        let allow_open_shells = self.allow_open_shells();
        for id in selected {
            let (ty, _) = call(self.entities, *id)?;
            if ty != EXACT_BREP_REPRESENTATION
                && !(allow_open_shells && ty == "SHAPE_REPRESENTATION")
                && !(allow_open_shells && matches!(ty, "MANIFOLD_SURFACE_SHAPE_REPRESENTATION" | bounded::REPRESENTATION))
            {
                return Err(refuse("Selected representation is outside the admitted direct B-rep products"));
            }
        }
        Ok(())
    }

    fn holds_direct_exact_body(&self, id: usize) -> bool {
        call(self.entities, id).is_ok_and(|(ty, args)| {
            ty == "SHAPE_REPRESENTATION"
                && args.get(1).is_some_and(|items| {
                    list(items, "exact representation items").is_ok_and(|items| {
                        items.iter().any(|item| {
                            one_ref(item, "exact representation item").is_ok_and(|item| {
                                call(self.entities, item)
                                    .is_ok_and(|(ty, _)| matches!(ty, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS"))
                            })
                        })
                    })
                })
        })
    }

    /// Representation relationships without a transformation operator.
    fn untransformed_edges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.entities.keys().filter_map(|relationship| {
            relationship_components(self.entities, *relationship)
                .ok()
                .flatten()
                .and_then(|(from, to, operator)| (operator == 0).then_some((from, to)))
        })
    }

    fn links_exact_representation(&self, id: usize) -> bool {
        self.untransformed_edges().any(|(from, to)| {
            (from == id || to == id) && self.is_type(if from == id { to } else { from }, EXACT_BREP_REPRESENTATION)
        })
    }

    fn select_exact_root(&self, selected: Vec<usize>, auxiliary: &mut BTreeSet<usize>) -> Result<Vec<usize>> {
        let exact = selected
            .iter()
            .copied()
            .filter(|id| self.is_type(*id, EXACT_BREP_REPRESENTATION))
            .collect::<Vec<_>>();
        let direct_exact = selected.iter().copied().filter(|id| self.holds_direct_exact_body(*id)).collect::<Vec<_>>();
        let containers = selected
            .iter()
            .copied()
            .filter(|id| !exact.contains(id) && !direct_exact.contains(id))
            .filter(|id| self.is_type(*id, "SHAPE_REPRESENTATION"))
            .filter(|id| self.links_exact_representation(*id))
            .collect::<Vec<_>>();
        if !exact.is_empty() || !containers.is_empty() {
            let root = self.container_root(&exact, &containers, auxiliary)?;
            auxiliary.extend(containers.iter().copied());
            auxiliary.extend(selected.iter().copied().filter(|id| *id != root));
            return Ok(vec![root]);
        }
        if let Some(&root) = direct_exact.first() {
            if direct_exact.len() != 1 {
                return Err(refuse(AMBIGUOUS_EXACT_ROOTS));
            }
            auxiliary.extend(selected.iter().copied().filter(|id| *id != root));
            return Ok(direct_exact);
        }
        self.check_admitted_products(&selected)?;
        Ok(selected)
    }

    fn container_root(&self, exact: &[usize], containers: &[usize], auxiliary: &mut BTreeSet<usize>) -> Result<usize> {
        if containers.len() > 1 || containers.is_empty() && exact.len() != 1 || containers.len() == 1 && exact.len() > 1 {
            return Err(refuse(AMBIGUOUS_EXACT_ROOTS));
        }
        let Some(mut root) = containers.first().or_else(|| exact.first()).copied() else {
            return Err(refuse(AMBIGUOUS_EXACT_ROOTS));
        };
        if containers.is_empty() {
            return Ok(root);
        }
        let unlinked = |candidate: usize| {
            !self
                .untransformed_edges()
                .any(|(from, to)| from == root && to == candidate || from == candidate && to == root)
        };
        if exact.iter().any(|candidate| unlinked(*candidate)) {
            return Err(refuse(AMBIGUOUS_EXACT_ROOTS));
        }
        let incoming = self
            .untransformed_edges()
            .filter_map(|(from, to)| (to == root && self.is_type(from, EXACT_BREP_REPRESENTATION)).then_some(from))
            .collect::<Vec<_>>();
        if incoming.len() > 1 {
            return Err(refuse(AMBIGUOUS_EXACT_ROOTS));
        }
        if let Some(exact) = incoming.first() {
            auxiliary.insert(root);
            root = *exact;
        }
        Ok(root)
    }

    pub(super) fn all_bodies(&self) -> Vec<usize> {
        let allow_open_shells = self.allow_open_shells();
        self.entities
            .keys()
            .copied()
            .filter(|id| {
                call(self.entities, *id).is_ok_and(|(ty, _)| {
                    matches!(ty, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS")
                        || allow_open_shells && (ty == "SHELL_BASED_SURFACE_MODEL" || bounded::item(ty))
                })
            })
            .collect()
    }

    pub(super) fn occurrences(&self, representations: &[usize]) -> Result<Vec<RepresentationOccurrence>> {
        if !self.ap242_composition {
            return Ok(Vec::new());
        }
        representation_occurrences(
            self.entities,
            representations,
            self.skips_non_uniform_operators(),
            self.is_v9_or_later(),
            self.allow_open_shells(),
        )
    }

    pub(super) fn occurrence_identities(&self, occurrences: &[RepresentationOccurrence]) -> Result<(Vec<String>, Vec<String>)> {
        let mut definition_identities = Vec::new();
        let mut occurrence_identities = Vec::new();
        if !self.allow_degenerate {
            return Ok((definition_identities, occurrence_identities));
        }
        let mut repeats = BTreeMap::new();
        // Occurrence identities use the Merkle content digest: an expanded
        // subgraph-text digest re-formats the whole representation per
        // occurrence and dominated AP242 imports.
        let mut digests = crate::step_interchange_v3::MerkleCache::new();
        for occurrence in occurrences {
            let definition = format!(
                "representation:{}",
                crate::step_interchange_v3::entity_digest_merkle_cached(
                    self.entities,
                    occurrence.representation,
                    &mut digests,
                )?
            );
            if !definition_identities.contains(&definition) {
                definition_identities.push(definition)
            }
            let path = occurrence
                .path
                .iter()
                .map(|id| {
                    crate::step_interchange_v3::entity_digest_merkle_cached(
                        self.entities,
                        *id,
                        &mut digests,
                    )
                })
                .collect::<Result<Vec<_>>>()?
                .join("/");
            let matrix = occurrence
                .transform
                .iter()
                .flatten()
                .map(|value| format!("{:016x}", value.to_bits()))
                .collect::<String>();
            let key = path + &matrix;
            let ordinal = repeats.entry(hash(&key)).or_insert(0usize);
            let identity = if *ordinal == 0 {
                hash(&key)
            } else {
                hash(&format!("{key}/instance-{ordinal}"))
            };
            *ordinal += 1;
            occurrence_identities.push(format!("occurrence:{identity}"));
        }
        Ok((definition_identities, occurrence_identities))
    }

    pub(super) fn product_hierarchy(&self) -> Vec<String> {
        if !self.allow_degenerate {
            return Vec::new();
        }
        self.entities
            .keys()
            .filter_map(|id| {
                let (ty, args) = call(self.entities, *id).ok()?;
                product_hierarchy_entry(*id, ty, args)
            })
            .collect()
    }

    pub(super) fn external_references(&self) -> Vec<String> {
        if !self.allow_degenerate {
            return Vec::new();
        }
        self.entities
            .keys()
            .filter_map(|id| {
                let (ty, args) = call(self.entities, *id).ok()?;
                let uri = args.first().filter(|_| ty == "DOCUMENT_FILE")?;
                Some(format!("#{}:{}", id, string_value(uri, "document URI").ok()?))
            })
            .collect()
    }

    pub(super) fn linked_graph(&self, graph_roots: &[usize], occurrences: &[RepresentationOccurrence]) -> Result<BTreeSet<usize>> {
        let mut linked = reachable(self.entities, graph_roots)?;
        if self.ap242_composition {
            // Explicit retained assemblies also own their selected container frames and units.
            let retained_assembly = self.capability == STEP_INTERCHANGE_V10_CAPABILITY
                && graph_roots.len() > 1 && occurrences.iter().any(|occ| occ.path.len() > 1);
            if self.capability != STEP_INTERCHANGE_V9_CAPABILITY && !retained_assembly {
                linked.clear();
            }
            for occurrence in occurrences {
                linked.extend(occurrence.linked.iter().copied())
            }
        }
        Ok(linked)
    }

    pub(super) fn extend_auxiliary(&self, representations: &[usize], auxiliary: &mut BTreeSet<usize>) -> Result<()> {
        loop {
            let previous = auxiliary.len();
            for (id, entity) in self.entities {
                // Only complex instances and the plain relationship class can
                // form an auxiliary relationship; skip the rest of the file.
                let candidate = match &entity.value {
                    crate::step_part21::Value::Call(name, _) => {
                        name == "SHAPE_REPRESENTATION_RELATIONSHIP"
                            || name == "REPRESENTATION_RELATIONSHIP"
                    }
                    crate::step_part21::Value::List(_) => true,
                    _ => false,
                };
                if !candidate {
                    continue;
                }
                if let Some((from, to, 0)) = relationship_components(self.entities, *id)?
                    && (representations.contains(&from) || auxiliary.contains(&from))
                    && call(self.entities, to)?.0 != EXACT_BREP_REPRESENTATION
                {
                    auxiliary.insert(to);
                }
            }
            if auxiliary.len() == previous {
                break;
            }
        }
        for rep in representations {
            let (_, args) = call(self.entities, *rep)?;
            if let Some(items) = args.get(1) {
                for item in list(items, "selected representation items")? {
                    let item = one_ref(item, "selected representation item")?;
                    if matches!(call(self.entities, item)?.0, "MAPPED_ITEM" | "GEOMETRIC_CURVE_SET") {
                        auxiliary.insert(item);
                    }
                }
            }
        }
        Ok(())
    }

    fn is_skipped_non_uniform_operator(&self, id: usize) -> Result<bool> {
        if !self.skips_non_uniform_operators() {
            return Ok(false);
        }
        // Only a complex instance or the operator class itself can carry the
        // component; this avoids one components() Vec per reachable entity.
        let Some(entity) = self.entities.get(&id) else {
            return Err(refuse(format!("Missing reference #{id}")));
        };
        match &entity.value {
            crate::step_part21::Value::Call(name, _) => Ok(name == NON_UNIFORM_OPERATOR),
            crate::step_part21::Value::List(_) => {
                Ok(component(&components(self.entities, id)?, NON_UNIFORM_OPERATOR).is_some())
            }
            _ => Err(refuse(format!("Reference #{id} is not an entity call"))),
        }
    }

    pub(super) fn check_reachable_types(&self, linked: &BTreeSet<usize>) -> Result<()> {
        for id in linked {
            if self.is_skipped_non_uniform_operator(*id)? {
                continue;
            }
            let (ty, _) = call(self.entities, *id)?;
            if self.allow_open_shells() && matches!(ty, bounded::REPRESENTATION | "GEOMETRIC_SET" | "POLYLINE"
                | "BOUNDARY_CURVE" | "OUTER_BOUNDARY_CURVE" | "COMPOSITE_CURVE_SEGMENT"
                | "COMPOSITE_CURVE_ON_SURFACE" | "BOUNDED_PCURVE" | "BOUNDED_SURFACE_CURVE") {
                continue;
            }
            if !REACHABLE_TYPES.contains(&ty) && !matches!(ty, "COMPLEX") {
                return Err(refuse(format!("Reachable entity {ty} is outside the direct finite graph subset")));
            }
        }
        Ok(())
    }

    pub(super) fn ignored_entities(&self, linked: &BTreeSet<usize>, auxiliary_linked: &BTreeSet<usize>) -> Result<BTreeSet<String>> {
        let mut ignored = BTreeSet::new();
        for id in self.entities.keys() {
            if linked.contains(id) {
                continue;
            }
            if auxiliary_linked.contains(id) {
                ignored.insert(call(self.entities, *id)?.0.to_string());
                continue;
            }
            if self.ap242_composition && relationship_components(self.entities, *id)?.is_some() {
                continue;
            }
            if self.is_skipped_non_uniform_operator(*id)? {
                continue;
            }
            if self.entities.get(id).is_some_and(|entity| matches!(entity.value, Value::List(_))) {
                let parts = components(self.entities, *id)?;
                if parts.iter().all(|(ty, _)| UNREACHABLE_ALLOWLIST.contains(ty)) {
                    ignored.extend(parts.into_iter().map(|(ty, _)| ty.to_string()));
                    continue;
                }
            }
            let (ty, _) = call(self.entities, *id)?;
            if self.allow_degenerate
                && (matches!(ty, "NEXT_ASSEMBLY_USAGE_OCCURRENCE" | "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")
                    || EXTERNAL_REFERENCE_TYPES.contains(&ty))
            {
                continue;
            }
            if UNREACHABLE_ALLOWLIST.contains(&ty) {
                ignored.insert(ty.to_string());
            } else {
                return Err(refuse(format!("Unreachable entity {ty} is not presentation metadata allowlisted by /3")));
            }
        }
        Ok(ignored)
    }

    /// For each occurrence, the first one that places the same bodies in the same units.
    pub(super) fn first_placements(&self, occurrences: &[RepresentationOccurrence]) -> Result<Vec<usize>> {
        let mut first = BTreeMap::new();
        occurrences.iter().enumerate().map(|(index, item)| {
            let scale = length_scale(self.entities, &item.linked, false)?;
            let tolerance = self.tolerance(&item.linked)?.unwrap_or(DEFAULT_STEP_TOLERANCE_MM);
            let angle = chart_units::angle(self.entities, &item.linked)?;
            let key = (item.representation, item.bodies.as_slice(), scale.to_bits(), tolerance.to_bits(), angle.to_bits());
            Ok(*first.entry(key).or_insert(index))
        }).collect()
    }

    pub(super) fn build_occurrence_model(&self, occurrences: Vec<RepresentationOccurrence>) -> Result<(Model, TopologyMapping, Vec<crate::TrimRepair>)> {
        if occurrences.is_empty() {
            return Err(refuse("Selected placement graph contains no manifold B-rep occurrence"));
        }
        let mut aggregate = Model::empty(DEFAULT_STEP_TOLERANCE_MM)?;
        let mut accuracies = Vec::new();
        let mut aggregate_map = Vec::new();
        let mut repairs = Vec::new();
        let has_coincident_occurrences = occurrences.iter().any(|occurrence| occurrence.coincident);
        let mut stage = Stage::new(STAGE, occurrences.len());
        for occurrence in occurrences {
            stage.step()?;
            let scale = length_scale(self.entities, &occurrence.linked, false)?;
            let tolerance_mm = self.tolerance(&occurrence.linked)?.unwrap_or(DEFAULT_STEP_TOLERANCE_MM);
            accuracies.push(tolerance_mm);
            let mut options = self.build_options(true);
            options.tolerance_mm = tolerance_mm;
            let (mut component, map, changes) = build_direct_roots(
                self.entities, &occurrence.bodies, scale,
                chart_units::angle(self.entities, &occurrence.linked)?, options,
            )?;
            repairs.extend(changes);
            component.tolerance_mm = tolerance_mm;
            // An identity placement is the authored chart itself; defer
            // validation to the assembled aggregate instead of validating the
            // component twice inside `affine`.
            let component = if is_identity_placement(occurrence.transform) {
                component
            } else {
                brep_core::transform::affine(&component, occurrence.transform)?
            };
            append_direct_model(&mut aggregate, component, &map, &mut aggregate_map);
        }
        accuracies.sort_by(f64::total_cmp);
        accuracies.dedup();
        aggregate.tolerance_mm = accuracies.last().copied().unwrap_or(DEFAULT_STEP_TOLERANCE_MM);
        aggregate.rebuild_topology_ids();
        if has_coincident_occurrences {
            assign_occurrence_topology_ids(&mut aggregate, self.capability);
        }
        settle_accuracy(&mut aggregate, &accuracies);
        Ok((aggregate, aggregate_map, repairs))
    }

    pub(super) fn build_root_model(&self, linked: &BTreeSet<usize>, roots: &[usize]) -> Result<(Model, TopologyMapping, Vec<crate::TrimRepair>)> {
        let scale = length_scale(self.entities, linked, true)?;
        let tolerance_mm = uncertainty_mm(self.entities, linked)?.unwrap_or(DEFAULT_STEP_TOLERANCE_MM);
        let placement = reachable_transform(self.entities, linked, scale, false)?;
        // A reachable placement transforms the model before authored ids are
        // restored, and that transform validates the id tables: keep the
        // content-derived ids in that case.
        let mut options = self.build_options_with_placement(false, placement.is_some());
        options.tolerance_mm = tolerance_mm;
        let (mut model, map, repairs) = build_direct_roots(
            self.entities,
            roots,
            scale,
            chart_units::angle(self.entities, linked)?,
            options,
        )?;
        model.tolerance_mm = tolerance_mm;
        if let Some(matrix) = placement
            && !is_identity_placement(matrix)
        {
            model = brep_core::transform::affine(&model, matrix)?
        }
        Ok((model, map, repairs))
    }

    pub(super) fn identity_report(
        &self,
        occurrence_count: usize,
        identity_map: &TopologyMapping,
        model: &mut Model,
    ) -> Result<crate::step_interchange::StepIdentityReport> {
        if occurrence_count > 1 && (self.is_v9_or_later() || self.allow_degenerate) {
            return Ok(crate::step_interchange::StepIdentityReport {
                preserved: false,
                source: "assembly-definition-plus-occurrence",
                preserved_count: 0,
                created_count: identity_map.len(),
                lost_count: 0,
            });
        }
        restore_identity(self.entities, identity_map, model)
    }

    pub(super) fn metadata_loss(&self, identity_preserved: bool, has_auxiliary: bool) -> Vec<String> {
        let mut metadata_loss: Vec<String> = if identity_preserved {
            vec![]
        } else if self.allow_degenerate {
            vec!["topology.occurrence_instance_ids_created".into(), "presentation_style".into()]
        } else {
            vec![
                "representation_item.name".into(),
                "product.id".into(),
                "product.name".into(),
                "product.description".into(),
                "presentation_style".into(),
            ]
        };
        if has_auxiliary {
            metadata_loss.push("projection.non_exact_representations_retained_as_metadata".into());
        }
        metadata_loss
    }

    /// Faces of open shells that stand beside the imported bodies, as many drawings and
    /// tolerance marks do. They are not part of any body, so the report has to name them.
    pub(super) fn sheet_faces_left_out(&self, imported: &TopologyMapping) -> usize {
        if !self.allow_open_shells() {
            return 0;
        }
        let used = imported.iter().filter(|(kind, ..)| *kind == TopoKind::Face).map(|item| item.2).collect::<BTreeSet<_>>();
        let faces = |shell: &usize| match call(self.entities, *shell) {
            Ok(("OPEN_SHELL", [_, Value::List(faces)])) => {
                faces.iter().filter(|face| matches!(face, Value::Ref(id) if !used.contains(id))).count()
            }
            _ => 0,
        };
        self.entities.keys().map(faces).sum()
    }

    pub(super) fn certificate_notes(&self) -> Vec<&'static str> {
        let mut notes = BASE_CERTIFICATE_NOTES.to_vec();
        if self.whole_domain_proofs() {
            notes.push("whole_domain_rational_boundary_and_constant_pole_identity");
        }
        if self.is_v9_or_later() {
            notes.extend([
                "certified_trimmed_curve_point_inverse",
                "bounded_freeform_collapsed_boundary_ownership",
                "invertible_general_affine_occurrences",
                "open_shell_surface_products",
            ]);
        }
        notes
    }

    pub(super) fn semantic_metadata(&self, identity_map: &TopologyMapping, placed: &[assembly_scene::PlacedBodies]) -> Result<StepSemanticMetadata> {
        let mut xde = step_xde::parse(self.entities, identity_map)?;
        let assembly = if placed.is_empty() {
            Vec::new()
        } else {
            let selected = self.shape_definition_selections(&mut BTreeSet::new())?;
            assembly_scene::read(self.entities, &selected, placed, identity_map)?
        };
        // A container product owns the bodies of the exact representation linked to it.
        for node in &assembly {
            for &body in &node.bodies {
                xde.body_products[body] = xde.body_products[body].or(node.product);
            }
        }
        let presentation = step_presentation::parse(self.entities, identity_map, &xde.body_products, xde.product_parents.clone(), self.shared)?;
        Ok(StepSemanticMetadata { presentation, xde, assembly })
    }
}

/// The smallest accuracy stated in the file at which all bodies hold together. An exact body beside
/// a coarse one keeps its accuracy when the coarse one is better than it states.
fn settle_accuracy(model: &mut Model, accuracies: &[f64]) {
    const CELLS: usize = 1_000_000;
    for &accuracy in accuracies {
        model.tolerance_mm = accuracy;
        if accuracies.last() == Some(&accuracy) || model.validate_continuous(CELLS).is_ok() {
            return;
        }
    }
}
