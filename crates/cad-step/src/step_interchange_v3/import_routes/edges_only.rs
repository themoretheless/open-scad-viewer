//! A file whose curves on the faces miss its edges is read again without those curves:
//! the space curves decide, and the trims are built from them.
use super::*;
use crate::step_part21::refs;

/// How many times the declared tolerance is tried.
pub(super) const WIDER: [f64; 6] = [1., 10., 1e2, 1e3, 1e4, 1e5];
/// The same for the file as it is written.
pub(super) const WIDEST: [f64; 4] = [1e2, 1e3, 1e4, 1e5];

/// A part keeps its shape at a tolerance of this share of its size.
const SHARE_OF_SIZE: f64 = 1e-3;

/// How often the declared tolerance may be taken: what a small part cannot bear is held to what
/// it can, nothing is tried twice, and nothing finer than `least_mm`, which is known to be missed.
pub(super) fn steps(entities: &BTreeMap<usize, Entity>, times: &[f64], least_mm: f64) -> Vec<f64> {
    let all: BTreeSet<usize> = entities.keys().copied().collect();
    let Ok(Some(declared)) = coarse_uncertainty_mm(entities, &all) else {
        // Without a declared tolerance there is nothing to widen.
        return vec![1.];
    };
    let mut most = units::widened_mm(1., f64::INFINITY);
    if let Some(size) = size_mm(entities, &all) {
        most = most.min(SHARE_OF_SIZE * size);
    }
    let mut steps: Vec<f64> = times
        .iter()
        .map(|&times| times.min(most / declared).max(1.))
        .collect();
    steps.dedup();
    let known = steps
        .iter()
        .position(|times| times * declared >= least_mm)
        .unwrap_or(steps.len() - 1);
    steps.split_off(known)
}

/// Diagonal of the box around all points of the file.
fn size_mm(entities: &BTreeMap<usize, Entity>, all: &BTreeSet<usize>) -> Option<f64> {
    let scale = length_scale(entities, all, true).ok()?;
    let mut range = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for &id in entities.keys() {
        if let Ok(point) = point3(entities, id, scale) {
            for (range, x) in range.iter_mut().zip(point) {
                *range = [range[0].min(x), range[1].max(x)];
            }
        }
    }
    let size = range
        .iter()
        .fold(0_f64, |sum, [low, high]| sum.hypot(high - low));
    (size.is_finite() && size > 0.).then_some(size)
}

/// The same file with every edge on its space curve; none when it has no curves on faces
/// and no edges that bound nothing.
pub(super) fn without_surface_curves(
    entities: &BTreeMap<usize, Entity>,
) -> Option<BTreeMap<usize, Entity>> {
    let mut bare = entities.clone();
    let mut left = Vec::new();
    for id in entities.keys() {
        let Ok(("EDGE_CURVE", [_, _, _, Value::Ref(on_faces), _])) = call(entities, *id) else {
            continue;
        };
        let Ok(("SURFACE_CURVE" | "SEAM_CURVE", [_, Value::Ref(curve), ..])) =
            call(entities, *on_faces)
        else {
            continue;
        };
        if let Some(Entity {
            value: Value::Call(_, args),
        }) = bare.get_mut(id)
        {
            args[3] = Value::Ref(*curve);
            left.push(*on_faces);
        }
    }
    if !drop_idle_edges(&mut bare) && left.is_empty() {
        return None;
    }
    // Entities that only those curves used go with them.
    let used = |value: &Value| {
        let mut found = Vec::new();
        refs(value, &mut found);
        found
    };
    let mut users: BTreeMap<usize, usize> = BTreeMap::new();
    for entity in bare.values() {
        for id in used(&entity.value) {
            *users.entry(id).or_default() += 1;
        }
    }
    while let Some(id) = left.pop() {
        if users.get(&id).is_some_and(|&count| count > 0) {
            continue;
        }
        let Some(entity) = bare.remove(&id) else {
            continue;
        };
        for id in used(&entity.value) {
            if let Some(count) = users.get_mut(&id) {
                *count -= 1;
            }
            left.push(id);
        }
    }
    Some(bare)
}

/// Loops without the edges that bound nothing: single points, as the tip of a cone, and on a
/// sphere the seam that runs to a pole and back. Only their curves on the face told where they
/// lie; without them the face itself does.
fn drop_idle_edges(entities: &mut BTreeMap<usize, Entity>) -> bool {
    let mut on_spheres = BTreeSet::new();
    for id in entities.keys() {
        let Ok(("ADVANCED_FACE", [_, Value::List(bounds), Value::Ref(surface), _])) =
            call(entities, *id)
        else {
            continue;
        };
        if !matches!(call(entities, *surface), Ok(("SPHERICAL_SURFACE", _))) {
            continue;
        }
        on_spheres.extend(bounds.iter().filter_map(|bound| {
            match call(entities, one_ref(bound, "bound").ok()?) {
                Ok((_, [_, Value::Ref(boundary), _])) => Some(*boundary),
                _ => None,
            }
        }));
    }
    let mut loops = Vec::new();
    for id in entities.keys() {
        let Ok(("EDGE_LOOP", [_, Value::List(edges)])) = call(entities, *id) else {
            continue;
        };
        let mut kept: Vec<Value> = edges
            .iter()
            .filter(|edge| !is_point(entities, edge))
            .cloned()
            .collect();
        while on_spheres.contains(id)
            && let Some(k) = there_and_back(entities, &kept)
        {
            if k + 1 == kept.len() {
                kept = kept[1..k].to_vec();
            } else {
                kept.drain(k..k + 2);
            }
        }
        if !kept.is_empty() && kept.len() < edges.len() {
            loops.push((*id, kept));
        }
    }
    let found = !loops.is_empty();
    for (id, kept) in loops {
        if let Some(Entity {
            value: Value::Call(_, args),
        }) = entities.get_mut(&id)
        {
            args[1] = Value::List(kept);
        }
    }
    found
}

/// The edge of an ORIENTED_EDGE and its direction there.
fn oriented<'a>(entities: &'a BTreeMap<usize, Entity>, id: &Value) -> Option<(usize, &'a Value)> {
    match call(entities, one_ref(id, "edge").ok()?).ok()? {
        ("ORIENTED_EDGE", [_, _, _, Value::Ref(edge), sense]) => Some((*edge, sense)),
        _ => None,
    }
}

/// Where a loop turns back along the edge that it came by.
fn there_and_back(entities: &BTreeMap<usize, Entity>, edges: &[Value]) -> Option<usize> {
    (0..edges.len()).filter(|_| edges.len() > 2).find(|&k| {
        let next = &edges[(k + 1) % edges.len()];
        matches!(
            (oriented(entities, &edges[k]), oriented(entities, next)),
            (Some((a, there)), Some((b, back))) if a == b && there != back
        )
    })
}

/// A closed edge on a spline whose control points are all one point.
fn is_point(entities: &BTreeMap<usize, Entity>, edge: &Value) -> bool {
    let Some((edge, _)) = oriented(entities, edge) else {
        return false;
    };
    let Ok(("EDGE_CURVE", [_, Value::Ref(start), Value::Ref(end), Value::Ref(curve), _])) =
        call(entities, edge)
    else {
        return false;
    };
    start == end
        && curve_v5(entities, *curve, 3, 1., true)
            .is_ok_and(|c| c.control_points.iter().all(|p| *p == c.control_points[0]))
}
