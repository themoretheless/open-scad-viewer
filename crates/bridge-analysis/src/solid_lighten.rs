//! Transport for the lightening of a part under its loads: the triangles of the
//! editor in, the same part without the material that carries little out.
use crate::solid_strength::{MAX_TRIANGLES, elastic, number, weld};
use crate::{Error, Result, Value, array_field, field, input, json, require_exact_fields};
use manifold_ops::{BooleanOp, BooleanOptions, boolean_manifold_with_faces};
use mechanics_core::solid_layout::{FIXED, MAX_CASES, Task, layout};
use mechanics_core::solid_mesh::Surface;

pub(crate) fn solve(v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &[
            "op",
            "positions",
            "indices",
            "marks",
            "forcesN",
            "buildDir",
            "cells",
            "material",
            "share",
        ],
        "lightening request",
    )?;
    if array_field(&v, "forcesN")?.len() > MAX_CASES {
        return Err(input("Give 1 to 16 loads"));
    }
    let forces_n: Vec<[f64; 3]> = field(&v, "forcesN")?;
    let marks: Vec<u32> = field(&v, "marks")?;
    let indices: Vec<usize> = field(&v, "indices")?;
    if indices.len() != 3 * marks.len() {
        return Err(input("Every triangle needs a mark"));
    }
    let surface = weld(&field::<Vec<f64>>(&v, "positions")?, &indices, marks)?;
    surface.validate()?;
    let cells = number(&v, "cells")?;
    if !(200. ..=30_000.).contains(&cells) {
        return Err(input("cells must be from 200 to 30000"));
    }
    let volume = surface.volume();
    if surface.triangles.len() > MAX_TRIANGLES {
        return Err(Error::new(
            "SOLID_LAYOUT_TOO_DETAILED",
            "The body has too many triangles to look for a lighter shape; use a simpler body",
        ));
    }
    let loads = forces_n.len();
    let found = layout(&Task {
        surface: &surface,
        marks: &surface.groups,
        forces_n,
        material: elastic(&v["material"], field(&v, "buildDir")?)?,
        share: number(&v, "share")?,
        cells: cells as usize,
    })?;
    let gone = found.removed();
    let cut = boolean_manifold_with_faces(
        [&surface.vertices_mm.concat(), &gone.vertices_mm.concat()],
        [&surface.triangles.concat(), &gone.triangles.concat()],
        [&surface.groups, &vec![0; gone.triangles.len()]],
        BooleanOp::Difference,
        BooleanOptions::default(),
    )
    .map_err(|e| {
        Error::new(
            "SOLID_LAYOUT_NOT_CUT",
            format!("The lighter shape could not be cut out: {e}"),
        )
    })?;
    let part = joined(Surface {
        vertices_mm: cut.positions.as_chunks::<3>().0.to_vec(),
        triangles: cut.indices.as_chunks::<3>().0.to_vec(),
        groups: cut.face_ids,
    });
    let of = |bit: u32| -> Vec<usize> {
        (0..part.groups.len())
            .filter(|&t| part.groups[t] & bit != 0)
            .collect()
    };
    Ok(json!({
        "positions": part.vertices_mm.concat(),
        "indices": part.triangles.concat(),
        "fixed": of(FIXED),
        "loaded": (0..loads).map(|i| of(2 << i)).collect::<Vec<_>>(),
        "bodyVolumeMm3": volume,
        "volumeMm3": part.volume(),
        "softer": found.softer,
    }))
}

/// The part without crumbs that touch no fixed or loaded face.
fn joined(part: Surface) -> Surface {
    let mut root: Vec<usize> = (0..part.vertices_mm.len()).collect();
    fn top(root: &mut [usize], mut v: usize) -> usize {
        while root[v] != v {
            root[v] = root[root[v]];
            v = root[v];
        }
        v
    }
    for &[a, b, c] in &part.triangles {
        for v in [b, c] {
            let (a, v) = (top(&mut root, a), top(&mut root, v));
            root[a] = v;
        }
    }
    let shell: Vec<usize> = part
        .triangles
        .iter()
        .map(|t| top(&mut root, t[0]))
        .collect();
    let mut shells = shell.clone();
    shells.sort_unstable();
    shells.dedup();
    let only = |keep: &dyn Fn(usize) -> bool| {
        let mut out = Surface {
            vertices_mm: part.vertices_mm.clone(),
            ..Surface::default()
        };
        for (t, triangle) in part
            .triangles
            .iter()
            .enumerate()
            .filter(|(t, _)| keep(shell[*t]))
        {
            out.triangles.push(*triangle);
            out.groups.push(part.groups[t]);
        }
        out
    };
    let outer: Vec<usize> = (shells.iter().copied())
        .filter(|&s| only(&|other| other == s).groups.iter().any(|g| *g != 0))
        .collect();
    let body = only(&|s| outer.contains(&s));
    // A hollow inside the part stays hollow.
    let hollow: Vec<usize> = (shells.into_iter())
        .filter(|s| !outer.contains(s))
        .filter(|&s| {
            only(&|other| other == s).volume() < 0.
                && body.winding_number(part.vertices_mm[s]) > 0.5
        })
        .collect();
    let mut out = only(&|s| outer.contains(&s) || hollow.contains(&s));
    let mut place = vec![usize::MAX; out.vertices_mm.len()];
    let mut vertices = Vec::new();
    for v in out.triangles.iter_mut().flatten() {
        if place[*v] == usize::MAX {
            place[*v] = vertices.len();
            vertices.push(out.vertices_mm[*v]);
        }
        *v = place[*v];
    }
    out.vertices_mm = vertices;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid_strength::tests::box_request;

    fn request(size: [f64; 3], share: f64) -> Value {
        let mut v = box_request(size);
        let marks: Vec<u32> = field::<Vec<u32>>(&v, "groups")
            .unwrap()
            .iter()
            .map(|g| [1, 2, 0, 0, 0, 0][*g as usize])
            .collect();
        for key in ["groups", "fixedGroups", "loads", "infill"] {
            v.as_object_mut().unwrap().remove(key);
        }
        v["op"] = json!("solid_lighten");
        v["marks"] = json!(marks);
        v["forcesN"] = json!([[0., 0., -20.]]);
        v["cells"] = json!(3000.);
        v["share"] = json!(share);
        v
    }

    #[test]
    fn half_of_a_shelf_still_carries() {
        let start = std::time::Instant::now();
        let r = crate::handle(request([60., 6., 30.], 0.5)).unwrap();
        println!(
            "{:?} triangles {}",
            start.elapsed(),
            r["indices"].as_array().unwrap().len() / 3
        );
        let volume = r["volumeMm3"].as_f64().unwrap();
        assert!((volume / 10800. - 0.5).abs() < 0.04, "{volume}");
        // The contact faces are whole: the strength of the new part is asked with them.
        let positions: Vec<f64> = field(&r, "positions").unwrap();
        let indices: Vec<usize> = field(&r, "indices").unwrap();
        let points = positions.as_chunks::<3>().0;
        let list =
            |faces: &Value| -> Vec<usize> { field(&json!({"list": faces}), "list").unwrap() };
        let area = |faces: &Value| -> f64 {
            list(faces)
                .iter()
                .map(|t| {
                    let [a, b, c] = [0, 1, 2].map(|k| points[indices[3 * t + k]]);
                    ((b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1])).abs() / 2.
                })
                .sum()
        };
        assert!(
            (area(&r["fixed"]) - 180.).abs() < 1e-6 && (area(&r["loaded"][0]) - 180.).abs() < 1e-6
        );

        let mut check = box_request([60., 6., 30.]);
        let mut groups = vec![9u32; indices.len() / 3];
        for (faces, group) in [(&r["fixed"], 0), (&r["loaded"][0], 1)] {
            for t in list(faces) {
                groups[t] = group;
            }
        }
        let sag = |v: Value| {
            crate::handle(v).unwrap()["levels"][1]["maxDisplacementMm"]
                .as_f64()
                .unwrap()
        };
        check["cells"] = json!(1500.);
        let full = sag(check.clone());
        check["positions"] = r["positions"].clone();
        check["indices"] = r["indices"].clone();
        check["groups"] = json!(groups);
        let light = sag(check);
        println!(
            "sag {full} -> {light}, by the bricks {}",
            r["softer"].as_f64().unwrap()
        );
        assert!(light < 2. * full, "{light} {full}");
    }

    #[test]
    fn wrong_requests_are_refused() {
        for (key, value) in [
            ("marks", json!([1])),
            ("cells", json!(7.)),
            ("forcesN", json!([])),
            ("share", json!(0.01)),
        ] {
            let mut wrong = request([10.; 3], 0.5);
            wrong[key] = value;
            assert!(crate::handle(wrong).is_err(), "{key}");
        }
    }
}
