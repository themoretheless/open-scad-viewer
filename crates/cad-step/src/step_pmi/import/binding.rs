//! Restrict bindings to the explicitly identified representation items.
//! A representation may contain many unrelated faces, or be instanced.
use super::*;

pub(crate) type Faces = BTreeMap<usize, BTreeSet<TopoId>>;
type Adjacency = BTreeMap<usize, BTreeSet<usize>>;
const MAX_BINDINGS: usize = 1_000_000;
/// Related aspects past which they are not listed for each other.
const LARGE_PATTERN: usize = 256;

/// Every face, when the file has one product: a tolerance of the product is of all of them.
pub(super) fn lone_part(entities: &BTreeMap<usize, Entity>, faces: &Faces) -> Option<Vec<TopoId>> {
    let product = |e: &&Entity| {
        let Value::Call(name, args) = &e.value else {
            return false;
        };
        let definition = args.first().and_then(|v| one_ref(v, "shape").ok());
        name == "SHAPE_DEFINITION_REPRESENTATION"
            && definition.is_some_and(|id| {
                components(entities, id).is_ok_and(|parts| {
                    parts
                        .iter()
                        .any(|(ty, _)| *ty == "PRODUCT_DEFINITION_SHAPE")
                })
            })
    };
    let all: BTreeSet<_> = faces.values().flatten().copied().collect();
    (entities.values().filter(product).count() == 1 && !all.is_empty())
        .then(|| all.into_iter().collect())
}

#[derive(Default)]
struct Matches {
    faces: BTreeSet<TopoId>,
    incomplete: bool,
    scale: Option<f64>,
}

pub(super) struct Index {
    usages: BTreeMap<usize, Matches>,
    adjacent: Adjacency,
    /// The members of a composite aspect.
    members: Adjacency,
    /// Usages that are not read, only when a file is read item by item.
    pub(super) skipped: Vec<PmiDiagnostic>,
    remaining: usize,
}

/// What an aspect stands for.
pub(super) struct Targets {
    pub related: Vec<usize>,
    pub faces: Vec<TopoId>,
    pub unique: Option<TopoId>,
    /// Some named items are not faces of the body.
    pub incomplete: bool,
}

fn debit(left: &mut usize, n: usize) -> PmiResult<()> {
    *left = left.checked_sub(n).ok_or_else(|| {
        PmiError::new(
            PmiErrorKind::MalformedSemantic,
            None,
            "STEP PMI binding work limit exceeded",
        )
    })?;
    Ok(())
}

fn member_faces(
    entities: &BTreeMap<usize, Entity>,
    item: &Value,
    faces: &Faces,
    scope: Option<&BTreeSet<usize>>,
    remaining: &mut usize,
) -> PmiResult<Matches> {
    let mut result = Matches::default();
    let mut queue: Vec<_> = direct_refs(item).into_iter().collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = queue.pop() {
        debit(remaining, 1)?;
        if !seen.insert(id) {
            continue;
        }
        if let Some(ids) = faces.get(&id) {
            if scope.is_some_and(|s| !s.contains(&id)) {
                result.incomplete = true;
                continue;
            }
            debit(remaining, ids.len())?;
            result.faces.extend(ids);
            continue;
        }
        let Ok(parts) = components(entities, id) else {
            result.incomplete = true;
            continue;
        };
        let Some((_, args)) = parts.iter().find(|(t, a)| {
            matches!(
                *t,
                "SET_REPRESENTATION_ITEM"
                    | "LIST_REPRESENTATION_ITEM"
                    | "COMPOUND_REPRESENTATION_ITEM"
            ) && !a.is_empty()
        }) else {
            result.incomplete = true;
            continue;
        };
        if let Some(Value::List(items)) = args.last() {
            for value in items {
                let member = direct_refs(value);
                if member.is_empty() {
                    result.incomplete = true;
                }
                queue.extend(member);
            }
        } else {
            result.incomplete = true;
        }
    }
    result.incomplete |= result.faces.is_empty();
    Ok(result)
}

/// The representations of one shape in one frame: a bare one and the one that holds the solid.
fn same_shape(entities: &BTreeMap<usize, Entity>) -> Adjacency {
    let mut same = Adjacency::new();
    for entity in entities.values() {
        // A placed component is a complex entity with a transformation.
        if let Value::Call(name, args) = &entity.value
            && name == "SHAPE_REPRESENTATION_RELATIONSHIP"
            && let [_, _, Value::Ref(a), Value::Ref(b)] = args[..]
        {
            same.entry(a)
                .or_insert_with(|| BTreeSet::from([a]))
                .insert(b);
            same.entry(b)
                .or_insert_with(|| BTreeSet::from([b]))
                .insert(a);
        }
    }
    same
}

impl Index {
    pub(super) fn build(
        entities: &BTreeMap<usize, Entity>,
        aspects: &BTreeSet<usize>,
        relations: &[ShapeAspectRelationship],
        faces: &Faces,
        reading: Reading,
    ) -> PmiResult<Self> {
        let mut skipped = Vec::new();
        let mut keep = |e: PmiError| {
            if reading == Reading::Strict {
                return Err(e);
            }
            let (entity, message) = (e.entity, e.message);
            skipped.push(PmiDiagnostic {
                kind: PmiDiagnosticKind::Skipped,
                entity,
                message,
            });
            Ok(())
        };
        let mut adjacent = Adjacency::new();
        let mut members = Adjacency::new();
        for rel in relations {
            members.entry(rel.relating).or_default().insert(rel.related);
            adjacent
                .entry(rel.relating)
                .or_default()
                .insert(rel.related);
            adjacent
                .entry(rel.related)
                .or_default()
                .insert(rel.relating);
        }
        let mut usages = BTreeMap::<usize, Matches>::new();
        let mut remaining = MAX_BINDINGS;
        let mut scopes = BTreeMap::new();
        let mut same = same_shape(entities);
        for &id in entities.keys() {
            let parts = components(entities, id).map_err(parse_error)?;
            let Some((_, args)) = parts.iter().find(|(t, values)| {
                matches!(
                    *t,
                    "GEOMETRIC_ITEM_SPECIFIC_USAGE" | "ITEM_IDENTIFIED_REPRESENTATION_USAGE"
                ) && !values.is_empty()
            }) else {
                continue;
            };
            let [_, _, definition, representation, items] = *args else {
                keep(semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    id,
                    "STEP item usage must have five attributes",
                ))?;
                continue;
            };
            let mut owners = direct_refs(definition);
            owners.retain(|i| aspects.contains(i));
            // Early local files carried the aspects as the fourth list.
            if owners.is_empty() && matches!(representation, Value::List(_)) {
                owners = direct_refs(representation);
                owners.retain(|i| aspects.contains(i));
            }
            if owners.is_empty() {
                continue;
            }
            let scope = if let Value::Ref(rep) = representation {
                if let std::collections::btree_map::Entry::Vacant(e) = scopes.entry(*rep) {
                    let roots = same.entry(*rep).or_insert_with(|| BTreeSet::from([*rep]));
                    let roots: Vec<_> = roots.iter().copied().collect();
                    let linked =
                        crate::step_part21::reachable(entities, &roots).map_err(parse_error)?;
                    debit(&mut remaining, linked.len())?;
                    // A used representation may have a different context from
                    // the measure itself. This is informational only.
                    let scale = crate::step_interchange_v3::mesh_context(entities, &linked)
                        .ok()
                        .map(|r| r.0);
                    e.insert((linked, scale));
                }
                scopes.get(rep)
            } else if matches!(representation, Value::List(_)) {
                None
            } else {
                keep(semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    id,
                    "STEP identified item omits its used representation",
                ))?;
                continue;
            };
            let targets =
                member_faces(entities, items, faces, scope.map(|r| &r.0), &mut remaining)?;
            debit(
                &mut remaining,
                owners.len().saturating_mul(targets.faces.len() + 1),
            )?;
            for owner in owners {
                let slot = usages.entry(owner).or_default();
                slot.scale = scope.and_then(|r| r.1);
                slot.faces.extend(&targets.faces);
                slot.incomplete |= targets.incomplete;
            }
        }
        Ok(Self {
            adjacent,
            members,
            skipped,
            usages,
            remaining,
        })
    }

    pub(super) fn scale(&self, aspect: usize) -> Option<f64> {
        self.usages.get(&aspect)?.scale
    }

    /// The faces that each aspect or its members name, for a file that is read item by item.
    pub(super) fn groups(
        &mut self,
        aspects: &BTreeSet<usize>,
        areas: &[(usize, usize)],
    ) -> PmiResult<AspectFaces> {
        for &(target, area) in areas {
            self.members.entry(target).or_default().insert(area);
        }
        let mut groups = AspectFaces::new();
        for &aspect in aspects {
            let mut faces = BTreeSet::new();
            let mut seen = BTreeSet::new();
            let mut queue = vec![aspect];
            while let Some(id) = queue.pop() {
                debit(&mut self.remaining, 1)?;
                if !seen.insert(id) {
                    continue;
                }
                match self.usages.get(&id) {
                    Some(own) if !own.faces.is_empty() => {
                        debit(&mut self.remaining, own.faces.len())?;
                        faces.extend(&own.faces);
                    }
                    _ => queue.extend(self.members.get(&id).into_iter().flatten()),
                }
            }
            if !faces.is_empty() {
                groups.insert(aspect, faces.into_iter().collect());
            }
        }
        Ok(groups)
    }

    /// A direct target wins. Only inherit a target for an aspect with no
    /// direct usage, when the linked component identifies one face uniquely.
    ///
    /// A large pattern would list all its members for each of them: there an aspect of a file
    /// that is read item by item has its own faces and those of its members.
    pub(super) fn resolve(
        &mut self,
        aspect: usize,
        group: Option<&Vec<TopoId>>,
        reading: Reading,
    ) -> PmiResult<Targets> {
        let mut related = BTreeSet::new();
        let mut queue = vec![aspect];
        let mut targets = Matches::default();
        let direct = self.usages.contains_key(&aspect);
        while let Some(id) = queue.pop() {
            if !related.insert(id) {
                continue;
            }
            if (!direct || id == aspect)
                && let Some(entry) = self.usages.get(&id)
            {
                debit(&mut self.remaining, entry.faces.len())?;
                targets.faces.extend(&entry.faces);
                targets.incomplete |= entry.incomplete;
            }
            let next = self.adjacent.get(&id).map_or(0, BTreeSet::len);
            if reading == Reading::Lenient && related.len() + next > LARGE_PATTERN {
                let own = self.usages.get(&aspect);
                let incomplete = own.is_some_and(|own| own.incomplete);
                let faces = group.cloned().unwrap_or_default();
                return Ok(Targets {
                    related: Vec::new(),
                    unique: (faces.len() == 1 && !incomplete).then(|| faces[0]),
                    faces,
                    incomplete,
                });
            }
            if let Some(neighbors) = self.adjacent.get(&id) {
                debit(&mut self.remaining, neighbors.len())?;
                queue.extend(neighbors)
            }
        }
        related.remove(&aspect);
        let ids = targets.faces.into_iter().collect::<Vec<_>>();
        let unique = (ids.len() == 1 && !targets.incomplete).then(|| ids[0]);
        Ok(Targets {
            related: related.into_iter().collect(),
            faces: ids,
            unique,
            incomplete: targets.incomplete,
        })
    }
}
