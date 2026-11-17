//! Regularized empty semantics and conservative carrier separation for CSG.
use crate::{Model, TopologyIds};
use nurbs_core::{Error, Result};

fn require_solid(model: &Model) -> Result<()> {
    if model.is_empty() {
        return Ok(());
    }
    let mut owners = vec![0usize; model.shells.len()];
    for body in &model.bodies {
        for &shell in std::iter::once(&body.outer_shell).chain(&body.inner_shells) {
            owners[shell] += 1;
        }
    }
    if owners.iter().any(|&count| count != 1)
        || model.bodies.is_empty()
        || model.shells.iter().any(|shell| !shell.closed)
    {
        return Err(Error::new(
            "BREP_UNSUPPORTED_OPERATION",
            "Boolean operands require closed bodies with distinct owned shells",
        ));
    }
    Ok(())
}

// Positive rational weights put the complete surface in this control hull.
// Vertex bounds alone do not enclose curved carriers.
pub(crate) fn bounds(model: &Model) -> [[f64; 3]; 2] {
    let mut result = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for point in model
        .faces
        .iter()
        .flat_map(|f| f.surface.control_points.iter().flatten())
    {
        for axis in 0..3 {
            result[0][axis] = result[0][axis].min(point[axis]);
            result[1][axis] = result[1][axis].max(point[axis]);
        }
    }
    result
}

/// Split the operands into independent Boolean problems. Include same-side
/// hull contacts so nested or touching bodies stay in the same problem.
pub(crate) fn independent_boolean_groups(a: &Model, b: &Model) -> Result<Vec<[Model; 2]>> {
    let count = a.bodies.len() + b.bodies.len();
    if !(3..=32).contains(&count) {
        return Ok(Vec::new());
    }
    let mut parts = Vec::with_capacity(count);
    for (side, model) in [a, b].into_iter().enumerate() {
        for body in &model.bodies {
            let isolated = crate::solid_audit::isolated_body(model, body)?;
            parts.push((side, bounds(&isolated), isolated));
        }
    }
    let touches = |[[amin, amax], [bmin, bmax]]: [[[f64; 3]; 2]; 2]| {
        (0..3).all(|axis| amin[axis] <= bmax[axis] && bmin[axis] <= amax[axis])
    };
    let mut labels = vec![None; count];
    let mut group_count = 0;
    for seed in 0..count {
        if labels[seed].is_some() {
            continue;
        }
        labels[seed] = Some(group_count);
        let mut queue = vec![seed];
        while let Some(current) = queue.pop() {
            for (index, label) in labels.iter_mut().enumerate() {
                if label.is_none()
                    && touches([parts[current].1, parts[index].1])
                    && !control_hulls_separated([&parts[current].2, &parts[index].2])
                {
                    *label = Some(group_count);
                    queue.push(index);
                }
            }
        }
        group_count += 1;
    }
    if group_count == 1 {
        return Ok(Vec::new());
    }
    let empty = [Model::empty(a.tolerance_mm)?, Model::empty(b.tolerance_mm)?];
    let mut groups = vec![empty; group_count];
    for ((side, _, part), label) in parts.into_iter().zip(labels) {
        let entry = &mut groups[label.unwrap()][side];
        *entry = if entry.is_empty() {
            part
        } else {
            concatenate_bodies(entry, &part)?
        };
    }
    Ok(groups)
}

pub(crate) fn control_hulls_separated(models: [&Model; 2]) -> bool {
    use cad_predicates::Sign::{Negative, Positive, Zero};
    let poles = models.map(|model| {
        model
            .faces
            .iter()
            .flat_map(|face| face.surface.control_points.iter().flatten())
            .map(Vec::as_slice)
            .collect::<Vec<_>>()
    });
    if poles.iter().any(|p| p.len() > 4096) {
        return false;
    }
    // Positive rational weights confine each face to its control hull.
    // Three authored poles propose a plane. Exact signs must put the two
    // complete hulls on opposite sides, with one strictly separated.
    models.iter().enumerate().any(|(side, model)| {
        model.faces.iter().take(32).any(|face| {
            let rows = &face.surface.control_points;
            let first = &rows[0];
            let anchors = [
                &first[0][..],
                &first[first.len() - 1][..],
                &rows[rows.len() - 1][0][..],
            ];
            let sign = |point: &[f64]| {
                crate::shared_boundary::orient(&[anchors[0], anchors[1], anchors[2], point], None)
            };
            [Positive, Negative].into_iter().any(|direction| {
                let opposite = if direction == Positive {
                    Negative
                } else {
                    Positive
                };
                poles[1 - side].iter().all(|p| sign(p) == Some(opposite))
                    && poles[side]
                        .iter()
                        .all(|p| sign(p).is_some_and(|s| s == Zero || s == direction))
            })
        })
    })
}


/// Closed interval endpoint contact is regularized: identical cross-sections
/// meeting on a cap form one prism. Separated intervals retain distinct bodies.
pub(crate) fn merge_intervals(mut intervals: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    intervals.retain(|i| i[0] < i[1]);
    intervals.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut merged = Vec::<[f64; 2]>::new();
    for interval in intervals {
        if let Some(last) = merged.last_mut() {
            if interval[0] <= last[1] {
                last[1] = last[1].max(interval[1]);
                continue;
            }
        }
        merged.push(interval);
    }
    merged
}

/// Shared "extrude → merge disjoint slabs" loop for the prismatic Boolean
/// cells: each merged interval is extruded through `construct`, then joined
/// to the accumulated result through `join`. Merged intervals are disjoint,
/// but a non-strict axial gap still refuses with `gap_error` instead of
/// concatenating touching topology.
pub(crate) fn extrude_merged_intervals(
    loops: &[Vec<nurbs_core::curve::Curve>],
    intervals: Vec<[f64; 2]>,
    tolerance: f64,
    construct: impl Fn(&[Vec<nurbs_core::curve::Curve>], f64, f64) -> Result<Model>,
    join: impl Fn(&Model, &Model) -> Result<Model>,
    gap_error: (&'static str, &'static str),
) -> Result<Model> {
    let mut result: Option<Model> = None;
    let mut previous_high = f64::NEG_INFINITY;
    for [low, high] in merge_intervals(intervals) {
        let part = construct(loops, low, high)?;
        result = Some(if let Some(existing) = result {
            if !(previous_high < low) {
                return Err(Error::new(gap_error.0, gap_error.1));
            }
            join(&existing, &part)?
        } else {
            part
        });
        previous_high = high;
    }
    result.map_or_else(|| Model::empty(tolerance), Ok)
}

/// Concatenate independently owned topology after proving spatial separation.
/// No coordinate weld, surface fitting or mesh reconstruction is involved.
pub(crate) fn separated_union(a: &Model, b: &Model) -> Result<Model> {
    concatenate_bodies(a,b)
}
/// Topology-only concatenation. The caller must separately prove disjoint
/// material interiors and any permitted boundary contacts; this grants no
/// global embedding or spatial-separation certificate.
pub(crate) fn concatenate_bodies(a:&Model,b:&Model)->Result<Model> {
    let mut result = a.clone();
    result.tolerance_mm = a.tolerance_mm.max(b.tolerance_mm);
    let (v, e, l, f, s) = (
        a.vertices.len(),
        a.edges.len(),
        a.loops.len(),
        a.faces.len(),
        a.shells.len(),
    );
    result.vertices.extend(b.vertices.iter().cloned());
    result.edges.extend(b.edges.iter().cloned().map(|mut edge| {
        edge.vertices.iter_mut().for_each(|id| *id += v);
        edge
    }));
    result.loops.extend(b.loops.iter().cloned().map(|mut wire| {
        wire.coedges.iter_mut().for_each(|use_| use_.edge += e);
        wire
    }));
    result.faces.extend(b.faces.iter().cloned().map(|mut face| {
        face.outer += l;
        face.holes.iter_mut().for_each(|id| *id += l);
        face
    }));
    result
        .shells
        .extend(b.shells.iter().cloned().map(|mut shell| {
            shell.faces.iter_mut().for_each(|use_| use_.face += f);
            shell
        }));
    result
        .bodies
        .extend(b.bodies.iter().cloned().map(|mut body| {
            body.outer_shell += s;
            body.inner_shells.iter_mut().for_each(|id| *id += s);
            body
        }));
    result.1 = TopologyIds::default();
    result.rebuild_topology_ids();
    result.inherit_topology_ids(&[a, b]);
    result.validate()?;
    Ok(result)
}

pub(crate) fn simplify(a: &Model, b: &Model, operation: &str) -> Result<Option<Model>> {
    require_solid(a)?;
    require_solid(b)?;
    let empty = || Model::empty(a.tolerance_mm.max(b.tolerance_mm));
    if a.is_empty() || b.is_empty() {
        return Ok(Some(match operation {
            "intersection" => empty()?,
            "difference" => {
                if a.is_empty() {
                    empty()?
                } else {
                    a.clone()
                }
            }
            _ => {
                if a.is_empty() {
                    b.clone()
                } else {
                    a.clone()
                }
            }
        }));
    }
    if a.0 == b.0 {
        return Ok(Some(match operation {
            "difference" | "xor" => empty()?,
            _ => a.clone(),
        }));
    }
    let [amin, amax] = bounds(a);
    let [bmin, bmax] = bounds(b);
    let separated = (0..3).any(|axis| amax[axis] < bmin[axis] || bmax[axis] < amin[axis]);
    let no_interior_overlap =
        (0..3).any(|axis| amax[axis] <= bmin[axis] || bmax[axis] <= amin[axis]);
    if operation == "intersection" && no_interior_overlap {
        return Ok(Some(empty()?));
    }
    if separated
        || control_hulls_separated([a, b])
        || crate::closed_solid::separated_by_cavity(a, b)
        || crate::closed_solid::separated_by_cavity(b, a)
    {
        return Ok(Some(match operation {
            "difference" => a.clone(),
            "intersection" => empty()?,
            _ => separated_union(a, b)?,
        }));
    }
    if let Some(result) = contained_boolean(a, b, operation)? {
        return Ok(Some(result));
    }
    if let Some(contained) = contained_boolean(b, a, if operation == "difference" { "intersection" } else { operation })? {
        return Ok(Some(if operation == "difference" { empty()? } else { contained }));
    }
    if let Some(result) = mixed_containment_boolean(a, b, operation, false)? {
        return Ok(Some(result));
    }
    mixed_containment_boolean(b, a, operation, true)
}

fn mixed_containment_boolean(
    container: &Model, tool: &Model, operation: &str, reversed: bool,
) -> Result<Option<Model>> {
    if tool.bodies.len() < 2 {
        return Ok(None);
    }
    let policy = crate::closed_solid::enclosed_boolean_policy();
    let Ok(admission) = crate::closed_solid::qualify(tool.clone(), policy) else {
        return Ok(None);
    };
    let Some(parents) = admission.solid()
        .and_then(|solid| solid.geometry().nesting.as_ref())
        .and_then(|nesting| nesting.parents.as_ref())
    else {
        return Ok(None);
    };
    let mut labels = vec![None; tool.shells.len()];
    let mut partitions = [None, None];
    for body in &tool.bodies {
        let mut root = body.outer_shell;
        while let Some(parent) = parents[root] {
            root = parent;
        }
        let inside = match labels[root] {
            Some(inside) => inside,
            None => {
                let enclosing = crate::solid_audit::isolated_outward_shell(tool, root, false)?;
                let classified = crate::closed_solid::classify_enclosed_operand(container, &enclosing)
                    .or_else(|| control_hulls_separated([container, &enclosing]).then_some(false));
                let Some(inside) = classified else {
                    return Ok(None);
                };
                labels[root] = Some(inside);
                inside
            }
        };
        let component = crate::solid_audit::isolated_body(tool, body)?;
        let group = &mut partitions[usize::from(inside)];
        *group = Some(match group.take() {
            Some(previous) => concatenate_bodies(&previous, &component)?,
            None => component,
        });
    }
    let [Some(outside), Some(inside)] = partitions else {
        return Ok(None);
    };
    let mut result = match operation {
        "intersection" => inside,
        "union" => concatenate_bodies(container, &outside)?,
        "difference" if reversed => outside,
        "difference" | "xor" => {
            let Some(retained) = contained_boolean(container, &inside, "difference")? else {
                return Ok(None);
            };
            if operation == "xor" {
                concatenate_bodies(&retained, &outside)?
            } else {
                retained
            }
        }
        _ => unreachable!("the public entry point checks the Boolean operation"),
    };
    result.tolerance_mm = container.tolerance_mm.max(tool.tolerance_mm);
    result.inherit_topology_ids(&[container, tool]);
    result.validate()?;
    Ok(Some(result))
}

fn contained_boolean(container: &Model, insert: &Model, operation: &str) -> Result<Option<Model>> {
    let policy = crate::closed_solid::enclosed_boolean_policy();
    let mut parents = vec![None; insert.shells.len()];
    if insert.bodies.len() > 1 {
        let Ok(admission) = crate::closed_solid::qualify(insert.clone(), policy) else {
            return Ok(None);
        };
        let Some(source_parents) = admission.solid()
            .and_then(|solid| solid.geometry().nesting.as_ref())
            .and_then(|nesting| nesting.parents.as_ref())
        else {
            return Ok(None);
        };
        parents.clone_from(source_parents);
    }

    let mut root_owner = vec![0; insert.shells.len()];
    if container.bodies.len() == 1
        && crate::closed_solid::classify_enclosed_operand(container, insert) == Some(true)
    {
        // One box already proves the location of every root.
    } else {
        if container.bodies.len() > 1 && !crate::closed_solid::qualify(container.clone(), policy)
            .is_ok_and(|admission| admission.solid().is_some())
        {
            return Ok(None);
        }
        let targets = container.bodies.iter()
            .map(|body| crate::solid_audit::isolated_body(container, body))
            .collect::<Result<Vec<_>>>()?;
        for body in insert.bodies.iter().filter(|body| parents[body.outer_shell].is_none()) {
            let root = crate::solid_audit::isolated_body(insert, body)?;
            let Some(owner) = targets.iter().position(|target| {
                crate::closed_solid::classify_enclosed_operand(target, &root) == Some(true)
            }) else {
                return Ok(None);
            };
            root_owner[body.outer_shell] = owner;
        }
    }

    Ok(Some(match operation {
        "intersection" => insert.clone(),
        "union" => container.clone(),
        _ => {
            let mut result = concatenate_bodies(container, insert)?;
            let removed = result.bodies.split_off(container.bodies.len());
            let base = container.shells.len();
            for shell in &mut result.shells[base..] {
                for usage in &mut shell.faces {
                    usage.reversed = !usage.reversed;
                }
            }
            // A void in the removed tool is an island of retained material.
            let mut island_owner = vec![0; insert.shells.len()];
            for shell in removed.iter().flat_map(|body| body.inner_shells.iter().copied()) {
                island_owner[shell - base] = result.bodies.len();
                result.bodies.push(crate::Body { outer_shell: shell, inner_shells: Vec::new() });
            }
            for body in removed {
                let local_shell = body.outer_shell - base;
                let owner = parents[local_shell].map_or(root_owner[local_shell], |parent| island_owner[parent]);
                result.bodies[owner].inner_shells.push(body.outer_shell);
            }
            result.rebuild_topology_ids();
            result.inherit_topology_ids(&[container, insert]);
            result.validate()?;
            if !crate::closed_solid::qualify(
                result.clone(), policy,
            ).is_ok_and(|proof| proof.solid().is_some()) {
                return Ok(None);
            }
            result
        }
    }))
}
