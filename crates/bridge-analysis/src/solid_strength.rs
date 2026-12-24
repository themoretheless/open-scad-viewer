//! Transport for the strength of a finished body: the triangles of the editor
//! and their face numbers in, the use of the material on a mesh out.
use crate::{Error, Result, Value, array_field, field, input, json, require_exact_fields};
use mechanics_core::solid_fem::Material;
use mechanics_core::solid_mesh::Surface;
use mechanics_core::solid_strength::{Case, Infill, Limits, Load, MAX_LOADS, SETTLED, study};
use std::collections::BTreeMap;

/// Grid cells times surface triangles: about ten seconds of sorting in from out.
const MAX_MESHING_WORK: f64 = 4e8;
/// The depth below the surface takes as long again.
const MAX_INFILL_WORK: f64 = 2e8;
/// Relative loss of volume from which the mesh no longer stands for the body.
const LOST_VOLUME: f64 = 0.05;

/// The editor repeats a vertex for each face; the solid mesh needs one.
fn weld(positions: &[f64], indices: &[usize], groups: Vec<u32>) -> Result<Surface> {
    let mut seen = BTreeMap::new();
    let mut surface = Surface::default();
    let points = positions.as_chunks::<3>().0;
    for (t, group) in indices.as_chunks::<3>().0.iter().zip(groups) {
        let mut triangle = [0; 3];
        for (slot, &i) in triangle.iter_mut().zip(t) {
            let p = points.get(i).ok_or_else(|| input("A triangle names a missing vertex"))?;
            // Adding zero turns -0 into 0.
            *slot = *seen.entry(p.map(|x| (x + 0.).to_bits())).or_insert_with(|| {
                surface.vertices_mm.push(*p);
                surface.vertices_mm.len() - 1
            });
        }
        if triangle[0] != triangle[1] && triangle[1] != triangle[2] && triangle[2] != triangle[0] {
            surface.triangles.push(triangle);
            surface.groups.push(group);
        }
    }
    Ok(surface)
}

fn number(v: &Value, key: &str) -> Result<f64> {
    v[key].as_f64().ok_or_else(|| input(format!("{key} must be a number")))
}

pub(crate) fn solve(v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &[
            "op", "positions", "indices", "groups", "fixedGroups", "loads", "buildDir", "cells",
            "material", "infill",
        ],
        "solid strength request",
    )?;
    let m = &v["material"];
    require_exact_fields(
        m,
        &[
            "youngMpa", "layerYoungMpa", "poisson", "tensionMpa", "compressionMpa",
            "layerTensionMpa", "layerShearMpa",
        ],
        "strength material",
    )?;
    if array_field(&v, "loads")?.len() > MAX_LOADS {
        return Err(input("Give 1 to 32 loads"));
    }
    let mut loads = Vec::new();
    for load in array_field(&v, "loads")? {
        require_exact_fields(load, &["group", "forceN"], "strength load")?;
        loads.push(Load { group: field(load, "group")?, force_n: field(load, "forceN")? });
    }
    let (young, layer_young, poisson) =
        (number(m, "youngMpa")?, number(m, "layerYoungMpa")?, number(m, "poisson")?);
    let build_dir = field(&v, "buildDir")?;
    let infill = match &v["infill"] {
        Value::Null => None,
        i => {
            require_exact_fields(i, &["wallMm", "density"], "strength infill")?;
            Some(Infill { wall_mm: number(i, "wallMm")?, density: number(i, "density")? })
        }
    };
    let case = Case {
        material: Material::TransverselyIsotropic {
            young_in_plane_mpa: young,
            young_build_mpa: layer_young,
            poisson_in_plane: poisson,
            poisson_build: poisson * layer_young / young,
            shear_build_mpa: layer_young / (2. * (1. + poisson)),
            build_dir,
        },
        limits: Limits {
            tension_mpa: number(m, "tensionMpa")?,
            compression_mpa: number(m, "compressionMpa")?,
            layer_tension_mpa: number(m, "layerTensionMpa")?,
            layer_shear_mpa: number(m, "layerShearMpa")?,
        },
        build_dir,
        fixed_groups: field(&v, "fixedGroups")?,
        loads,
        infill,
    };
    let groups: Vec<u32> = field(&v, "groups")?;
    let indices: Vec<usize> = field(&v, "indices")?;
    if indices.len() != 3 * groups.len() {
        return Err(input("Every triangle needs a face number"));
    }
    let surface = weld(&field::<Vec<f64>>(&v, "positions")?, &indices, groups)?;
    surface.validate()?;
    let cells = number(&v, "cells")?;
    if !(100. ..=6000.).contains(&cells) {
        return Err(input("cells must be from 100 to 6000"));
    }
    let volume = surface.volume();
    let cell_mm = (volume / cells).cbrt();
    let boxed: f64 = (0..3)
        .map(|k| {
            let along = surface.vertices_mm.iter().map(|p| p[k]);
            let size = along.clone().fold(f64::MIN, f64::max) - along.fold(f64::MAX, f64::min);
            (size / cell_mm).ceil()
        })
        .product();
    let allowed = if infill.is_some() { MAX_INFILL_WORK } else { MAX_MESHING_WORK };
    if boxed * surface.triangles.len() as f64 > allowed {
        return Err(Error::new(
            "SOLID_STRENGTH_TOO_DETAILED",
            "The body has too many triangles for a strength mesh; use a coarser display or a simpler body",
        ));
    }
    let r = study(&surface, &case, cell_mm)?;
    let levels = r
        .levels
        .iter()
        .map(|l| {
            json!({
                "cellMm": l.cell_mm, "elements": l.elements, "nodes": l.nodes,
                "maxDisplacementMm": l.max_displacement_mm, "maxUse": l.max_use,
                "maxVonMisesMpa": l.max_von_mises_mpa, "mode": l.mode.code(),
                "criticalMm": l.critical_mm, "meshVolumeMm3": l.mesh_volume_mm3,
                "criticalInside": l.critical_inside, "plasticVolumeMm3": l.plastic_volume_mm3,
                "balanceError": l.balance_error
            })
        })
        .collect::<Vec<_>>();
    let lost = r.levels.last().map_or(0., |l| (l.mesh_volume_mm3 / volume - 1.).abs());
    Ok(json!({
        "levels": levels,
        "bodyVolumeMm3": volume,
        "displacementChange": r.displacement_change,
        "useChange": r.use_change,
        "buckling": { "factor": r.buckling.factor, "settled": r.buckling.settled },
        "settled": r.use_change < SETTLED && r.displacement_change < SETTLED,
        "bodyResolved": lost < LOST_VOLUME,
        "field": {
            "positions": r.field.vertices_mm.concat(),
            "indices": r.field.triangles.concat(),
            "displacements": r.field.displacements_mm.concat(),
            "use": r.field.material_use
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box as the editor sends it: four vertices of its own for every side.
    fn box_request(size: [f64; 3]) -> Value {
        let (mut positions, mut indices, mut groups) = (Vec::new(), Vec::new(), Vec::new());
        for side in 0..6usize {
            let (axis, high) = (side / 2, side % 2 == 1);
            let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
            let first = positions.len() / 3;
            for (a, b) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
                let mut p = [0.; 3];
                p[axis] = if high { size[axis] } else { 0. };
                p[u] = a * size[u];
                p[w] = b * size[w];
                positions.extend(p);
            }
            let order = if high { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            indices.extend(order.map(|i| first + i));
            groups.extend([side as u32; 2]);
        }
        json!({
            "op": "solid_strength", "positions": positions, "indices": indices, "groups": groups,
            "fixedGroups": [0], "loads": [{"group": 1, "forceN": [0., 0., -20.]}],
            "buildDir": [0., 0., 1.], "cells": 500., "infill": null,
            "material": {
                "youngMpa": 2000., "layerYoungMpa": 2000., "poisson": 0.3, "tensionMpa": 40.,
                "compressionMpa": 50., "layerTensionMpa": 20., "layerShearMpa": 15.
            }
        })
    }

    #[test]
    fn a_shelf_bends_as_beam_theory_says() {
        let r = crate::handle(box_request([60., 10., 10.])).unwrap();
        let fine = &r["levels"][1];
        let sag = 20. * 60f64.powi(3) / (3. * 2000. * 1e4 / 12.) + 20. * 60. * 2.6 / (5. / 6. * 2000. * 100.);
        let got = fine["maxDisplacementMm"].as_f64().unwrap();
        assert!((got / sag - 1.).abs() < 0.02, "{got} {sag}");
        // Fibres along the layers carry the bending: 7.2 MPa of 40 and a peak at the wall.
        let share = fine["maxUse"].as_f64().unwrap();
        assert!((0.17..0.35).contains(&share), "{share}");
        assert!(r["bodyResolved"].as_bool().unwrap());
        assert!(r["buckling"]["settled"].as_bool().unwrap() && r["buckling"]["factor"].is_null());
        assert_eq!(r["field"]["use"].as_array().unwrap().len() * 3, r["field"]["positions"].as_array().unwrap().len());
    }

    #[test]
    fn an_infill_saves_plastic_and_bends_more() {
        let solid = crate::handle(box_request([60., 10., 10.])).unwrap();
        let mut request = box_request([60., 10., 10.]);
        request["infill"] = json!({"wallMm": 1.2, "density": 0.2});
        let filled = crate::handle(request.clone()).unwrap();
        let get = |r: &Value, key: &str| r["levels"][1][key].as_f64().unwrap();
        assert!((get(&solid, "plasticVolumeMm3") - 6000.).abs() < 1e-6);
        let expected = 6000. - 0.8 * 7.6 * 7.6 * 57.6;
        assert!((get(&filled, "plasticVolumeMm3") / expected - 1.).abs() < 0.03);
        assert!(get(&filled, "maxDisplacementMm") > 1.3 * get(&solid, "maxDisplacementMm"));
        request["infill"]["density"] = json!(0.8);
        assert!(crate::handle(request).is_err());
    }

    #[test]
    fn an_open_body_and_a_wrong_request_are_refused() {
        let mut open = box_request([10.; 3]);
        open["indices"] = json!(open["indices"].as_array().unwrap()[..33].to_vec());
        open["groups"] = json!(open["groups"].as_array().unwrap()[..11].to_vec());
        assert_eq!(crate::handle(open).unwrap_err().code, "SOLID_MESH_INVALID_INPUT");
        for (key, value) in [("cells", json!(7.)), ("groups", json!([1])), ("loads", json!([])), ("fixedGroups", json!([9]))] {
            let mut wrong = box_request([10.; 3]);
            wrong[key] = value;
            assert!(crate::handle(wrong).is_err(), "{key}");
        }
    }
}
