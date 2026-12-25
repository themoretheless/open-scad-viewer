//! ISO 10303-42 §§6.4.56, 60–64 and 69–71. Triangles index the local
//! point/normal table. Only then does pnindex select a coordinate. A
//! shared coordinate can legitimately carry distinct corner normals.
use super::*;

pub(super) fn surface_set(ty: &str) -> bool {
    matches!(
        ty,
        "TRIANGULATED_SURFACE_SET" | "COMPLEX_TRIANGULATED_SURFACE_SET"
    )
}
fn positive(v: &Value, limit: usize, field: &str) -> Result<usize> {
    let i = usize_value(v, field)?;
    if i == 0 || i > limit {
        return Err(refuse(format!("{field} {i} outside 1..{limit}")));
    }
    Ok(i - 1)
}
fn triple(v: &Value, role: &str) -> Result<[f64; 3]> {
    let x = values(v, role)?;
    let [a, b, c] = x.as_slice() else {
        return Err(refuse(format!("Expected three {role} components")));
    };
    if x.iter().any(|v| !v.is_finite()) {
        return Err(refuse(format!("Nonfinite {role}")));
    }
    Ok([*a, *b, *c])
}

fn coordinates(entities: &BTreeMap<usize, Entity>, id: usize) -> Result<Vec<[f64; 3]>> {
    let (ty, args) = call(entities, id)?;
    if ty != "COORDINATES_LIST" || !matches!(args.len(), 2 | 3) {
        return Err(refuse("Expected a STEP COORDINATES_LIST"));
    }
    // The early replica writer omitted npoints. Preserve those documents.
    let points = list(&args[args.len() - 1], "COORDINATES_LIST points")?;
    if points.is_empty()
        || points.len() > MAX_POINTS
        || (args.len() == 3 && usize_value(&args[1], "npoints")? != points.len())
    {
        return Err(refuse(format!("Invalid COORDINATES_LIST #{id} count")));
    }
    points.iter().map(|v| triple(v, "position")).collect()
}

enum Order {
    Single,
    Strip,
    Fan,
}
fn append(rows: &Value, order: Order, pnmax: usize, out: &mut Vec<[u32; 3]>) -> Result<()> {
    for row in list(rows, "STEP triangles")? {
        let indices = list(row, "STEP triangle indices")?;
        if indices.len() < 3
            || (matches!(order, Order::Single) && indices.len() != 3)
            || indices.len() - 2 > MAX_TRIANGLES.saturating_sub(out.len())
        {
            return Err(refuse("Invalid or excessive STEP triangle index list"));
        }
        let idx = |v| positive(v, pnmax, "triangle index").map(|i| i as u32);
        let first = idx(&indices[0])?;
        let (mut prev, mut last) = (first, idx(&indices[1])?);
        for (i, value) in indices[2..].iter().enumerate() {
            let next = idx(value)?;
            let tri = match order {
                Order::Fan => [first, last, next],
                Order::Strip if i % 2 == 1 => [last, prev, next],
                _ => [prev, last, next],
            };
            // A strip repeats an index to turn or to go on elsewhere; no surface is lost.
            if tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0] {
                out.push(tri);
            }
            (prev, last) = (last, next);
        }
    }
    Ok(())
}

pub(super) fn optional_link(
    entities: &BTreeMap<usize, Entity>,
    value: &Value,
    kinds: &[&str],
) -> Result<Option<usize>> {
    if matches!(value, Value::Omitted) {
        return Ok(None);
    }
    let id = one_ref(value, "STEP tessellation link")?;
    let components = crate::step_part21::components(entities, id)?;
    if !components.iter().any(|(ty, _)| kinds.contains(ty)) {
        return Err(refuse(format!(
            "Wrong type for STEP tessellation link #{id}"
        )));
    }
    Ok(Some(id))
}

const MAX_POINTS: usize = 1_200_000;
const MAX_TRIANGLES: usize = 400_000;
#[derive(Default)]
pub(super) struct Budget {
    points: usize,
    triangles: usize,
}
impl Budget {
    pub fn add(&mut self, p: usize, n: usize) -> Result<()> {
        self.points = self.points.saturating_add(p);
        self.triangles = self.triangles.saturating_add(n);
        if self.points > MAX_POINTS || self.triangles > MAX_TRIANGLES {
            return Err(refuse(
                "Expanded STEP tessellation exceeds the document budget",
            ));
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct Reader {
    lists: BTreeMap<usize, Vec<[f64; 3]>>,
    budget: Budget,
}

const FACE_TARGETS: &[&str] = &[
    "ADVANCED_FACE",
    "FACE_SURFACE",
    "FACE",
    "PLANE",
    "CONICAL_SURFACE",
    "CYLINDRICAL_SURFACE",
    "SPHERICAL_SURFACE",
    "TOROIDAL_SURFACE",
    "CURVE_BOUNDED_SURFACE",
    "RECTANGULAR_TRIMMED_SURFACE",
    "B_SPLINE_SURFACE",
    "B_SPLINE_SURFACE_WITH_KNOTS",
    "BEZIER_SURFACE",
    "SURFACE_OF_LINEAR_EXTRUSION",
    "SURFACE_OF_REVOLUTION",
    "OFFSET_SURFACE",
];

impl Reader {
    pub fn face(
        &mut self,
        entities: &BTreeMap<usize, Entity>,
        id: usize,
        ty: &str,
        args: &[Value],
    ) -> Result<StepTessellatedFace> {
        let set = surface_set(ty);
        let complex = ty.starts_with("COMPLEX_");
        let legacy = matches!(ty, "TRIANGULATED_FACE" | "TESSELLATED_FACE") && args.len() == 3;
        let map_index = if set { 4 } else { 5 };
        if !legacy
            && (args.len() != map_index + 2 + usize::from(complex) || ty == "TESSELLATED_FACE")
        {
            return Err(refuse(format!("Malformed {ty} #{id}")));
        }
        let coordinates_id = one_ref(&args[1], "STEP tessellation coordinates")?;
        if let std::collections::btree_map::Entry::Vacant(e) = self.lists.entry(coordinates_id) {
            e.insert(coordinates(entities, coordinates_id)?);
        }
        let coords = &self.lists[&coordinates_id];
        let mut triangles = Vec::new();
        if legacy {
            append(&args[2], Order::Single, coords.len(), &mut triangles)?;
            self.budget.add(coords.len(), triangles.len())?;
            return Ok(StepTessellatedFace {
                entity_id: id,
                name: label(args)?,
                coordinates_entity_id: coordinates_id,
                positions: coords.clone(),
                normals: vec![],
                geometric_link: None,
                triangles,
            });
        }
        let pnmax = usize_value(&args[2], "STEP pnmax")?;
        let normals = list(&args[3], "STEP normals")?;
        let pnindex = list(&args[map_index], "STEP pnindex")?;
        if pnmax == 0
            || pnmax > MAX_POINTS
            || !(normals.len() <= 1 || normals.len() == pnmax)
            || (if pnindex.is_empty() {
                coords.len() != pnmax
            } else {
                pnindex.len() != pnmax
            })
        {
            return Err(refuse(format!(
                "Inconsistent pnmax, normals or pnindex on #{id}"
            )));
        }
        let geometric_link = if set {
            None
        } else {
            optional_link(entities, &args[4], FACE_TARGETS)?
        };
        let normals = normals
            .iter()
            .map(|v| {
                let n = triple(v, "STEP normal")?;
                if n == [0.; 3] {
                    return Err(refuse("Zero STEP vertex normal"));
                }
                Ok(n)
            })
            .collect::<Result<Vec<_>>>()?;
        let mapping = pnindex
            .iter()
            .map(|v| positive(v, coords.len(), "STEP point index"))
            .collect::<Result<Vec<_>>>()?;
        if complex {
            append(&args[map_index + 1], Order::Strip, pnmax, &mut triangles)?;
            append(&args[map_index + 2], Order::Fan, pnmax, &mut triangles)?;
        } else {
            append(&args[map_index + 1], Order::Single, pnmax, &mut triangles)?;
        }
        if triangles.is_empty() {
            return Err(refuse("Empty STEP triangulation"));
        }
        // Large, shared point pools often have only a few used entries per
        // face. Do not copy all points once per face or include unused entries
        // in either display bounds or vertex-to-sample drift observations.
        let used: BTreeSet<_> = triangles.iter().flatten().copied().collect();
        self.budget.add(used.len(), triangles.len())?;
        let mut positions = Vec::with_capacity(used.len());
        let mut ordered = if normals.len() > 1 {
            Vec::with_capacity(used.len())
        } else {
            normals.clone()
        };
        let mut local = BTreeMap::new();
        for index in used {
            let k = index as usize;
            local.insert(index, positions.len() as u32);
            positions.push(coords[if mapping.is_empty() { k } else { mapping[k] }]);
            if normals.len() > 1 {
                ordered.push(normals[k]);
            }
        }
        for t in &mut triangles {
            for p in t.iter_mut() {
                *p = local[p]
            }
            let [a, b, c] = t.map(|i| positions[i as usize]);
            if a == b || b == c || c == a {
                return Err(refuse("Coincident STEP triangle vertices"));
            }
        }
        Ok(StepTessellatedFace {
            entity_id: id,
            name: label(args)?,
            coordinates_entity_id: coordinates_id,
            positions,
            normals: ordered,
            geometric_link,
            triangles,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_index_in_a_strip_adds_no_triangle() {
        let row = |ids: &[i64]| Value::List(ids.iter().map(|&id| Value::Integer(id)).collect());
        let mut out = Vec::new();
        append(&Value::List(vec![row(&[1, 2, 3, 3, 4, 5])]), Order::Strip, 5, &mut out).unwrap();
        assert_eq!(out, [[0, 1, 2], [3, 2, 4]]);
        assert!(append(&Value::List(vec![row(&[1, 2, 6])]), Order::Single, 5, &mut out).is_err());
    }
}
