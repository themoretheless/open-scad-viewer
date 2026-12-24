use super::*;

impl StepSharedAssembly {
    /// Build a shared assembly directly from authored local solids and placements.
    pub fn from_placed_solids(definitions: Vec<Model>, occurrences: Vec<StepAssemblyOccurrence>) -> Result<Self> {
        if occurrences.is_empty() || occurrences.len() > super::super::MAX_OCCURRENCES
            || definitions.is_empty() || definitions.len() > occurrences.len()
        {
            return Err(refuse("STEP assembly requires 1 to 1200 placed solids"));
        }
        let mut used = vec![false; definitions.len()];
        for occurrence in &occurrences {
            let slot = used.get_mut(occurrence.definition)
                .ok_or_else(|| refuse("STEP assembly definition index out of range"))?;
            if super::super::orthogonal_placement_scales(occurrence.transform).is_none() {
                return Err(refuse("STEP assembly requires finite nonsingular orthogonal placements"));
            }
            *slot = true;
        }
        if used.contains(&false) {
            return Err(refuse("STEP assembly contains an unplaced definition"));
        }
        for model in &definitions {
            if model.bodies.len() != 1 || model.shells.iter().any(|shell| !shell.closed) {
                return Err(refuse("STEP assembly requires one closed solid per definition"));
            }
            model.validate()?;
        }
        Ok(Self { definitions, occurrences, trim_repairs: Vec::new(), attributes: Vec::new() })
    }

    pub fn definitions(&self) -> &[Model] {
        &self.definitions
    }

    pub fn occurrences(&self) -> &[StepAssemblyOccurrence] {
        &self.occurrences
    }

    /// Compress selected face carriers once in the local definition. All its
    /// placements retain their transforms and refer to the same edited solid.
    /// Returns false on proof-budget exhaustion and leaves the assembly intact.
    pub fn compress_definition_faces(&mut self, definition: usize, faces: &[usize], max_work: u64) -> Result<bool> {
        let model = self.definitions.get_mut(definition)
            .ok_or_else(|| refuse("STEP assembly definition index out of range"))?;
        let Some(compressed) = model.compress_face_surfaces(faces, max_work)? else {
            return Ok(false);
        };
        *model = compressed;
        Ok(true)
    }

    /// Replace geometry for every occurrence of this definition.
    pub fn replace_definition(&mut self, index: usize, model: Model) -> Result<()> {
        let definition = self.definitions.get_mut(index)
            .ok_or_else(|| refuse("STEP assembly definition index out of range"))?;
        model.validate()?;
        *definition = model;
        Ok(())
    }

    /// Replace one occurrence using geometry in its local coordinates.
    /// A shared definition is split only when other occurrences still use it.
    pub fn replace_occurrence_geometry(&mut self, index: usize, model: Model) -> Result<()> {
        self.replace_variant(&[index], model).map(|_| ())
    }

    /// Give selected occurrences of one prototype a common local-space revision.
    /// Reuse the definition when all its occurrences are selected.
    pub fn replace_variant(&mut self, selection: &[usize], model: Model) -> Result<usize> {
        let first = selection.first().and_then(|&i| self.occurrences.get(i))
            .ok_or_else(|| refuse("STEP variant requires a valid occurrence selection"))?;
        let definition = first.definition;
        let mut seen = vec![false; self.occurrences.len()];
        for &index in selection {
            let occurrence = self.occurrences.get(index)
                .ok_or_else(|| refuse("STEP assembly occurrence index out of range"))?;
            if seen[index] || occurrence.definition != definition {
                return Err(refuse("STEP variant requires distinct occurrences of one definition"));
            }
            seen[index] = true;
        }
        if selection.len() == self.occurrences.iter().filter(|o| o.definition == definition).count() {
            self.replace_definition(definition, model)?;
            return Ok(definition);
        }
        model.validate()?;
        let variant = self.definitions.len();
        self.definitions.push(model);
        for &index in selection {
            self.occurrences[index].definition = variant;
        }
        Ok(variant)
    }

    /// Apply one assembly-space rigid motion to selected occurrences, atomically.
    /// Preserve existing scales and reflections and keep local definitions shared.
    pub fn move_occurrences(&mut self, selection: &[usize], motion: [[f64; 4]; 4]) -> Result<()> {
        let moved = self.transformed_selection(selection, motion)?;
        for (&index, occurrence) in selection.iter().zip(moved) {
            self.occurrences[index] = occurrence;
        }
        Ok(())
    }

    /// Place an additional linked copy of each selected occurrence in selection order.
    /// Return the contiguous indices of the new occurrences.
    pub fn copy_occurrences(&mut self, selection: &[usize], motion: [[f64; 4]; 4])
        -> Result<std::ops::Range<usize>> {
        let start = self.occurrences.len();
        if selection.len() > super::super::MAX_OCCURRENCES - start {
            return Err(refuse("STEP group copy exceeds the occurrence limit"));
        }
        let copies = self.transformed_selection(selection, motion)?;
        self.occurrences.extend(copies);
        Ok(start..self.occurrences.len())
    }

    fn transformed_selection(&self, selection: &[usize], motion: [[f64; 4]; 4])
        -> Result<Vec<StepAssemblyOccurrence>> {
        if selection.is_empty() || selection.len() > self.occurrences.len()
            || !super::super::is_proper_rigid_placement(motion) {
            return Err(refuse("STEP group move requires a nonempty selection and a finite rigid motion"));
        }
        let mut seen = vec![false; self.occurrences.len()];
        let mut updates = Vec::with_capacity(selection.len());
        for &index in selection {
            let occurrence = self.occurrences.get(index)
                .ok_or_else(|| refuse("STEP assembly occurrence index out of range"))?;
            if seen[index] { return Err(refuse("STEP group move contains a duplicate occurrence")); }
            seen[index] = true;
            let transform = mul(motion, occurrence.transform);
            if super::super::orthogonal_placement_scales(transform).is_none() {
                return Err(refuse("STEP group move produced an invalid placement"));
            }
            updates.push(StepAssemblyOccurrence { definition: occurrence.definition, transform });
        }
        Ok(updates)
    }

    /// Replace an occurrence's local-to-assembly rigid placement in millimetres.
    pub fn set_occurrence_placement(&mut self, index: usize, transform: [[f64; 4]; 4]) -> Result<()> {
        let occurrence = self.occurrences.get_mut(index)
            .ok_or_else(|| refuse("STEP assembly occurrence index out of range"))?;
        if !super::super::is_proper_rigid_placement(transform) {
            return Err(refuse("STEP assembly placement must be a finite proper rigid transform"));
        }
        occurrence.transform = transform;
        Ok(())
    }

    /// Set a local-to-assembly placement with perpendicular axes, including
    /// independent axis scales and reflection.
    pub fn set_occurrence_orthogonal_placement(
        &mut self,
        index: usize,
        transform: [[f64; 4]; 4],
    ) -> Result<()> {
        let occurrence = self.occurrences.get_mut(index)
            .ok_or_else(|| refuse("STEP assembly occurrence index out of range"))?;
        if super::super::orthogonal_placement_scales(transform).is_none() {
            return Err(refuse("STEP assembly placement must be finite, orthogonal and nonsingular"));
        }
        occurrence.transform = transform;
        Ok(())
    }

    /// Place an existing definition again. Returns the new occurrence index.
    pub fn add_occurrence(&mut self, definition: usize, transform: [[f64; 4]; 4]) -> Result<usize> {
        if definition >= self.definitions.len() {
            return Err(refuse("STEP assembly definition index out of range"));
        }
        self.check_new_placement(transform)?;
        Ok(self.push_occurrence(definition, transform))
    }

    /// Insert a closed solid in local coordinates and place its first occurrence.
    pub fn insert_solid(&mut self, model: Model, transform: [[f64; 4]; 4]) -> Result<usize> {
        self.check_new_placement(transform)?;
        if model.bodies.len() != 1 || model.shells.iter().any(|shell| !shell.closed) {
            return Err(refuse("STEP assembly insertion requires one closed solid"));
        }
        model.validate()?;
        let definition = self.definitions.len();
        self.definitions.push(model);
        Ok(self.push_occurrence(definition, transform))
    }

    /// Append a shared assembly under a rigid placement, flattening its hierarchy
    /// while retaining the definition sharing within the appended assembly.
    pub fn append_assembly(&mut self, source: Self, placement: [[f64; 4]; 4]) -> Result<()> {
        if self.occurrences.len() + source.occurrences.len() > super::super::MAX_OCCURRENCES {
            return Err(refuse("STEP assembly exceeds the limit of 1200 occurrences"));
        }
        if !super::super::is_proper_rigid_placement(placement) {
            return Err(refuse("STEP assembly placement must be a finite proper rigid transform"));
        }
        let offset = self.definitions.len();
        let occurrences = source.occurrences.into_iter().map(|occurrence| {
            let transform = mul(placement, occurrence.transform);
            if !super::super::is_proper_rigid_placement(transform) {
                return Err(refuse("STEP appended occurrences must have finite proper rigid placements"));
            }
            Ok(StepAssemblyOccurrence { definition: offset + occurrence.definition, transform })
        }).collect::<Result<Vec<_>>>()?;
        self.definitions.extend(source.definitions);
        self.occurrences.extend(occurrences);
        Ok(())
    }

    /// Coalesce identical indexed B-rep payloads, including the model tolerance.
    /// The first definition supplies the retained topology identities.
    pub fn deduplicate_definitions(&mut self) -> usize {
        let original_count = self.definitions.len();
        self.deduplicate_matching(|_, _| true);
        original_count - self.definitions.len()
    }

    pub(super) fn deduplicate_matching(&mut self, compatible: impl Fn(usize, usize) -> bool) -> Vec<usize> {
        let mut unique: Vec<Model> = Vec::with_capacity(self.definitions.len());
        let mut retained = Vec::new();
        let mut remap = Vec::with_capacity(self.definitions.len());
        for (original, model) in std::mem::take(&mut self.definitions).into_iter().enumerate() {
            let index = unique.iter().enumerate().position(|(i, candidate)|
                compatible(retained[i], original) && candidate.0 == model.0
            ).unwrap_or_else(|| {
                retained.push(original);
                unique.push(model);
                unique.len() - 1
            });
            remap.push(index);
        }
        for occurrence in &mut self.occurrences {
            occurrence.definition = remap[occurrence.definition];
        }
        self.definitions = unique;
        retained
    }

    /// Copy selected occurrences, in the requested order, with only the
    /// definitions they reference and with their assembly-space placements.
    pub fn extract_occurrences(&self, indices: &[usize]) -> Result<Self> {
        if indices.is_empty() || indices.len() > self.occurrences.len() {
            return Err(refuse("STEP assembly extraction requires a nonempty distinct selection"));
        }
        let mut seen = BTreeSet::new();
        let mut remap = BTreeMap::new();
        let mut definitions = Vec::new();
        let mut occurrences = Vec::with_capacity(indices.len());
        for &index in indices {
            let occurrence = self.occurrences.get(index)
                .ok_or_else(|| refuse("STEP assembly occurrence index out of range"))?;
            if !seen.insert(index) {
                return Err(refuse("STEP assembly extraction contains a duplicate occurrence"));
            }
            let definition = *remap.entry(occurrence.definition).or_insert_with(|| {
                let index = definitions.len();
                definitions.push(self.definitions[occurrence.definition].clone());
                index
            });
            occurrences.push(StepAssemblyOccurrence { definition, transform: occurrence.transform });
        }
        Ok(Self { definitions, occurrences, trim_repairs: Vec::new(), attributes: Vec::new() })
    }

    fn check_new_placement(&self, transform: [[f64; 4]; 4]) -> Result<()> {
        if self.occurrences.len() >= super::super::MAX_OCCURRENCES {
            return Err(refuse("STEP assembly exceeds the limit of 1200 occurrences"));
        }
        if !super::super::is_proper_rigid_placement(transform) {
            return Err(refuse("STEP assembly placement must be a finite proper rigid transform"));
        }
        Ok(())
    }

    fn push_occurrence(&mut self, definition: usize, transform: [[f64; 4]; 4]) -> usize {
        let index = self.occurrences.len();
        self.occurrences.push(StepAssemblyOccurrence { definition, transform });
        index
    }

    /// Remove one placement and discard its definition when it becomes unused.
    /// Indices after the removed occurrence or definition are compacted.
    pub fn remove_occurrence(&mut self, index: usize) -> Result<()> {
        let definition = self.occurrences.get(index)
            .ok_or_else(|| refuse("STEP assembly occurrence index out of range"))?
            .definition;
        if self.occurrences.len() == 1 {
            return Err(refuse("STEP assembly requires at least one occurrence"));
        }
        self.occurrences.remove(index);
        if !self.occurrences.iter().any(|occurrence| occurrence.definition == definition) {
            self.definitions.remove(definition);
            for occurrence in &mut self.occurrences {
                if occurrence.definition > definition {
                    occurrence.definition -= 1;
                }
            }
        }
        Ok(())
    }
}
