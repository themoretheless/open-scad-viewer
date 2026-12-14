//! Read annotation paths without walking into the associated solid's own
//! geometry. Resolve units from the picture, independently of the model.
use super::*;

fn spend(budget: &mut usize, n: usize, id: usize) -> PmiResult<()> {
    *budget = budget.checked_sub(n).ok_or_else(|| {
        semantic_error(
            PmiErrorKind::InvalidPresentation,
            id,
            "STEP presentation work limit",
        )
    })?;
    Ok(())
}

fn presentation_roots(entities: &BTreeMap<usize, Entity>) -> BTreeSet<usize> {
    entities
        .iter()
        .filter_map(|(&id, entity)| {
            let mut names = Vec::new();
            match &entity.value {
                Value::Call(name, _) => names.push(name.as_str()),
                Value::List(parts) => names.extend(parts.iter().filter_map(|part| match part {
                    Value::Call(name, _) => Some(name.as_str()),
                    _ => None,
                })),
                _ => {}
            }
            names
                .into_iter()
                .any(|name| {
                    name.contains("ANNOTATION")
                        || name == "DRAUGHTING_CALLOUT"
                        || name == "TESSELLATED_PRESENTATION_ITEM"
                })
                .then_some(id)
        })
        .collect()
}

fn points(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    args: &[Value],
    scale: f64,
    budget: &mut usize,
) -> PmiResult<Vec<[f64; 3]>> {
    let points = args.get(1).ok_or_else(|| {
        semantic_error(
            PmiErrorKind::MalformedPart21,
            id,
            "POLYLINE is missing points",
        )
    })?;
    let mut line_points = Vec::new();
    for point in list(points, "POLYLINE points")
        .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?
    {
        let point_id = one_ref(point, "POLYLINE point")
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?;
        let (ty, args) = call(entities, point_id)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?;
        if ty != "CARTESIAN_POINT" || args.len() != 2 {
            return Err(semantic_error(
                PmiErrorKind::MalformedPart21,
                point_id,
                "POLYLINE point is not CARTESIAN_POINT",
            ));
        }
        let coordinates = list(&args[1], "CARTESIAN_POINT coordinates")
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, point_id, e.message))?;
        if coordinates.len() != 3 {
            return Err(semantic_error(
                PmiErrorKind::MalformedPart21,
                point_id,
                "PMI presentation requires 3D points",
            ));
        }
        let mut xyz = [0.0; 3];
        for (axis, coordinate) in coordinates.iter().enumerate() {
            xyz[axis] = number(coordinate, "presentation coordinate")
                .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, point_id, e.message))?;
        }
        spend(budget, 1, point_id)?;
        line_points.push(xyz.map(|x| x * scale));
    }

    Ok(line_points)
}

#[derive(Default)]
struct Owners {
    targets: BTreeSet<usize>,
    scale: Option<f64>,
}
impl Owners {
    fn add(&mut self, id: usize, other: &Owners, budget: &mut usize) -> PmiResult<()> {
        spend(budget, other.targets.len(), id)?;
        self.targets.extend(&other.targets);
        if let Some(scale) = other.scale
            && self.scale.replace(scale).is_some_and(|prev| prev != scale)
        {
            return Err(semantic_error(
                PmiErrorKind::InvalidPresentation,
                id,
                "STEP annotation has conflicting length units",
            ));
        }
        Ok(())
    }
}

fn owners(
    entities: &BTreeMap<usize, Entity>,
    budget: &mut usize,
) -> PmiResult<BTreeMap<usize, Owners>> {
    let mut owners = BTreeMap::<usize, Owners>::new();
    let mut scales = BTreeMap::new();
    for (&id, e) in entities {
        let Value::Call(t, a) = &e.value else {
            continue;
        };
        match (t.as_str(), a.as_slice()) {
            (
                "DRAUGHTING_MODEL" | "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION",
                [_, items, Value::Ref(ctx)],
            ) => {
                let scale = if let Some(&s) = scales.get(ctx) {
                    s
                } else {
                    let linked =
                        crate::step_part21::reachable(entities, &[*ctx]).map_err(parse_error)?;
                    spend(budget, linked.len(), id)?;
                    let s = crate::step_interchange_v3::mesh_context(entities, &linked)
                        .map_err(parse_error)?
                        .0;
                    scales.insert(*ctx, s);
                    s
                };
                for root in direct_refs(items) {
                    owners.entry(root).or_default().add(
                        root,
                        &Owners {
                            scale: Some(scale),
                            ..Owners::default()
                        },
                        budget,
                    )?;
                }
            }
            (
                "DRAUGHTING_MODEL_ITEM_ASSOCIATION"
                | "DRAUGHTING_MODEL_ITEM_ASSOCIATION_WITH_PLACEHOLDER",
                [_, _, Value::Ref(target), _, items, ..],
            ) => {
                let semantic = components(entities, *target)
                    .map_err(parse_error)?
                    .iter()
                    .any(|(ty, _)| {
                        GeometricToleranceKind::from_step(ty).is_some()
                            || matches!(*ty, "DATUM" | "DATUM_FEATURE")
                    });
                if semantic {
                    for item in direct_refs(items) {
                        owners.entry(item).or_default().targets.insert(*target);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(owners)
}

pub(super) fn imported_presentation(
    entities: &BTreeMap<usize, Entity>,
) -> PmiResult<(Vec<PmiPolyline>, BTreeSet<usize>)> {
    let roots = presentation_roots(entities);
    if roots.is_empty() {
        return Ok((Vec::new(), roots));
    }
    let mut budget = 500_000;
    let attrs = owners(entities, &mut budget)?;
    let mut paths = BTreeMap::<usize, Owners>::new();
    for &root in &roots {
        let mut owners = Owners::default();
        if let Some(value) = attrs.get(&root) {
            owners.add(root, value, &mut budget)?;
        }
        for target in direct_refs(&entities[&root].value) {
            if components(entities, target).is_ok_and(|parts| {
                parts.iter().any(|(ty, _)| {
                    GeometricToleranceKind::from_step(ty).is_some()
                        || matches!(*ty, "DATUM" | "DATUM_FEATURE")
                })
            }) {
                owners.targets.insert(target);
            }
        }
        let mut queue = vec![(root, 0usize)];
        let mut seen = BTreeSet::new();
        while let Some((id, depth)) = queue.pop() {
            spend(&mut budget, 1, id)?;
            if depth > MAX_PMI_DEPTH {
                return Err(semantic_error(
                    PmiErrorKind::InvalidPresentation,
                    id,
                    "STEP annotation exceeds 64 levels",
                ));
            }
            if !seen.insert(id) {
                continue;
            }
            let parts = components(entities, id).map_err(parse_error)?;
            if parts.iter().any(|(t, _)| *t == "POLYLINE") {
                let path = paths.entry(id).or_default();
                path.add(id, &owners, &mut budget)?;
                if let Some(value) = attrs.get(&id) {
                    path.add(id, value, &mut budget)?;
                }
            } else if roots.contains(&id)
                || parts.iter().any(|(t, _)| {
                    matches!(
                        *t,
                        "GEOMETRIC_CURVE_SET"
                            | "GEOMETRIC_SET"
                            | "COMPOSITE_CURVE"
                            | "COMPOSITE_CURVE_SEGMENT"
                            | "STYLED_ITEM"
                    )
                })
            {
                let children = direct_refs(&entities[&id].value);
                spend(&mut budget, children.len(), id)?;
                queue.extend(children.into_iter().map(|child| (child, depth + 1)));
            }
        }
    }
    let mut out = Vec::with_capacity(paths.len());
    let mut remaining_points = 100_000;
    for (id, owners) in paths {
        let (_, args) = call(entities, id).map_err(parse_error)?;
        let points = points(
            entities,
            id,
            args,
            owners.scale.unwrap_or(1.),
            &mut remaining_points,
        )?;
        out.push(PmiPolyline {
            source_entity: id,
            semantic_entity: if owners.targets.len() == 1 {
                owners.targets.first().copied()
            } else {
                None
            },
            role: PmiPolylineRole::Imported,
            points,
        });
    }
    Ok((out, roots))
}
