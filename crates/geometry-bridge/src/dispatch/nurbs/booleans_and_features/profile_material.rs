use super::*;
use brep_core::{
    Model,
    operations::{PlacedTransverseProfile, ProfileMaterial as Material},
};
use std::{cell::RefCell, rc::Rc};
use value_codec::Serialize;

struct VerifiedPair {
    sources: [Model; 2],
    solid: Rc<PlacedTransverseProfile>,
}
thread_local! {
    static LAST_PAIR: RefCell<Option<VerifiedPair>> = const { RefCell::new(None) };
}

// A chain in one WASM instance can reuse the expensive certified intersection.
// Retained topology is still replayed for each incoming operand.
fn arrangement(
    sources: &[Model; 2],
    tolerance: f64,
) -> Result<Option<Rc<PlacedTransverseProfile>>> {
    LAST_PAIR.with(|entry| {
        if let Some(pair) = entry.borrow().as_ref() {
            let bounds = pair.solid.volume_bounds();
            if &pair.sources == sources && (bounds[1] - bounds[0]).next_up() <= tolerance {
                return Ok(Some(Rc::clone(&pair.solid)));
            }
        }
        let Some(body) = PlacedTransverseProfile::intersect(&sources[0], &sources[1], tolerance)?
        else {
            return Ok(None);
        };
        let solid = Rc::new(body);
        *entry.borrow_mut() = Some(VerifiedPair {
            sources: sources.clone(),
            solid: Rc::clone(&solid),
        });
        Ok(Some(solid))
    })
}

pub(super) fn retained(v: &Value) -> bool {
    matches!(
        v["representation"].as_str(),
        Some("implicitProfileBoundary" | "transverseMaterialBoundary")
    )
}
fn source_pair(v: &Value) -> Result<[Model; 2]> {
    Ok([field(v, "verticalSource")?, field(v, "transverseSource")?])
}
// JSON and binary clients may encode an integral coordinate as an integer.
fn same_topology(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_topology(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && b.iter()
                    .all(|(k, y)| a.get(k).is_some_and(|x| same_topology(x, y)))
        }
        (Value::Number(_), Value::Number(_)) => actual.as_f64() == expected.as_f64(),
        _ => actual == expected,
    }
}
fn selection(v: &Value, sources: &[Model; 2], body: &PlacedTransverseProfile) -> Result<Material> {
    if !retained(v) {
        let source: Model =
            value_codec::from_value(v.clone()).map_err(|error| input(error.to_string()))?;
        if source == sources[0] {
            return Ok(Material::VERTICAL);
        }
        if source == sources[1] {
            return Ok(Material::TRANSVERSE);
        }
        return Err(input(
            "Operand is outside the retained transverse profile arrangement",
        ));
    }
    if source_pair(v)? != *sources {
        return Err(input("Retained boundaries have different source operands"));
    }
    let (material, expected) = if v["representation"].as_str() == Some("implicitProfileBoundary") {
        (Material::COMMON, body.topology().to_value())
    } else {
        let bits: u8 = field(v, "material")?;
        let material = Material::from_bits(bits)?;
        (
            material,
            body.select_material(material, f64::MAX)?
                .topology
                .to_value(),
        )
    };
    if !same_topology(&v["topology"], &expected) {
        return Err(input("Retained transverse boundary failed topology replay"));
    }
    Ok(material)
}
pub(super) fn apply(v: &Value, tolerance: f64) -> Result<Value> {
    let operands = [&v["a"], &v["b"]];
    if operands.iter().any(|p| independent(p)) {
        return apply_independent(v, tolerance);
    }

    let kind = operands[0]["representation"].as_str();
    if matches!(
        kind,
        Some("crossedTransverseBoundary" | "multiSectionTransverseBoundary")
    ) {
        if operation_str(v)? != "difference" {
            return Err(input("Expected difference on retained crossed sections"));
        }
        let previous = operands[0];
        let source = &previous["source"];
        let sources = source_pair(source)?;
        let body = arrangement(&sources, tolerance / 4.)?
            .ok_or_else(|| input("Cannot replay crossed section source"))?;
        let material = selection(source, &sources, &body)?;
        let boxes: Vec<Model> = field(previous, "cutters")?;
        let next: Model = field(v, "b")?;
        let (old, active) = match (kind, boxes.as_slice()) {
            (Some("crossedTransverseBoundary"), [a, b]) => (
                body.subtract_crossed_boxes(material, [a, b], tolerance)?,
                body.tighter_profile_cutters(material, [a, b, &next], tolerance)?,
            ),
            (Some("multiSectionTransverseBoundary"), [a, b, c]) => (
                body.subtract_crossed_boxes(material, [a, b, c], tolerance)?,
                body.tighter_profile_cutters(material, [a, b, c, &next], tolerance)?,
            ),
            _ => return Err(input("Invalid retained section cutter count")),
        };
        let old = old.ok_or_else(|| input("Invalid retained section cutters"))?;
        if !same_topology(&previous["topology"], &old.topology.to_value()) {
            return Err(input("Retained crossed sections failed topology replay"));
        }
        if active.iter().copied().eq(0..boxes.len()) {
            return Ok(
                value_codec::json!({"model":previous.clone(),"volumeBoundsMm3":old.volume_bounds}),
            );
        }
        let cutters: Vec<_> = boxes
            .iter()
            .chain([&next])
            .enumerate()
            .filter_map(|(i, m)| active.contains(&i).then_some(m))
            .collect();
        let (cut, repr) = match cutters.as_slice() {
            [a] => (
                body.subtract_symmetry_box(material, a, tolerance)?,
                "sectionedTransverseBoundary",
            ),
            [a, b] => (
                body.subtract_crossed_boxes(material, [a, b], tolerance)?,
                "crossedTransverseBoundary",
            ),
            [a, b, c] => (
                body.subtract_crossed_boxes(material, [a, b, c], tolerance)?,
                "multiSectionTransverseBoundary",
            ),
            _ => return Err(input("Unsupported section envelope")),
        };
        let cut = cut.ok_or_else(|| input("Unsupported remaining section planes"))?;
        let mut model = value_codec::json!({"representation":repr,"source":source.clone(),"topology":cut.topology});
        if cutters.len() == 1 {
            model["cutter"] = cutters[0].to_value()
        } else {
            model["cutters"] = cutters.to_value()
        }
        return Ok(value_codec::json!({"model":model,"volumeBoundsMm3":cut.volume_bounds}));
    }
    if operands[0]["representation"].as_str() == Some("sectionedTransverseBoundary") {
        if operation_str(v)? != "difference" {
            return Err(input(
                "Unsupported Boolean operation on a sectioned transverse boundary",
            ));
        }
        let previous = operands[0];
        let source = &previous["source"];
        let sources = source_pair(source)?;
        let body = arrangement(&sources, tolerance / 4.)?
            .ok_or_else(|| input("Cannot replay transverse section source"))?;
        let material = selection(source, &sources, &body)?;
        let old_box: Model = field(previous, "cutter")?;
        let new_box: Model = field(v, "b")?;
        let old = body
            .subtract_symmetry_box(material, &old_box, tolerance)?
            .ok_or_else(|| input("Invalid retained transverse section cutter"))?;
        if !same_topology(&previous["topology"], &old.topology.to_value()) {
            return Err(input("Retained transverse section failed topology replay"));
        }
        let new = body
            .subtract_symmetry_box(material, &new_box, tolerance)?
            .ok_or_else(|| input("Cannot qualify next transverse section cutter"))?;
        // Both boxes have been proved to remove the full source above their
        // lower y plane. Their combined action retains y below the lower cut.
        // Ordering by level only applies to horizontal sections.
        if old_box != new_box
            && [&old_box, &new_box].iter().any(|m| {
                let mut ys = m.vertices.iter().map(|v| v.point[1]).collect::<Vec<_>>();
                ys.sort_by(f64::total_cmp);
                ys.dedup();
                ys.len() != 2
            })
        {
            if let Some(cut) =
                body.subtract_crossed_boxes(material, [&old_box, &new_box], tolerance)?
            {
                return Ok(
                    value_codec::json!({"model":{"representation":"crossedTransverseBoundary",
                "source":source.clone(),"cutters":[old_box,new_box],"topology":cut.topology},"volumeBoundsMm3":cut.volume_bounds}),
                );
            }
            return Err(input("Unsupported crossed section planes"));
        }
        let level = |m: &Model| {
            m.vertices
                .iter()
                .map(|v| v.point[1])
                .fold(f64::INFINITY, f64::min)
        };
        let (cutter, cut) = if level(&old_box) <= level(&new_box) {
            (old_box, old)
        } else {
            (new_box, new)
        };
        return Ok(
            value_codec::json!({"model":{"representation":"sectionedTransverseBoundary",
            "source":source.clone(),"cutter":cutter,"topology":cut.topology},"volumeBoundsMm3":cut.volume_bounds}),
        );
    }
    let sources = if let Some(previous) = operands.iter().find(|p| retained(p)) {
        source_pair(previous)?
    } else {
        [field(v, "a")?, field(v, "b")?]
    };
    for swapped in [false, true] {
        let sources = if swapped {
            [sources[1].clone(), sources[0].clone()]
        } else {
            sources.clone()
        };
        let Some(body) = arrangement(&sources, tolerance / 4.)? else {
            continue;
        };
        let left = selection(operands[0], &sources, &body)?;
        if retained(operands[0]) && !retained(operands[1]) && operation_str(v)? == "difference" {
            let cutter: Model = field(v, "b")?;
            if let Some(cut) = body.subtract_symmetry_box(left, &cutter, tolerance)? {
                return Ok(
                    value_codec::json!({"model":{"representation":"sectionedTransverseBoundary",
                    "source":operands[0].clone(),"cutter":cutter,"topology":cut.topology},
                    "volumeBoundsMm3":cut.volume_bounds}),
                );
            }
        }
        let right = selection(operands[1], &sources, &body)?;
        let selected = body.select_material(left.boolean(right, operation_str(v)?)?, tolerance)?;
        return Ok(
            value_codec::json!({"model":{"representation":"transverseMaterialBoundary",
            "material":selected.material.bits(),"verticalSource":sources[0],"transverseSource":sources[1],
            "topology":selected.topology},"volumeBoundsMm3":selected.volume_bounds}),
        );
    }
    apply_independent(v, tolerance)
}

pub(super) fn independent(v: &Value) -> bool {
    matches!(
        v["representation"].as_str(),
        Some("independentProfileBoundary" | "independentMaterialBoundary" | "independentSplitBoundary" | "independentSidePocket")
    )
}
type IndependentSolid = brep_core::operations::IndependentProfileIntersection;
thread_local! {
    static LAST_INDEPENDENT:RefCell<Option<([Model;2],Rc<IndependentSolid>)>>=const{RefCell::new(None)};
}
pub(super) fn independent_pair(
    a: &Model,
    b: &Model,
    tolerance: f64,
) -> Result<Option<Rc<IndependentSolid>>> {
    LAST_INDEPENDENT.with(|entry| {
        if let Some((sources, body)) = entry.borrow().as_ref() {
            if a == &sources[0]
                && b == &sources[1]
                && (body.volume_bounds[1] - body.volume_bounds[0]).next_up() <= tolerance
            {
                return Ok(Some(Rc::clone(body)));
            }
        }
        let Some(body) = brep_core::operations::intersect_independent_profiles(a, b, tolerance)?
        else {
            return Ok(None);
        };
        let body = Rc::new(body);
        *entry.borrow_mut() = Some(([a.clone(), b.clone()], Rc::clone(&body)));
        Ok(Some(body))
    })
}
pub(super) fn contained_pair(a:&Model,b:&Model,op:&str,tolerance:f64)->Result<Option<Value>>{
    for (inner,outer,swapped) in [(a,b,false),(b,a,true)] {
        if let Some((model,volume))=brep_core::operations::contained_profile_boolean(inner,outer,op,swapped,tolerance)? {
            return Ok(Some(value_codec::json!({"model":model,"volumeBoundsMm3":volume})));
        }
    }
    Ok(None)
}

fn apply_independent(v: &Value, tolerance: f64) -> Result<Value> {
    let operands = [&v["a"], &v["b"]];
    if let Some(index) = operands.iter().position(|p| matches!(p["representation"].as_str(),Some("independentSplitBoundary"|"independentSidePocket"))) {
        return apply_retained_cut(operands[index], operands[1-index], index, operation_str(v)?, tolerance);
    }
    let mut sources = if let Some(prev) = operands.iter().find(|p| independent(p)) {
        source_pair(prev)?
    } else {
        [field(v, "a")?, field(v, "b")?]
    };
    let body = if let Some(body) = independent_pair(&sources[0], &sources[1], tolerance / 4.)? {
        body
    } else {
        sources.swap(0, 1);
        if let Some(body)=independent_pair(&sources[0], &sources[1], tolerance / 4.)? {body}
        else {
            if !operands.iter().any(|operand|independent(operand)) {
                if let Some(value)=contained_pair(&sources[1],&sources[0],operation_str(v)?,tolerance)? {return Ok(value);}
            }
            return Err(input("No qualified transverse profile Boolean boundary"));
        }
    };
    let select = |operand: &Value| -> Result<Material> {
        if independent(operand) {
            if source_pair(operand)? != sources {
                return Err(input("Independent boundary source mismatch"));
            }
            let m = if operand["representation"].as_str() == Some("independentProfileBoundary") {
                Material::COMMON
            } else {
                Material::from_bits(field(operand, "material")?)?
            };
            let expected = if m == Material::COMMON {
                body.topology.to_value()
            } else {
                body.select_material(m, tolerance)?.topology.to_value()
            };
            if !same_topology(&operand["topology"], &expected) {
                return Err(input("Independent boundary failed topology replay"));
            }
            return Ok(m);
        }
        let m: Model =
            value_codec::from_value(operand.clone()).map_err(|e| input(e.to_string()))?;
        if m == sources[0] {
            Ok(Material::VERTICAL)
        } else if m == sources[1] {
            Ok(Material::TRANSVERSE)
        } else {
            Err(input("Unknown independent profile operand"))
        }
    };
    let op = operation_str(v)?;
    for (i, j) in [(0, 1), (1, 0)] {
        if independent(operands[i])
            && !independent(operands[j])
            && (op == "intersection" || (op == "difference" && i == 0))
        {
            let m = select(operands[i])?;
            let cutter: Model =
                value_codec::from_value(operands[j].clone()).map_err(|e| input(e.to_string()))?;
            if cutter != sources[0] && cutter != sources[1] {
                if let Some((shortened, result)) = body.clip_axial_box(m, &cutter, op, tolerance)? {
                    return Ok(
                        value_codec::json!({"model":{"representation":"independentMaterialBoundary",
                        "material":result.material.bits(),"verticalSource":shortened,"transverseSource":sources[1],
                        "topology":result.topology},"volumeBoundsMm3":result.volume_bounds}),
                    );
                }
                if m == Material::COMMON && op == "difference" {
                    if let Some((topology,volume))=body.side_box_difference(&cutter,tolerance)? {
                        return Ok(value_codec::json!({"model":{"representation":"independentSidePocket",
                            "source":operands[i],"cutter":cutter,"topology":topology},"volumeBoundsMm3":volume}));
                    }
                    if let Some(split) = body.split_common_axial_box(&cutter, tolerance)? {
                        return Ok(value_codec::json!({"model":{"representation":"independentSplitBoundary",
                            "source":operands[i],"cutter":cutter,"topology":split.topology},
                            "volumeBoundsMm3":split.volume_bounds,"componentVolumeBoundsMm3":split.component_bounds}));
                    }
                }
            }
        }
    }
    let material = select(operands[0])?.boolean(select(operands[1])?, operation_str(v)?)?;
    let result = body.select_material(material, tolerance)?;
    Ok(
        value_codec::json!({"model":{"representation":"independentMaterialBoundary","material":material.bits(),
        "verticalSource":sources[0],"transverseSource":sources[1],"topology":result.topology},"volumeBoundsMm3":result.volume_bounds}),
    )
}

fn apply_retained_cut(saved: &Value, other: &Value, index: usize, op: &str, tolerance: f64) -> Result<Value> {
    let source=&saved["source"];
    let (sources,solid)=replay_common_source(source,tolerance)?;
    if saved["representation"].as_str()==Some("independentSidePocket") {
        let cutter:Model=field(saved,"cutter")?;
        let (topology,volume)=solid.side_box_difference(&cutter,tolerance)?
            .ok_or_else(||input("Independent side pocket failed replay"))?;
        if !same_topology(&saved["topology"],&topology.to_value()) {
            return Err(input("Independent side pocket failed topology replay"));
        }
        let operand:Model=value_codec::from_value(other.clone()).map_err(|e|input(e.to_string()))?;
        let removed=operand==cutter;
        let contains=sources.contains(&operand);
        if (removed && op=="intersection") || (contains && index==0 && op=="difference") {
            let empty=solid.select_material(Material::from_bits(0)?,tolerance)?;
            return Ok(value_codec::json!({"model":{"representation":"independentMaterialBoundary","material":0,
                "verticalSource":sources[0],"transverseSource":sources[1],"topology":empty.topology},"volumeBoundsMm3":empty.volume_bounds}));
        }
        if (removed && index==0 && op=="difference") || (contains && op=="intersection") {
            return Ok(value_codec::json!({"model":{"representation":"independentSidePocket","source":source,
                "cutter":cutter,"topology":topology},"volumeBoundsMm3":volume}));
        }
        if index==0 && op=="difference" {
            if let Some((next,bounds))=solid.side_box_difference(&operand,tolerance)? {
                // Both cutters have been certified as canonical axis-aligned boxes.
                let encloses=(0..3).all(|axis|{
                    let min=operand.vertices.iter().map(|v|v.point[axis]).fold(f64::INFINITY,f64::min);
                    let max=operand.vertices.iter().map(|v|v.point[axis]).fold(f64::NEG_INFINITY,f64::max);
                    cutter.vertices.iter().all(|v|(min..=max).contains(&v.point[axis]))
                });
                if encloses {
                    return Ok(value_codec::json!({"model":{"representation":"independentSidePocket","source":source,
                        "cutter":operand,"topology":next},"volumeBoundsMm3":bounds}));
                }
            }
        }
        return Err(input("No qualified Boolean for side pocket and operand"));
    }
    if saved["cutters"].as_array().is_some() {
        let mut cutters: Vec<Model> = field(saved,"cutters")?;
        let (topology,_,_) = solid.split_common_axial_boxes(&cutters,tolerance)?
            .ok_or_else(|| input("Independent axial cuts failed replay"))?;
        if !same_topology(&saved["topology"], &topology.to_value()) {
            return Err(input("Independent split failed topology replay"));
        }
        if index != 0 || op != "difference" { return Err(input("Unsupported multi-cut operation")); }
        let operand: Model = value_codec::from_value(other.clone()).map_err(|e| input(e.to_string()))?;
        if !cutters.contains(&operand) {cutters.push(operand);}
        return axial_cuts_result(source,&solid,&cutters,tolerance);
    }
    let cutter: Model = field(saved, "cutter")?;
    let split = solid.split_common_axial_box(&cutter, tolerance)?
        .ok_or_else(|| input("Independent split cutter failed replay"))?;
    if !same_topology(&saved["topology"], &split.topology.to_value()) {
        return Err(input("Independent split failed topology replay"));
    }
    let operand: Model = value_codec::from_value(other.clone()).map_err(|e| input(e.to_string()))?;
    let disjoint = operand == cutter;
    let contains = sources.contains(&operand);
    if (disjoint && op == "intersection") || (contains && index == 0 && op == "difference") {
        let empty = solid.select_material(Material::from_bits(0)?, tolerance)?;
        return Ok(value_codec::json!({"model":{"representation":"independentMaterialBoundary",
            "material":0,"verticalSource":sources[0],"transverseSource":sources[1],"topology":empty.topology},
            "volumeBoundsMm3":empty.volume_bounds}));
    }
    if (disjoint && index == 0 && op == "difference") || (contains && op == "intersection") {
        return Ok(value_codec::json!({"model":{"representation":"independentSplitBoundary",
            "source":source,"cutter":cutter,"topology":split.topology},
            "volumeBoundsMm3":split.volume_bounds,"componentVolumeBoundsMm3":split.component_bounds}));
    }
    if index == 0 && op == "difference" {
        if let Some(merged) = split.merged_axial_cutter(&operand)? {
            if let Some(result) = solid.split_common_axial_box(&merged, tolerance)? {
                return Ok(value_codec::json!({"model":{"representation":"independentSplitBoundary",
                    "source":source,"cutter":merged,"topology":result.topology},
                    "volumeBoundsMm3":result.volume_bounds,"componentVolumeBoundsMm3":result.component_bounds}));
            }
            if let Some((stock,result)) = solid.clip_axial_box(Material::COMMON,&merged,op,tolerance)? {
                return Ok(value_codec::json!({"model":{"representation":"independentMaterialBoundary",
                    "material":result.material.bits(),"verticalSource":stock,"transverseSource":sources[1],
                    "topology":result.topology},"volumeBoundsMm3":result.volume_bounds}));
            }
        }
    }
    if index == 0 && op == "difference" {
        return axial_cuts_result(source,&solid,&[cutter,operand],tolerance);
    }
    Err(input("No qualified Boolean for independent split and operand"))
}

fn axial_cuts_result(source: &Value, solid: &IndependentSolid, cutters: &[Model], tolerance: f64) -> Result<Value> {
    let (topology,components,volume) = solid.split_common_axial_boxes(cutters,tolerance)?
        .ok_or_else(|| input("No qualified axial cut arrangement"))?;
    Ok(value_codec::json!({"model":{"representation":"independentSplitBoundary",
        "source":source,"cutters":cutters,"topology":topology},
        "volumeBoundsMm3":volume,"componentVolumeBoundsMm3":components}))
}

fn replay_common_source(
    source: &Value,
    tolerance: f64,
) -> Result<([Model; 2], Rc<IndependentSolid>)> {
    let common = match source["representation"].as_str() {
        Some("independentProfileBoundary") => true,
        Some("independentMaterialBoundary") => {
            Material::from_bits(field(source, "material")?)? == Material::COMMON
        }
        _ => false,
    };
    if !common {
        return Err(input("Expected common material for retained cut"));
    }
    let sources = source_pair(source)?;
    let solid = independent_pair(&sources[0], &sources[1], tolerance / 4.)?
        .ok_or_else(|| input("Independent split sources failed replay"))?;
    if !same_topology(&source["topology"], &solid.topology.to_value()) {
        return Err(input("Independent split source failed topology replay"));
    }
    Ok((sources, solid))
}

pub(super) fn pocket_edge_bounds(v: &Value) -> Result<Value> {
    let saved = &v["model"];
    if saved["representation"].as_str() == Some("profileEndCutBoxSection") {
        let [a,b] = source_pair(saved)?;
        let cutter = field(saved,"cutter")?;
        let parameters: Vec<f64> = field(v,"parameters")?;
        let tolerance = field(v,"volumeErrorMm3")?;
        if v.get("space").is_some() {
            if v["space"].as_str()!=Some("faceUV") {return Err(input("Unsupported section coordinate space"));}
            let (topology,uv)=brep_core::operations::box_section_uv_bounds(&a,&b,&cutter,&parameters,tolerance)?
                .ok_or_else(||input("Invalid box section sources"))?;
            if !same_topology(&saved["topology"],&topology.to_value()) {
                return Err(input("Box section failed topology replay"));
            }
            return encode(uv);
        }
        let (topology,points) = brep_core::operations::box_section_edge_bounds(&a,&b,&cutter,&parameters,tolerance)?
            .ok_or_else(|| input("Invalid box section sources"))?;
        if !same_topology(&saved["topology"], &topology.to_value()) {
            return Err(input("Box section failed topology replay"));
        }
        return encode(points);
    }
    if saved["representation"].as_str() != Some("independentSidePocket") {
        return Err(input("Expected retained side pocket"));
    }
    let parameters: Vec<f64> = field(v, "parameters")?;
    if parameters.iter().any(|p| !(0.0..=1.0).contains(p)) {
        return Err(input("Invalid edge parameter"));
    }
    let tolerance: f64 = field(v, "volumeErrorMm3")?;
    let (_, solid) = replay_common_source(&saved["source"], tolerance)?;
    let cutter: Model = field(saved, "cutter")?;
    let evaluate = |topology: Value,
                    edge_count: usize,
                    point: &dyn Fn(usize, f64) -> Result<[[f64; 2]; 3]>|
     -> Result<Value> {
        if !same_topology(&saved["topology"], &topology) {
            return Err(input("Independent side pocket failed topology replay"));
        }
        let mut edges = Vec::with_capacity(edge_count);
        for id in 0..edge_count {
            let mut points = Vec::with_capacity(parameters.len());
            for t in &parameters {
                points.push(point(id, *t)?);
            }
            edges.push(points);
        }
        encode(edges)
    };
    if let Some(pocket) = solid.side_box_pocket(&cutter, tolerance)? {
        return evaluate(
            pocket.topology.to_value(),
            pocket.topology.edges.len(),
            &|id, t| Ok(pocket.edge_point_bounds(id, t)?),
        );
    }
    let pocket = solid
        .two_wall_pocket(&cutter, tolerance)?
        .ok_or_else(|| input("Independent side pocket failed replay"))?;
    evaluate(
        pocket.topology.to_value(),
        pocket.topology.edges.len(),
        &|id, t| Ok(pocket.edge_point_bounds(id, t)?),
    )
}

fn end_cut_material(v: &Value) -> Result<Option<u8>> {
    match v["representation"].as_str() {
        Some("profileEndCutIntersection") => Ok(Some(1)),
        Some("profileEndCutDifference") => Ok(Some(2)),
        Some("profileEndCutMaterial") => {
            let m = field(v, "material")?;
            if !matches!(m, 4 | 6 | 7) {
                return Err(input("Invalid end-cut material"));
            }
            Ok(Some(m))
        }
        _ => Ok(None),
    }
}

fn encode_slab(
    cut: brep_core::operations::EndCutSlab,
    sources: &[Model; 2],
    material: u8,
) -> Value {
    use brep_core::operations::EndCutSlab;
    let (model, volume) = match cut {
        EndCutSlab::SeparatedBoxSections{cutters,topology,volume}=>(value_codec::json!({"representation":"profileEndCutSeparatedBoxSections",
            "verticalSource":sources[0],"transverseSource":sources[1],"cutters":cutters,"topology":topology}),volume),
        EndCutSlab::BoxSection{cutter,topology,volume}=>(value_codec::json!({"representation":"profileEndCutBoxSection",
            "verticalSource":sources[0],"transverseSource":sources[1],"cutter":cutter,"topology":topology}),volume),
        EndCutSlab::Pocket{cutter,topology,volume}=>(value_codec::json!({"representation":"profileEndCutPocket",
            "verticalSource":sources[0],"transverseSource":sources[1],"cutter":cutter,"topology":topology}),volume),
        EndCutSlab::Solid(model, volume) => (model.to_value(), volume),
        EndCutSlab::Trimmed {
            vertical,
            topology,
            volume,
        } => {
            let kind = if material == 1 {
                "profileEndCutIntersection"
            } else {
                "profileEndCutDifference"
            };
            (
                value_codec::json!({"representation":kind,"verticalSource":vertical,"transverseSource":sources[1],"topology":topology}),
                volume,
            )
        }
        EndCutSlab::Split {
            intervals,
            topology,
            volume,
            layer_volumes,
        } => (
            value_codec::json!({"representation":"profileEndCutSplit","verticalSource":sources[0],"transverseSource":sources[1],
            "material":material,"intervals":intervals,"topology":topology,"layerVolumeBoundsMm3":layer_volumes}),
            volume,
        ),
    };
    value_codec::json!({"model":model,"volumeBoundsMm3":volume})
}

struct ReplayedBoxSection {
    sources: [Model; 2],
    cutter: Model,
    tolerance: f64,
    rebuilt: Value,
}

thread_local! {
    // Consecutive operations on the same two sections may reuse the certified
    // geometry. Always validate the caller's topology against the reconstruction.
    static RECENT_BOX_SECTIONS: RefCell<Vec<ReplayedBoxSection>> = const { RefCell::new(Vec::new()) };
}

fn replay_box_section(saved: &Value, sources: &[Model; 2], tolerance: f64) -> Result<(Model,Value)> {
    use brep_core::operations::{clip_end_cut_slab, EndCutSlab};
    let cutter:Model=field(saved,"cutter")?;
    let cached = RECENT_BOX_SECTIONS.with(|entries| {
        entries.borrow().iter().find(|entry| {
            entry.tolerance == tolerance && &entry.sources == sources && entry.cutter == cutter
        }).map(|entry| entry.rebuilt.clone())
    });
    let rebuilt = if let Some(rebuilt) = cached {
        rebuilt
    } else {
        let Some(section @ EndCutSlab::BoxSection {..}) =
            clip_end_cut_slab(&sources[0],&sources[1],1,&cutter,"intersection",tolerance)?
        else { return Err(input("Invalid box section sources")); };
        let rebuilt = encode_slab(section,sources,1);
        RECENT_BOX_SECTIONS.with(|entries| {
            let mut entries = entries.borrow_mut();
            if entries.len() == 2 { entries.remove(0); }
            entries.push(ReplayedBoxSection {
                sources: sources.clone(), cutter: cutter.clone(), tolerance, rebuilt: rebuilt.clone(),
            });
        });
        rebuilt
    };
    if !same_topology(&saved["topology"],&rebuilt["model"]["topology"]) {
        return Err(input("Box section failed topology replay"));
    }
    Ok((cutter,rebuilt))
}

// Replay has proved both cutters are canonical axis-aligned cuboids.
fn box_bounds(model: &Model) -> [[f64; 2]; 3] {
    std::array::from_fn(|axis| model.vertices.iter().map(|v| v.point[axis]).fold(
        [f64::INFINITY, f64::NEG_INFINITY], |[lo,hi], c| [lo.min(c),hi.max(c)]))
}

fn encloses_box(outer: &[[f64;2];3], inner: &[[f64;2];3]) -> bool {
    (0..3).all(|axis| outer[axis][0] <= inner[axis][0] && inner[axis][1] <= outer[axis][1])
}

pub(super) fn end_cut_boolean(v: &Value, tolerance: f64) -> Result<Option<Value>> {
    use brep_core::operations::{
        end_cut_source_volume, intersect_profile_end_cut, profile_end_cut_region,
        profile_end_cut_topology,
    };
    let operands = [&v["a"], &v["b"]];
    if let Some(i) = operands.iter().position(|m| m["representation"].as_str() == Some("profileEndCutSeparatedBoxSections")) {
        use brep_core::operations::{replay_separated_box_sections, clip_end_cut_slab, EndCutSlab};
        let saved = operands[i];
        let sources = source_pair(saved)?;
        let cutters: [Model;2] = field(saved,"cutters")?;
        let Some(section @ EndCutSlab::SeparatedBoxSections { .. }) =
            replay_separated_box_sections(&sources[0],&sources[1],&cutters,tolerance)?
        else { return Err(input("Invalid separated box section sources")); };
        let rebuilt = encode_slab(section,&sources,1);
        if !same_topology(&saved["topology"],&rebuilt["model"]["topology"]) {
            return Err(input("Separated box sections failed topology replay"));
        }
        let rhs = operands[1-i];
        let operation = operation_str(v)?;
        if rhs["representation"].as_str() == Some("profileEndCutBoxSection") {
            if source_pair(rhs)? != sources { return Err(input("Sections have different source profiles")); }
            let (component, selected) = replay_box_section(rhs,&sources,tolerance)?;
            let Some(part) = cutters.iter().position(|c| *c == component)
            else { return Err(input("Section is not a verified component")); };
            match operation {
                "union" => return Ok(Some(rebuilt)),
                "intersection" => return Ok(Some(selected)),
                "difference" if i == 1 => {
                    let empty=Model::empty(component.tolerance_mm)?;
                    return Ok(Some(value_codec::json!({"model":empty,"volumeBoundsMm3":[0.,0.]})));
                }
                "difference" | "xor" => {
                    if let Some(rest) = clip_end_cut_slab(&sources[0],&sources[1],1,&cutters[1-part],"intersection",tolerance)? {
                        return Ok(Some(encode_slab(rest,&sources,1)));
                    }
                }
                _ => {}
            }
            return Err(input("Unsupported Boolean with retained component"));
        }
        let other: Model = field(v, if i==0 {"b"} else {"a"})?;
        if let Some(part) = cutters.iter().position(|c| *c == other) {
            let selected = match operation {
                "intersection" => part,
                "difference" if i == 0 => 1-part,
                _ => return Err(input("Unsupported Boolean with separated section cutter")),
            };
            if let Some(component) = clip_end_cut_slab(&sources[0],&sources[1],1,&cutters[selected],"intersection",tolerance)? {
                return Ok(Some(encode_slab(component,&sources,1)));
            }
        }
        if sources.contains(&other) && operation == "intersection" { return Ok(Some(rebuilt)); }
        return Err(input("Unsupported Boolean for separated box sections"));
    }
    if let Some(i) = operands.iter().position(|m| m["representation"].as_str() == Some("profileEndCutBoxSection")) {
        use brep_core::operations::intersect_box_section_probe;
        let saved=operands[i];
        let sources=source_pair(saved)?;
        let (cutter,rebuilt)=replay_box_section(saved,&sources,tolerance)?;
        let operation=operation_str(v)?;
        let rhs=operands[1-i];
        if rhs["representation"].as_str()==Some("profileEndCutBoxSection") {
            if source_pair(rhs)? != sources {return Err(input("Box sections have different source profiles"));}
            let (other,other_rebuilt)=replay_box_section(rhs,&sources,tolerance)?;
            let left = box_bounds(&cutter);
            let right = box_bounds(&other);
            let contains=encloses_box(&left,&right);
            let within=encloses_box(&right,&left);
            let disjoint_interiors = (0..3).any(|k| left[k][1] <= right[k][0] || right[k][1] <= left[k][0]);
            if disjoint_interiors && operation == "difference" {
                return Ok(Some(rebuilt));
            }
            if contains || within {
                match operation {
                    "intersection" => return Ok(Some(if within {rebuilt} else {other_rebuilt})),
                    "union" => return Ok(Some(if within {other_rebuilt} else {rebuilt})),
                    "difference" if within => {
                        let empty=Model::empty(cutter.tolerance_mm)?;
                        return Ok(Some(value_codec::json!({"model":empty,"volumeBoundsMm3":[0.,0.]})));
                    }
                    "xor" if contains && within => {
                        let empty=Model::empty(cutter.tolerance_mm)?;
                        return Ok(Some(value_codec::json!({"model":empty,"volumeBoundsMm3":[0.,0.]})));
                    }
                    _=>{}
                }
            }
            if operation == "difference" || (operation == "xor" && (contains || within)) {
                let (left, right) = if operation == "xor" && within {
                    (&other, &cutter)
                } else {
                    (&cutter, &other)
                };
                if let Some(cut) = brep_core::operations::subtract_box_section_probe(
                    &sources[0], &sources[1], left, right, tolerance,
                )? {
                    return Ok(Some(encode_slab(cut, &sources, 1)));
                }
            }
            if operation=="intersection" {
                if let Some(cut)=intersect_box_section_probe(&sources[0],&sources[1],&cutter,&other,tolerance)? {
                    return Ok(Some(encode_slab(cut,&sources,1)));
                }
            }
            if operation == "union" || (operation == "xor" && disjoint_interiors) {
                if let Some(cut) = brep_core::operations::union_box_sections(
                    &sources[0], &sources[1], &cutter, &other, tolerance,
                )? {
                    return Ok(Some(encode_slab(cut, &sources, 1)));
                }
            }
            if operation == "xor" || (operation == "union" && disjoint_interiors) {
                if let Some(cut) = brep_core::operations::symmetric_box_sections(
                    &sources[0], &sources[1], &cutter, &other, tolerance,
                )? {
                    return Ok(Some(encode_slab(cut,&sources,1)));
                }
            }
            return Err(input("Unsupported Boolean between retained box sections"));
        }
        let other: Model = field(v, if i==0 {"b"} else {"a"})?;
        let box_volume = brep_core::operations::canonical_box_volume(&other)?;
        let contains_section = box_volume.is_some() && encloses_box(&box_bounds(&other), &box_bounds(&cutter));
        if sources.contains(&other) || contains_section {
            if operation=="intersection" {return Ok(Some(rebuilt));}
            if operation == "union" {
                let volume = match box_volume {
                    Some(bounds) => bounds,
                    None => end_cut_source_volume(&other, other == sources[0], tolerance)?,
                };
                return Ok(Some(value_codec::json!({"model":other,"volumeBoundsMm3":volume})));
            }
            if operation=="difference" && i==0 {
                let empty=Model::empty(other.tolerance_mm)?;
                return Ok(Some(value_codec::json!({"model":empty,"volumeBoundsMm3":[0.,0.]})));
            }
        }
        if operation=="intersection" {
            if let Some(cut)=intersect_box_section_probe(&sources[0],&sources[1],&cutter,&other,tolerance)? {
                return Ok(Some(encode_slab(cut,&sources,1)));
            }
        }
        if i == 0 && operation == "difference" {
            if box_volume.is_some() {
                let left = box_bounds(&cutter);
                let right = box_bounds(&other);
                if (0..3).any(|k| left[k][1] <= right[k][0] || right[k][1] <= left[k][0]) {
                    return Ok(Some(rebuilt));
                }
            }
            if let Some(cut) = brep_core::operations::subtract_box_section_probe(
                &sources[0], &sources[1], &cutter, &other, tolerance,
            )? {
                return Ok(Some(encode_slab(cut, &sources, 1)));
            }
        }
        return Err(input("Unsupported Boolean for retained box section"));
    }
    if let Some(i) = operands.iter().position(|m| m["representation"].as_str() == Some("profileEndCutPocket")) {
        use brep_core::operations::{clip_end_cut_slab, EndCutSlab};
        let saved = operands[i];
        let sources = source_pair(saved)?;
        let cutter: Model = field(saved, "cutter")?;
        let Some(pocket @ EndCutSlab::Pocket { .. }) =
            clip_end_cut_slab(&sources[0], &sources[1], 1, &cutter, "difference", tolerance)?
        else { return Err(input("Invalid pocket sources")); };
        let rebuilt = encode_slab(pocket, &sources, 1);
        if !same_topology(&saved["topology"], &rebuilt["model"]["topology"]) {
            return Err(input("Pocket boundary failed topology replay"));
        }
        let other: Model = field(v, if i == 0 { "b" } else { "a" })?;
        let operation = operation_str(v)?;
        let removed = other == cutter;
        let containing = sources.contains(&other);
        if (removed && i == 0 && operation == "difference") || (containing && operation == "intersection") {
            return Ok(Some(rebuilt));
        }
        if (removed && operation == "intersection") || (containing && i == 0 && operation == "difference") {
            let empty = Model::empty(sources[0].tolerance_mm.max(sources[1].tolerance_mm))?;
            return Ok(Some(value_codec::json!({"model":empty,"volumeBoundsMm3":[0.,0.]})));
        }
        if containing && operation == "union" {
            let volume = end_cut_source_volume(&other, other == sources[0], tolerance)?;
            return Ok(Some(value_codec::json!({"model":other,"volumeBoundsMm3":volume})));
        }
        // ((A ∩ B) − C) ∩ D = ((A ∩ B) ∩ D) − C. Use the
        // native Boolean once the restricted section has an explicit BRep.
        if operation == "intersection" {
            if let Some(cut) = brep_core::operations::intersect_end_cut_pocket(
                &sources[0], &sources[1], &cutter, &other, tolerance,
            )? {
                return Ok(Some(encode_slab(cut, &sources, 1)));
            }
        }
        return Err(input("Unsupported Boolean operand for retained pocket"));
    }
    if let Some(i) = operands
        .iter()
        .position(|m| m["representation"].as_str() == Some("profileEndCutSplit"))
    {
        let retained = operands[i];
        let sources = source_pair(retained)?;
        let material = field(retained, "material")?;
        let intervals: Vec<[f64; 2]> = field(retained, "intervals")?;
        let op = operation_str(v)?;
        if !(op == "intersection" || (i == 0 && op == "difference")) {
            return Err(input("Unsupported split Boolean operation"));
        }
        let rebuilt = brep_core::operations::rebuild_end_cut_intervals(
            &sources[0],
            &sources[1],
            material,
            &intervals,
            tolerance,
        )?;
        let Some(brep_core::operations::EndCutSlab::Split { topology, .. }) = rebuilt else {
            return Err(input("Invalid split axial ranges"));
        };
        if !same_topology(&retained["topology"], &topology.to_value()) {
            return Err(input("Split boundary failed topology replay"));
        }
        let cutter = field(v, if i == 0 { "b" } else { "a" })?;
        let cut = brep_core::operations::clip_end_cut_intervals(
            &sources[0],
            &sources[1],
            material,
            &intervals,
            &cutter,
            op,
            tolerance,
        )?
        .ok_or_else(|| input("Unsupported split cutter"))?;
        return Ok(Some(encode_slab(cut, &sources, material)));
    }
    let kinds = [
        end_cut_material(operands[0])?,
        end_cut_material(operands[1])?,
    ];
    let (sources, materials) = if let Some(previous) = kinds.iter().position(Option::is_some) {
        let sources = source_pair(operands[previous])?;
        let mut materials = [0; 2];
        for i in [previous, 1 - previous] {
            materials[i] = if let Some(m) = kinds[i] {
                if source_pair(operands[i])? != sources
                    || !same_topology(
                        &operands[i]["topology"],
                        &profile_end_cut_topology(&sources[0], &sources[1], m)?
                            .ok_or_else(|| input("Invalid end-cut sources"))?
                            .to_value(),
                    )
                {
                    return Err(input("End-cut boundary failed topology replay"));
                }
                m
            } else {
                let operand: Model = value_codec::from_value(operands[i].clone())
                    .map_err(|e| input(e.to_string()))?;
                if operand == sources[0] {
                    3
                } else if operand == sources[1] {
                    5
                } else {
                    let op = operation_str(v)?;
                    if matches!(kinds[previous], Some(1 | 2))
                        && (op == "intersection" || (op == "difference" && previous == 0))
                    {
                        let material = kinds[previous].unwrap();
                        use brep_core::operations::clip_end_cut_slab;
                        if let Some(cut) = clip_end_cut_slab(
                            &sources[0],
                            &sources[1],
                            material,
                            &operand,
                            op,
                            tolerance,
                        )? {
                            return Ok(Some(encode_slab(cut, &sources, material)));
                        }
                    }
                    return Err(input("Unsupported third end-cut operand"));
                }
            };
        }
        (sources, materials)
    } else {
        if operands.iter().any(|m| {
            m["representation"].as_str().is_some()
                || !m["faces"].as_array().is_some_and(|f| f.len() == 3)
        }) {
            return Ok(None);
        }
        let sources: [Model; 2] = [field(v, "a")?, field(v, "b")?];
        if matches!(
            intersect_profile_end_cut(&sources[0], &sources[1]),
            Ok(Some(_))
        ) {
            (sources, [3, 5])
        } else if matches!(
            intersect_profile_end_cut(&sources[1], &sources[0]),
            Ok(Some(_))
        ) {
            let [a, b] = sources;
            ([b, a], [5, 3])
        } else {
            return Ok(None);
        }
    };
    let [left, right] = materials;
    let material = match operation_str(v)? {
        "intersection" => left & right,
        "union" => left | right,
        "difference" => left & !right,
        "xor" => left ^ right,
        _ => return Err(input("Unsupported Boolean operation")),
    };
    let [a, b] = &sources;
    if material == 0 {
        let empty = Model::empty(a.tolerance_mm.max(b.tolerance_mm))?;
        return Ok(Some(
            value_codec::json!({"model":empty,"volumeBoundsMm3":[0.,0.]}),
        ));
    }
    if matches!(material, 3 | 5) {
        let model = if material == 3 { a } else { b };
        let volume = end_cut_source_volume(model, material == 3, tolerance)?;
        return Ok(Some(
            value_codec::json!({"model":model,"volumeBoundsMm3":volume}),
        ));
    }
    let (topology, volume) = profile_end_cut_region(a, b, tolerance, material)?
        .ok_or_else(|| input("Unsupported end-cut region"))?;
    let representation = match material {
        1 => "profileEndCutIntersection",
        2 => "profileEndCutDifference",
        _ => "profileEndCutMaterial",
    };
    let mut model = value_codec::json!({"representation":representation,"topology":topology,"verticalSource":a,"transverseSource":b});
    if matches!(material, 4 | 6 | 7) {
        model["material"] = material.to_value();
    }
    Ok(Some(
        value_codec::json!({"model":model,"volumeBoundsMm3":volume}),
    ))
}
