use super::*;

/// Import an AP242 assembly without expanding all of its placements into
/// a single B-rep. Each distinct definition is built and validated once.
pub fn import_step_shared_assembly(text: &str) -> Result<StepSharedAssembly> {
    Ok(read_shared_products(text, false, None, None)?.0)
}

/// Shared geometry and product labels resolved through the selected STEP graph.
pub struct NamedStepAssembly {
    pub assembly: StepSharedAssembly,
    pub name: String,
    /// Labels indexed by the definition referenced by each occurrence.
    pub definition_names: Vec<String>,
}

/// A part definition and its placed quantity in the flattened assembly.
#[derive(Debug, PartialEq, Eq)]
pub struct StepPartsListRow<'a> {
    pub definition: usize,
    pub name: &'a str,
    pub quantity: usize,
}

/// Face-carrier storage per referenced definition, before and after expanding placements.
#[derive(Debug, PartialEq, Eq)]
pub struct StepPartSurfaceUsage<'a> {
    pub part: StepPartsListRow<'a>,
    pub stored_faces: usize,
    pub placed_faces: usize,
    pub stored_poles: u64,
    pub placed_poles: u64,
}

/// Quantity change for one label and indexed local geometry. The optional
/// indices identify a representative definition on each side.
#[derive(Debug, PartialEq, Eq)]
pub struct StepPartQuantityChange {
    pub name: String,
    pub before_definition: Option<usize>,
    pub after_definition: Option<usize>,
    pub before: usize,
    pub after: usize,
}

impl NamedStepAssembly {
    /// Keep product labels when nonuniform scales and reflections require
    /// separate local definitions for exchange with rigid-placement readers.
    pub fn export_step_with_baked_scales(&self) -> Result<String> {
        if self.definition_names.len() != self.assembly.definitions().len() {
            return Err(refuse("Expected one product label per source definition"));
        }
        let (baked, sources) = self.assembly.with_baked_scales()?;
        let labels: Vec<_> = sources.iter().map(|&i| self.definition_names[i].as_str()).collect();
        crate::export_named_step_assembly(&baked, &self.name, &labels)
    }

    /// Compare flat parts lists across revisions, combining duplicate definitions
    /// within either revision and ignoring placement order and rigid motion.
    pub fn parts_list_changes(&self, revised: &Self) -> Result<Vec<StepPartQuantityChange>> {
        let mut groups: Vec<(&Model, StepPartQuantityChange)> = Vec::new();
        for (assembly, after) in [(self, false), (revised, true)] {
            for part in assembly.parts_list()? {
                let model = &assembly.assembly.definitions()[part.definition];
                let index = groups.iter().position(|(other, row)| row.name == part.name && other.0 == model.0);
                let change = match index {
                    Some(i) => &mut groups[i].1,
                    None => &mut groups.push_mut((model, StepPartQuantityChange {
                        name: part.name.to_owned(), before_definition: None, after_definition: None,
                        before: 0, after: 0,
                    })).1,
                };
                if after {
                    change.after += part.quantity;
                    change.after_definition.get_or_insert(part.definition);
                } else {
                    change.before += part.quantity;
                    change.before_definition.get_or_insert(part.definition);
                }
            }
        }
        Ok(groups.into_iter().map(|(_,row)| row).filter(|row| row.before != row.after).collect())
    }

    /// Consolidate definitions with equal names and equal indexed local B-reps.
    /// The first matching part supplies the retained topology identifiers.
    pub fn consolidate_named_parts(&mut self) -> Result<usize> {
        let labels = &self.definition_names;
        if labels.len() != self.assembly.definitions().len() {
            return Err(refuse("Expected one label per part before consolidation"));
        }
        let retained = self.assembly.deduplicate_matching(|a,b| labels[a] == labels[b]);
        let removed = labels.len() - retained.len();
        self.definition_names = retained.into_iter().map(|i| labels[i].clone()).collect();
        Ok(removed)
    }

    /// Place another named assembly under a rigid transform. The resulting
    /// flat parts list retains separate definitions even when labels coincide.
    /// The returned range maps source definition indices into the destination.
    pub fn append_named_assembly(&mut self, source: Self, placement: [[f64; 4]; 4])
        -> Result<std::ops::Range<usize>> {
        for assembly in [&*self, &source] {
            if assembly.definition_names.len() != assembly.assembly.definitions().len() {
                return Err(refuse("Expected one label per appended part definition"));
            }
        }
        let start = self.definition_names.len();
        self.assembly.append_assembly(source.assembly, placement)?;
        self.definition_names.extend(source.definition_names);
        Ok(start..self.definition_names.len())
    }

    /// Apply one named local-space geometry revision to selected occurrences.
    /// Selecting the whole part revises its existing definition and label in place.
    pub fn replace_named_variant(&mut self, selection: &[usize], model: Model, name: String) -> Result<usize> {
        if self.definition_names.len() != self.assembly.definitions().len()
            || name.is_empty() || name.chars().any(char::is_control) {
            return Err(refuse("Expected consistent definition labels and a printable variant name"));
        }
        if model.bodies.len() != 1 || model.shells.iter().any(|shell| !shell.closed) {
            return Err(refuse("Named STEP variant requires one closed solid"));
        }
        let definition = self.assembly.replace_variant(selection, model)?;
        if definition == self.definition_names.len() { self.definition_names.push(name); }
        else { self.definition_names[definition] = name; }
        Ok(definition)
    }

    /// Export all occurrences of the selected parts-list definitions in their
    /// original assembly coordinates. Definition indices, not labels, select parts.
    pub fn export_selected_parts(&self, definitions: &[usize], assembly_name: &str) -> Result<String> {
        let count = self.assembly.definitions().len();
        if self.definition_names.len() != count || definitions.is_empty() || definitions.len() > count {
            return Err(refuse("Expected a nonempty selection of named assembly definitions"));
        }
        let selected: BTreeSet<_> = definitions.iter().copied().collect();
        if selected.len() != definitions.len() || selected.iter().any(|&index| index >= count) {
            return Err(refuse("Invalid or duplicate part definition index"));
        }
        let indices: Vec<_> = self.assembly.occurrences().iter().enumerate()
            .filter(|(_, part)| selected.contains(&part.definition)).map(|(index, _)| index).collect();
        let subset = self.named_subset(&indices, assembly_name)?;
        let labels: Vec<_> = subset.definition_names.iter().map(String::as_str).collect();
        crate::export_named_step_assembly(&subset.assembly, &subset.name, &labels)
    }

    fn named_subset(&self, indices: &[usize], name: &str) -> Result<Self> {
        let subset = self.assembly.extract_occurrences(indices)?;
        let mut labels = vec![String::new(); subset.definitions().len()];
        for (&source, part) in indices.iter().zip(subset.occurrences()) {
            let original = self.assembly.occurrences()[source].definition;
            labels[part.definition] = self.definition_names[original].clone();
        }
        Ok(Self { assembly: subset, name: name.to_owned(), definition_names: labels })
    }

    /// Rank parts by the number of surface control points saved by sharing a
    /// definition. Each face contributes its complete tensor grid once.
    pub fn surface_usage(&self) -> Result<Vec<StepPartSurfaceUsage<'_>>> {
        let mut rows = Vec::new();
        for part in self.parts_list()? {
            let model = &self.assembly.definitions()[part.definition];
            let stored_faces = model.faces.len();
            let stored_poles = model.faces.iter().flat_map(|face| &face.surface.control_points)
                .map(|row| row.len() as u64).sum::<u64>();
            let placed_poles = stored_poles.checked_mul(part.quantity as u64)
                .ok_or_else(|| refuse("Placed surface pole count exceeds capacity"))?;
            let placed_faces = stored_faces.checked_mul(part.quantity)
                .ok_or_else(|| refuse("Placed face count exceeds capacity"))?;
            rows.push(StepPartSurfaceUsage { part, stored_faces, placed_faces, stored_poles, placed_poles });
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.placed_poles - row.stored_poles));
        Ok(rows)
    }

    /// Count placements by definition identity, including coincident placements.
    /// A scale or orientation on a placement does not create a new definition.
    pub fn parts_list(&self) -> Result<Vec<StepPartsListRow<'_>>> {
        if self.definition_names.len() != self.assembly.definitions().len() {
            return Err(refuse("Expected one parts-list label per definition"));
        }
        let mut quantities = vec![0; self.definition_names.len()];
        for occurrence in self.assembly.occurrences() { quantities[occurrence.definition] += 1; }
        Ok(quantities.into_iter().enumerate().filter(|(_, quantity)| *quantity > 0)
            .map(|(definition, quantity)| StepPartsListRow {
                definition, name: &self.definition_names[definition], quantity,
            }).collect())
    }
}

type ContextualColours = (BTreeMap<usize, usize>, BTreeMap<(usize, usize), [f64; 3]>);

/// Occurrence shape per placement relationship, and the colour of a solid in that shape.
pub(super) fn contextual_colours(entities: &BTreeMap<usize, Entity>) -> Result<ContextualColours> {
    let mut shapes = BTreeMap::new();
    let mut contexts = BTreeMap::new();
    for entity in entities.values() {
        if let Value::Call(kind, args) = &entity.value
            && let [Value::Ref(first), Value::Ref(second)] = args.as_slice() {
            match kind.as_str() {
                "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION" => { shapes.insert(*first, *second); }
                "SHAPE_DEFINITION_REPRESENTATION" => {
                    if contexts.insert(*second, *first).is_some_and(|other| other != *first) {
                        return Err(refuse("Ambiguous STEP presentation context"));
                    }
                }
                _ => {}
            }
        }
    }
    let mut colours = BTreeMap::new();
    for entity in entities.values() {
        let Value::Call(kind, args) = &entity.value else { continue };
        let [_, Value::List(styles), Value::Ref(body)] = args.as_slice() else { continue };
        if kind != "STYLED_ITEM" || !matches!(call(entities, *body)?.0, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS") {
            continue;
        }
        for style in styles {
            let style = one_ref(style, "occurrence style assignment")?;
            let ("PRESENTATION_STYLE_BY_CONTEXT", [Value::List(items), Value::Ref(context)]) =
                call(entities, style)? else { continue };
            let shape = contexts.get(context).ok_or_else(|| refuse("Missing occurrence style context"))?;
            for item in items {
                if let Some(rgb) = step_presentation::colour(entities, one_ref(item, "contextual style")?, 0)? {
                    let value = [rgb.red, rgb.green, rgb.blue];
                    if colours.insert((*shape, *body), value).is_some_and(|other| other != value) {
                        return Err(refuse("Conflicting colours on the same occurrence"));
                    }
                }
            }
        }
    }
    Ok((shapes, colours))
}

/// Read explicit contextual solid surface colours in shared assembly occurrence order.
pub fn import_step_occurrence_colours(text: &str) -> Result<Vec<Option<[f64; 3]>>> {
    let entities = parse(validate_exchange_structure(text)?)?;
    let authored_identity = super::has_authored_identity(&entities);
    let route = DirectImportRoute {
        widened: false, shared: false,
        entities: &entities, capability: STEP_INTERCHANGE_V9_CAPABILITY,
        analytic_surfaces: true, ap242_composition: true, allow_degenerate: true,
        authored_identity,
    };
    let (placements, _, _, _, _) = inspect_direct_graph(&route)?;
    let (shapes, colours) = contextual_colours(&entities)?;
    placements.iter().map(|placement| {
        let shape = placement.path.iter().rev().nth(1).and_then(|rel| shapes.get(rel));
        let Some(shape) = shape else { return Ok(None) };
        let mut values = placement.bodies.iter().map(|body| colours.get(&(*shape, *body)).copied());
        let value = values.next().flatten();
        if values.any(|other| other != value) {
            return Err(refuse("Several body colours on the same occurrence"));
        }
        Ok(value)
    }).collect()
}

pub fn import_named_step_assembly(text: &str) -> Result<NamedStepAssembly> {
    let (assembly, labels) = read_shared_products(text, true, None, None)?;
    let (name, definition_names) = labels.ok_or_else(|| refuse("Missing assembly product names"))?;
    Ok(NamedStepAssembly { assembly, name, definition_names })
}

/// Import the shared geometry and the complete product-name path of each
/// occurrence, in placement order. Paths include the assembly root and leaf.
pub fn import_step_product_paths(text: &str) -> Result<(NamedStepAssembly, Vec<Vec<String>>)> {
    let mut paths = Vec::new();
    let (assembly, labels) = read_shared_products(text, true, Some(&mut paths), None)?;
    let (name, definition_names) = labels.ok_or_else(|| refuse("Missing assembly product names"))?;
    Ok((NamedStepAssembly { assembly, name, definition_names }, paths))
}

/// Quantities of one shared definition inside a branch and elsewhere in the assembly.
#[derive(Debug, PartialEq, Eq)]
pub struct StepBranchPartQuantity {
    pub definition: usize,
    pub name: String,
    pub inside: usize,
    pub outside: usize,
}

/// Report selected definitions in source-definition order. Coincident placements
/// count separately. Equal product labels do not merge distinct geometry.
pub fn step_branch_parts_list(text: &str, prefix: &[&str]) -> Result<Vec<StepBranchPartQuantity>> {
    if prefix.is_empty() { return Err(refuse("Expected a nonempty STEP product path")); }
    let (scene, paths) = import_step_product_paths(text)?;
    let indices = product_prefix_indices(&paths, prefix);
    if indices.is_empty() { return Err(refuse("No occurrence matches the STEP product path")); }
    let mut counts = vec![0; scene.definition_names.len()];
    for i in indices {
        counts[scene.assembly.occurrences()[i].definition] += 1;
    }
    Ok(scene.parts_list()?.into_iter().filter_map(|part| {
        let inside = counts[part.definition];
        (inside > 0).then(|| StepBranchPartQuantity {
            definition: part.definition, name: part.name.to_owned(), inside, outside: part.quantity - inside,
        })
    }).collect())
}

/// Mass (kg), world centre (mm) and central inertia (kg mm²) of placements
/// below a product path. The caller supplies a density in kg/mm³ for each
/// selected occurrence. Coincident placements contribute independently.
pub fn step_branch_mass_properties(
    text: &str, prefix: &[&str], relative_tolerance: f64, max_evaluations_per_definition: usize,
    mut density: impl FnMut(&[String], &StepAssemblyOccurrence) -> Result<f64>,
) -> Result<brep_core::analysis::AssemblyMass> {
    if prefix.is_empty() { return Err(refuse("Expected a nonempty STEP product path")); }
    let (scene, paths) = import_step_product_paths(text)?;
    let indices = product_prefix_indices(&paths, prefix);
    let subset = scene.assembly.extract_occurrences(&indices)?;
    let densities = indices.iter().map(|&i| density(&paths[i], &scene.assembly.occurrences()[i]))
        .collect::<Result<Vec<_>>>()?;
    subset.mass_properties_with_densities(&densities, relative_tolerance, max_evaluations_per_definition)
}

/// Conservative world-axis bounding box (millimetres) of all placements below
/// a product path. Untrimmed control nets can extend beyond the physical solid.
pub fn step_branch_bounds(text: &str, prefix: &[&str]) -> Result<[[f64; 3]; 2]> {
    if prefix.is_empty() { return Err(refuse("Expected a nonempty STEP product path")); }
    let (scene, paths) = import_step_product_paths(text)?;
    let indices = product_prefix_indices(&paths, prefix);
    if indices.is_empty() { return Err(refuse("No occurrence matches the STEP product path")); }
    let mut local = BTreeMap::new();
    let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for i in indices {
        let part = &scene.assembly.occurrences()[i];
        let cached = local.entry(part.definition).or_insert_with(||
            definition_control_bounds(&scene.assembly.definitions()[part.definition]));
        let [lo, hi] = placed_control_bounds(*cached, part)?;
        for axis in 0..3 {
            bounds[0][axis] = bounds[0][axis].min(lo[axis]);
            bounds[1][axis] = bounds[1][axis].max(hi[axis]);
        }
    }
    Ok(bounds)
}

/// Export all leaves below a product-name prefix as a flat shared assembly.
/// Matching sibling labels select all matching branches. Placements remain in
/// the source assembly coordinates and explicit occurrence RGB values survive.
pub fn export_step_product_subassembly(text: &str, prefix: &[&str]) -> Result<String> {
    let name = prefix.last().ok_or_else(|| refuse("Expected a nonempty STEP product path"))?;
    let (scene, paths) = import_step_product_paths(text)?;
    let indices = product_prefix_indices(&paths, prefix);
    let subset = scene.named_subset(&indices, name)?;
    let colours = import_step_occurrence_colours(text)?;
    let styles: Vec<_> = indices.iter().map(|&i| colours[i].map(|rgb|
        crate::StepOccurrenceColour { name: "", rgb })).collect();
    crate::export_named_styled_step_assembly(&subset, &[], &vec![None; indices.len()], &styles)
}

/// Replace matching leaf occurrences of one definition by a local-space solid
/// and export the complete scene. Retains explicit occurrence RGB, group
/// membership and world placements. Group frames are written at identity.
pub fn replace_step_product_at_path(text: &str, path: &[&str], model: Model, name: &str) -> Result<String> {
    edit_step_products(text, |scene, paths| {
        let selected: Vec<_> = paths.iter().enumerate().filter(|(_, p)| p.as_slice() == path)
            .map(|(i, _)| i).collect();
        scene.replace_named_variant(&selected, model, name.to_owned())?;
        Ok(())
    })
}

/// Apply one assembly-space rigid motion to every occurrence below a named
/// path. Preserves one level of group membership and explicit occurrence RGB.
pub fn move_step_product_branch(text: &str, prefix: &[&str], motion: [[f64; 4]; 4]) -> Result<String> {
    if prefix.is_empty() { return Err(refuse("Expected a nonempty STEP product path")); }
    edit_step_products(text, |scene, paths| {
        let indices = product_prefix_indices(paths, prefix);
        scene.assembly.move_occurrences(&indices, motion)
    })
}

fn product_prefix_indices(paths: &[Vec<String>], prefix: &[&str]) -> Vec<usize> {
    paths.iter().enumerate()
        .filter(|(_, path)| path.len() >= prefix.len() && path.iter().zip(prefix).all(|(a,b)| a == *b))
        .map(|(index, _)| index).collect()
}

fn edit_step_products(text: &str, edit: impl FnOnce(&mut NamedStepAssembly, &[Vec<String>]) -> Result<()>) -> Result<String> {
    let mut paths = Vec::new();
    let mut branches = Vec::new();
    let (assembly, labels) = read_shared_products(text, true, Some(&mut paths), Some(&mut branches))?;
    let (root, definition_names) = labels.ok_or_else(|| refuse("Missing assembly product names"))?;
    let mut scene = NamedStepAssembly { assembly, name: root, definition_names };
    edit(&mut scene, &paths)?;
    let mut group_indices = BTreeMap::new();
    let mut groups = Vec::new();
    let parents: Vec<_> = branches.iter().zip(&paths).map(|(branch, p)| branch.map(|id|
        *group_indices.entry(id).or_insert_with(|| {
            groups.push(p[1].as_str());
            groups.len() - 1
        }))).collect();
    let styles: Vec<_> = import_step_occurrence_colours(text)?.into_iter().map(|rgb|
        rgb.map(|rgb| crate::StepOccurrenceColour { name: "", rgb })).collect();
    crate::export_named_styled_step_assembly(&scene, &groups, &parents, &styles)
}

fn read_shared_products(text: &str, named: bool, paths: Option<&mut Vec<Vec<String>>>, branches: Option<&mut Vec<Option<usize>>>) -> Result<(StepSharedAssembly, Option<(String, Vec<String>)>)> {
    let entities = parse(validate_exchange_structure(text)?)?;
    let authored_identity = super::has_authored_identity(&entities);
    let route = DirectImportRoute {
        widened: false, shared: false,
        entities: &entities, capability: STEP_INTERCHANGE_V9_CAPABILITY,
        analytic_surfaces: true, ap242_composition: true, allow_degenerate: true,
        authored_identity,
    };
    let (placements, _, _, _, _) = inspect_direct_graph(&route)?;
    if placements.is_empty() {
        return Err(refuse("Selected placement graph contains no manifold B-rep occurrence"));
    }
    let mut labels = if named {
        let (_, shapes, _) = step_xde::product_graph(&entities)?;
        let mut products = BTreeMap::new();
        for entity in entities.values() {
            if let Value::Call(kind,args) = &entity.value
                && kind == "SHAPE_DEFINITION_REPRESENTATION" && args.len() == 2
                && let Some(&product) = shapes.get(&one_ref(&args[0], "product shape")?) {
                let rep = one_ref(&args[1], "product representation")?;
                if products.insert(rep, product).is_some_and(|prior| prior != product) {
                    return Err(refuse("Ambiguous representation product"));
                }
            }
        }
        let root = placements[0].path.first().copied().ok_or_else(|| refuse("Missing assembly root"))?;
        if placements.iter().any(|p| p.path.first() != Some(&root)) {
            return Err(refuse("Named assembly requires one selected root"));
        }
        Some((products, root, Vec::new()))
    } else { None };
    if let Some(branches) = branches {
        for item in &placements {
            branches.push(match item.path.len() {
                3 => None,
                5 => Some(item.path[1]),
                _ => return Err(refuse("Branch editing supports root parts and one level of groups")),
            });
        }
    }
    let representation_paths = paths.as_ref().map(|_| placements.iter()
        .map(|item| item.path.iter().step_by(2).copied().collect::<Vec<_>>()).collect::<Vec<_>>());
    let mut definition_indices = BTreeMap::new();
    let mut definitions = Vec::new();
    let mut trim_repairs = Vec::new();
    let mut occurrences = Vec::with_capacity(placements.len());
    let mut stage = Stage::new(STAGE, placements.len());
    for placement in placements {
        stage.step()?;
        let scale = length_scale(&entities, &placement.linked, false)?;
        let tolerance = coarse_uncertainty_mm(&entities, &placement.linked)?.unwrap_or(DEFAULT_STEP_TOLERANCE_MM);
        let angle = chart_units::angle(&entities, &placement.linked)?;
        let key = (placement.representation, placement.bodies, scale.to_bits(), tolerance.to_bits(), angle.to_bits());
        let definition = match definition_indices.get(&key) {
            Some(&index) => index,
            None => {
                let mut options = route.build_options(true);
                options.tolerance_mm = tolerance;
                let (mut model, identity, repairs) = build_direct_roots(
                    &entities, &key.1, scale, angle, options,
                )?;
                trim_repairs.extend(repairs);
                model.tolerance_mm = tolerance;
                let mut naming=restore_identity(&entities, &identity, &mut model)?;
                model.validate()?;
                crate::periodic_import::poles::repair(&mut model,&identity,&mut naming,&mut trim_repairs)?;
                let index = definitions.len();
                if let Some((_, _, representations)) = &mut labels {
                    representations.push(placement.representation);
                }
                definitions.push(model);
                definition_indices.insert(key, index);
                index
            }
        };
        occurrences.push(StepAssemblyOccurrence { definition, transform: placement.transform });
    }
    let names = if let Some((products, root, representations)) = labels {
        let name = |rep| -> Result<String> {
            let id = products.get(&rep).ok_or_else(|| refuse("Selected representation has no product"))?;
            let (kind, args) = call(&entities, *id)?;
            if kind != "PRODUCT" || args.len() < 2 { return Err(refuse("Malformed named product")); }
            step_xde::decode_step_string(string_value(&args[1], "product name")?)
        };
        if let (Some(paths), Some(representations)) = (paths, representation_paths) {
            for path in representations {
                paths.push(path.into_iter().map(name).collect::<Result<_>>()?);
            }
        }
        Some((name(root)?, representations.into_iter().map(name).collect::<Result<_>>()?))
    } else { None };
    Ok((StepSharedAssembly { definitions, occurrences, trim_repairs, attributes: vec![] }, names))
}
