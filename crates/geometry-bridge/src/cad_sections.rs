//! Native workbench section selection, placement, matching and mesh construction.
use super::{Result, Value, cad_path, cad_sketch, encode, field, input};
use nurbs_core::curve::Curve;
fn placed(sketch: &Value, close: bool) -> Result<Vec<[f64; 3]>> {
    let mut points: Vec<[f64; 2]> = field(sketch, "points")?;
    if !(2..=512).contains(&points.len()) {
        return Err(input("Section requires 2–512 points."));
    }
    if close {
        points.push(points[0]);
    }
    let local: Vec<_> = points.into_iter().map(|[x, y]| [x, y, 0.]).collect();
    let plane = cad_sketch::plane(sketch)?.unwrap_or_default();
    Ok(plane.place(&local)?)
}
pub fn build(v: Value) -> Result<Value> {
    let sketches: Vec<Value> = field(&v, "sketches")?;
    let ids: Vec<String> = field(&v, "profileIds")?;
    let action: String = field(&v, "action")?;
    let mut profiles = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(s) = sketches
            .iter()
            .find(|s| s.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            profiles.push(s);
        }
    }
    let built = match action.as_str() {
        "loft" => {
            if !(2..=64).contains(&profiles.len()) {
                return Err(input("Choose 2–64 closed sections in loft order."));
            }
            let mut count = 0;
            for s in &profiles {
                if !field::<bool>(s, "closed")? {
                    return Err(input("Choose closed sections in loft order."));
                }
                let points: Vec<[f64; 2]> = field(s, "points")?;
                count = count.max(points.len());
            }
            if !(3..=512).contains(&count) {
                return Err(input("Loft requires 3–512 points per section."));
            }
            let inv_count = 1.0 / count as f64;
            let fractions: Vec<f64> = (0..count).map(|i| i as f64 * inv_count).collect();
            let mut sections = Vec::with_capacity(profiles.len());
            for s in profiles {
                let path = placed(s, true)?;
                let sampled =
                    cad_path::sample(value_codec::json!({"path":path,"fractions":fractions}))?;
                let section: Vec<[f64; 3]> =
                    value_codec::from_value(sampled).map_err(|e| input(e.to_string()))?;
                sections.push(section);
            }
            polygon_core::solid::modeling::loft(&sections, true)?
        }
        "sweep" => {
            let id: String = field(&v, "pathId")?;
            let profile = profiles
                .first()
                .ok_or_else(|| input("Choose a closed profile and an open path."))?;
            let path = sketches
                .iter()
                .find(|s| s.get("id").and_then(Value::as_str) == Some(id.as_str()))
                .ok_or_else(|| input("Choose a closed profile and an open path."))?;
            if !field::<bool>(profile, "closed")? || field::<bool>(path, "closed")? {
                return Err(input("Choose a closed profile and an open path."));
            }
            let points: Vec<[f64; 2]> = field(profile, "points")?;
            let up: [f64; 3] = match profile.get("plane") {
                Some(p) => field(p, "u")?,
                None => [1., 0., 0.],
            };
            polygon_core::solid::modeling::sweep(&points, &placed(path, false)?, up, true)?
        }
        _ => return Err(input("Invalid section operation.")),
    };
    let report = built.mesh.inspect()?;
    if !report.closed || report.signed_volume_mm3 <= 0. {
        return Err(input("Operation did not produce a closed solid."));
    }
    encode(built.mesh)
}

fn plane(sketch: &Value) -> Result<[[f64; 3]; 3]> {
    match sketch.get("plane").filter(|p| !p.is_null()) {
        Some(p) => Ok([field(p, "origin")?, field(p, "u")?, field(p, "v")?]),
        None => Ok([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]),
    }
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Exact boundaries of a closed sketch in its own plane.
fn section_loops(sketch: &Value) -> Result<Vec<Vec<Curve>>> {
    if !field::<bool>(sketch, "closed")? {
        return Err(input("Loft sections must be closed."));
    }
    let present = |name: &str| sketch.get(name).filter(|v| !v.is_null());
    let loops: Vec<Vec<Curve>> = if let Some(profile) = present("retainedProfile") {
        field(profile, "loops")?
    } else if let Some(circle) = present("analytic") {
        if circle.get("kind").and_then(Value::as_str) != Some("circle") {
            return Err(input("Loft sections must be closed."));
        }
        let center: [f64; 2] = field(circle, "center")?;
        let mut wire = brep_core::sketch::circle_wire(field(circle, "radius")?)?;
        for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
            p[0] += center[0];
            p[1] += center[1];
        }
        vec![wire]
    } else {
        vec![brep_core::sketch::polygon_wire(field(sketch, "points")?)?]
    };
    let curves = loops.iter().flatten();
    if loops.len() > brep_core::prism::MAX_PROFILE_LOOPS
        || curves.clone().count() > brep_core::prism::MAX_PROFILE_CURVES
        || curves
            .clone()
            .map(|c| c.control_points.len())
            .sum::<usize>()
            > brep_core::prism::MAX_PROFILE_CONTROLS
    {
        return Err(input(
            "Retained loft exceeds profile loop, span or control budget.",
        ));
    }
    for curve in curves {
        curve.validate()?;
        if curve.control_points.iter().any(|p| p.len() != 2) {
            return Err(input("Retained profiles require 2D control points"));
        }
    }
    Ok(loops)
}

/// Scale and offset that take every control point of the first section onto the
/// second exactly.
fn exact_similarity(a: &[Vec<Curve>], b: &[Vec<Curve>]) -> Option<(f64, [f64; 2])> {
    if a.len() != b.len() || a.iter().zip(b).any(|(a, b)| a.len() != b.len()) {
        return None;
    }
    if a.iter().flatten().zip(b.iter().flatten()).any(|(a, b)| {
        a.degree != b.degree
            || a.knots != b.knots
            || a.weights != b.weights
            || a.periodic != b.periodic
            || a.control_points.len() != b.control_points.len()
    }) {
        return None;
    }
    let points: Vec<_> = a
        .iter()
        .flatten()
        .flat_map(|c| &c.control_points)
        .zip(b.iter().flatten().flat_map(|c| &c.control_points))
        .collect();
    let (first, top) = points.first()?;
    let scale = points.iter().find_map(|(p, q)| {
        (0..2)
            .find(|&i| (p[i] - first[i]).abs() > 1e-10)
            .map(|i| (q[i] - top[i]) / (p[i] - first[i]))
    })?;
    let offset = [top[0] - scale * first[0], top[1] - scale * first[1]];
    let exact = scale.is_finite()
        && scale > 0.
        && points
            .iter()
            .all(|(p, q)| (0..2).all(|i| scale * p[i] + offset[i] == q[i]));
    exact.then_some((scale, offset))
}

/// Neighbouring sketches in one plane are one section of several outlines. None when every
/// sketch has a plane of its own and one region with equally many holes.
fn branching(profiles: &[&Value]) -> Result<Option<brep_core::Model>> {
    let mut sections: Vec<brep_core::LoftSection> = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let [origin, x, y] = plane(profile)?;
        let mut loops = section_loops(profile)?;
        if let Some(last) = sections.last_mut() {
            let to = last.plane;
            let normal = cross(to.x, to.y);
            let delta: [f64; 3] = std::array::from_fn(|i| origin[i] - to.origin[i]);
            let level = dot(x, normal).abs().max(dot(y, normal).abs()) <= 1e-9;
            if level && dot(delta, normal).abs() <= 1e-9 {
                for p in (loops.iter_mut().flatten()).flat_map(|c| &mut c.control_points) {
                    let place = |axis: [f64; 3]| {
                        p[0] * dot(x, axis) + p[1] * dot(y, axis) + dot(delta, axis)
                    };
                    *p = vec![place(to.x), place(to.y)];
                }
                last.loops.append(&mut loops);
                continue;
            }
        }
        sections.push(brep_core::LoftSection {
            loops,
            plane: brep_core::LoftPlane { origin, x, y },
        });
    }
    let count = sections[0].loops.len();
    if sections.len() == profiles.len() && sections.iter().all(|s| s.loops.len() == count) {
        return Ok(None);
    }
    if sections.len() < 2 {
        return Err(input("Choose loft sections in two or more planes."));
    }
    brep_core::branching_loft(&sections, 1e-7).map(Some)
}

/// Solid between closed sections of any boundary curves.
fn profile_loft(profiles: &[&Value]) -> Result<brep_core::Model> {
    let [origin, u, v] = plane(profiles[0])?;
    if (dot(u, u) - 1.).abs() > 1e-12 || (dot(v, v) - 1.).abs() > 1e-12 || dot(u, v).abs() > 1e-12 {
        return Err(input("Loft sections require an orthonormal sketch basis."));
    }
    let n = cross(u, v);
    let mut planes = Vec::with_capacity(profiles.len());
    for profile in profiles {
        planes.push(plane(profile)?);
    }
    let parallel = |[_, x, y]: &[[f64; 3]; 3]| {
        dot(*x, n).abs() <= 1e-9
            && dot(*y, n).abs() <= 1e-9
            && (dot(cross(*x, *y), n).abs() - 1.).abs() <= 1e-9
    };
    if !planes.iter().all(parallel) {
        let sections = profiles
            .iter()
            .zip(planes)
            .map(|(profile, [origin, x, y])| {
                Ok(brep_core::LoftSection {
                    loops: section_loops(profile)?,
                    plane: brep_core::LoftPlane { origin, x, y },
                })
            })
            .collect::<Result<Vec<_>>>()?;
        return brep_core::profile_loft_in_planes(&sections, 1e-7);
    }
    let mut stations = Vec::with_capacity(profiles.len());
    let mut offsets = Vec::with_capacity(profiles.len());
    let mut same_basis = true;
    let mut heights = Vec::with_capacity(profiles.len());
    for (profile, [start, x, y]) in profiles.iter().zip(planes) {
        let mut loops = section_loops(profile)?;
        let delta: [f64; 3] = std::array::from_fn(|i| start[i] - origin[i]);
        let offset = [dot(delta, u), dot(delta, v)];
        if x == u && y == v {
            offsets.push(offset);
        } else {
            same_basis = false;
        }
        for p in loops
            .iter_mut()
            .flatten()
            .flat_map(|c| &mut c.control_points)
        {
            let (a, b) = (p[0], p[1]);
            *p = if x == u && y == v {
                vec![a + offset[0], b + offset[1]]
            } else {
                vec![
                    a * dot(x, u) + b * dot(y, u) + offset[0],
                    a * dot(x, v) + b * dot(y, v) + offset[1],
                ]
            };
        }
        stations.push(brep_core::LoftStation {
            loops,
            plane: brep_core::LoftPlane::level(dot(delta, n)),
        });
        heights.push(dot(delta, n));
    }
    // Sections may be chosen from either end.
    let rising = heights[1] > heights[0];
    let similar = if rising && same_basis && stations.len() == 2 {
        let base = section_loops(profiles[0])?;
        exact_similarity(&base, &section_loops(profiles[1])?).map(|(scale, own)| (base, scale, own))
    } else {
        None
    };
    let local = if let Some((base, scale, own)) = similar {
        // Similar sections of any shape; no section between them can cross.
        brep_core::prism::loft_scaled(
            &base,
            0.,
            heights[1],
            scale,
            [own[0] + offsets[1][0], own[1] + offsets[1][1]],
        )?
    } else {
        if !rising {
            stations.reverse();
        }
        brep_core::profile_loft(&stations, 1e-7)?
    };
    let matrix = std::array::from_fn(|i| {
        if i == 3 {
            [0., 0., 0., 1.]
        } else {
            [u[i], v[i], n[i], origin[i]]
        }
    });
    brep_core::transform::affine(&local, matrix)
}

/// Ruled solid through closed sketches in the order given.
pub fn ruled(v: Value) -> Result<Value> {
    let sketches: Vec<Value> = field(&v, "sketches")?;
    let ids: Vec<String> = field(&v, "ids")?;
    if !(2..=64).contains(&ids.len()) {
        return Err(input("Select 2–64 closed sketches in loft order."));
    }
    let profiles: Vec<_> = ids
        .iter()
        .map(|id| {
            sketches
                .iter()
                .find(|s| s.get("id").and_then(Value::as_str) == Some(id.as_str()))
                .ok_or_else(|| input("Loft section is missing."))
        })
        .collect::<Result<_>>()?;
    let guides = guides(&v)?;
    if !guides.is_empty() {
        let sections = profiles
            .iter()
            .map(|profile| {
                let [origin, x, y] = plane(profile)?;
                Ok(brep_core::LoftSection {
                    loops: section_loops(profile)?,
                    plane: brep_core::LoftPlane { origin, x, y },
                })
            })
            .collect::<Result<Vec<_>>>()?;
        return displayed(brep_core::guided_loft(&sections, &guides, 1e-7)?.model);
    }
    let polygons = profiles.iter().all(|s| {
        ["retainedProfile", "analytic"]
            .iter()
            .all(|name| s.get(name).is_none_or(Value::is_null))
            && field::<bool>(s, "closed").unwrap_or(false)
    });
    // Convex polygons with equally many vertices keep their own matching.
    let polygonal = if polygons {
        let sections = profiles
            .iter()
            .map(|s| placed(s, false))
            .collect::<Result<Vec<_>>>()?;
        brep_core::ruled_loft(&sections).ok()
    } else {
        None
    };
    let model = match polygonal {
        Some(model) => model,
        None => match branching(&profiles)? {
            Some(model) => model,
            None => profile_loft(&profiles)?,
        },
    };
    displayed(model)
}

fn displayed(model: brep_core::Model) -> Result<Value> {
    let mesh = super::brep::nurbs(&model, 4)?.built.mesh;
    Ok(value_codec::json!({"brep":model,"mesh":mesh}))
}

/// Curves that the wall of a loft follows; a guide is a chain of curves in space.
pub(crate) fn guides(v: &Value) -> Result<Vec<Vec<Curve>>> {
    let mut guides: Vec<Vec<Curve>> = match v.get("guides").filter(|g| !g.is_null()) {
        Some(_) => field(v, "guides")?,
        None => return Ok(Vec::new()),
    };
    for curve in guides.iter_mut().flatten() {
        curve.validate()?;
        for p in &mut curve.control_points {
            p.resize(3, 0.);
        }
    }
    Ok(guides)
}

#[cfg(test)]
mod retained_tests {
    use super::*;

    #[test]
    fn square_loft_from_a_face_workplane_encloses_the_frustum() {
        let result = ruled(value_codec::json!({
            "ids": ["base", "top"],
            "sketches": [
                {"id":"base","closed":true,"points":[[0,0],[10,0],[10,10],[0,10]]},
                {"id":"top","closed":true,"points":[[8,-2],[8,-8],[2,-8],[2,-2]],
                 "plane":{"origin":[0,10,10],"u":[1,0,0],"v":[0,1,0]}}
            ]
        }))
        .unwrap();
        let mesh: polygon_core::Mesh = field(&result, "mesh").unwrap();
        let report = mesh.inspect().unwrap();
        assert!(report.closed);
        assert!((report.signed_volume_mm3 - 1960. / 3.).abs() < 1e-6);
    }

    #[test]
    fn retained_scaled_sections_preserve_holes_and_refuse_noncorresponding_controls() {
        use nurbs_core::curve::Curve;
        let mut hole = brep_core::sketch::circle_wire(1.).unwrap();
        hole = hole
            .iter()
            .rev()
            .map(Curve::reverse)
            .collect::<nurbs_core::Result<Vec<_>>>()
            .unwrap();
        let loops = vec![brep_core::sketch::circle_wire(3.).unwrap(), hole];
        let mut top = loops.clone();
        for p in top.iter_mut().flatten().flat_map(|c| &mut c.control_points) {
            p[0] = 2. * p[0] + 5.;
            p[1] = 2. * p[1] + 7.;
        }
        let request = value_codec::json!({"ids":["base","top"],"sketches":[
            {"id":"base","closed":true,"points":[],"retainedProfile":{"loops":loops}},
            {"id":"top","closed":true,"points":[],"retainedProfile":{"loops":top},"plane":{"origin":[0.,0.,10.],"u":[1.,0.,0.],"v":[0.,1.,0.]}}
        ]});
        let before = request.clone();
        let result = ruled(request.clone()).unwrap();
        let model: brep_core::Model = field(&result, "brep").unwrap();
        model.validate().unwrap();
        assert_eq!(model.bodies.len(), 1);
        assert_eq!(model.faces.iter().filter(|f| f.holes.len() == 1).count(), 2);
        assert_eq!(request, before);
        // A section that is no scaled copy is joined by rulings, from either end.
        let mut other = request.clone();
        other["sketches"][1] = value_codec::json!({"id":"top","closed":true,"points":[],
            "analytic":{"kind":"circle","center":[5.,7.],"radius":4.},
            "plane":{"origin":[0.,0.,10.],"u":[0.,1.,0.],"v":[1.,0.,0.]}});
        assert!(ruled(other.clone()).is_err(), "a hole is missing above");
        other["sketches"][0]["retainedProfile"]["loops"] = value_codec::json!([
            brep_core::sketch::polygon_wire(vec![[-3., -3.], [3., -3.], [3., 3.], [-3., 3.]])
                .unwrap()
        ]);
        for ids in [["base", "top"], ["top", "base"]] {
            other["ids"] = value_codec::json!(ids);
            let result = ruled(other.clone()).unwrap();
            let mesh: polygon_core::Mesh = field(&result, "mesh").unwrap();
            let report = mesh.inspect().unwrap();
            assert!(report.closed);
            // Between the inscribed and the circumscribed loft of the circle.
            assert!((425. ..445.).contains(&report.signed_volume_mm3));
        }
        // The hole would be crossed on the way up.
        let mut crossing = request.clone();
        crossing["sketches"][1]["plane"]["u"] = value_codec::json!([0., 0., 1.]);
        assert!(ruled(crossing).is_err());
    }
}
