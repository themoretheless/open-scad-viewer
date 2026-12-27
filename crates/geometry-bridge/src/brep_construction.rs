//! Parts of a body are named by their geometry, so a cube that grows has new
//! names everywhere. The step of the program that builds it stays the same:
//! the place of a part in that step is the common ancestor of the old and the
//! new name. The host keeps these places next to the finished body.
use super::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use value_codec::json;

/// Named parts of a body that one step built without another body.
#[derive(Debug)]
pub(crate) struct Built {
    step: usize,
    /// Fingerprint of how the parts are joined; sizes play no part in it.
    structure: String,
    faces: Vec<String>,
    edges: Vec<String>,
}

impl Built {
    /// Nothing for profiles and for bodies without names.
    pub(crate) fn new(step: usize, geometry: &Value) -> Option<Self> {
        let model = &geometry["model"];
        let names = |part: &str| -> Vec<String> {
            strings(&model["topologyIds"][part])
                .map(str::to_owned)
                .collect()
        };
        let (faces, edges) = (names("faces"), names("edges"));
        (!faces.is_empty()).then(|| Self {
            step,
            structure: structure(model),
            faces,
            edges,
        })
    }
}

/// The built bodies whose parts are found in a body or among the ancestors of
/// its parts, with the places of just these parts.
pub(crate) fn origins(built: &[Built], geometry: &Value) -> Vec<Value> {
    let ids = &geometry["model"]["topologyIds"];
    let known: HashSet<&str> = strings(&ids["faces"])
        .chain(strings(&ids["edges"]))
        .chain(items(&ids["changeSet"]["changes"]).flat_map(|change| strings(&change["parents"])))
        .collect();
    let places = |names: &[String]| -> Vec<Value> {
        let named = names.iter().enumerate();
        named
            .filter(|(_, name)| known.contains(name.as_str()))
            .map(|(place, name)| json!([place, name]))
            .collect()
    };
    built
        .iter()
        .map(|body| (body, places(&body.faces), places(&body.edges)))
        .filter(|(_, faces, edges)| !faces.is_empty() || !edges.is_empty())
        .map(|(body, faces, edges)| {
            json!({"node":body.step,"structure":body.structure,"faces":faces,"edges":edges})
        })
        .collect()
}

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn strings(list: &Value) -> impl Iterator<Item = &str> {
    items(list).filter_map(Value::as_str)
}

fn structure(model: &Value) -> String {
    let mut digest = Sha256::new();
    let mut add = |values: &mut dyn Iterator<Item = u64>| {
        for value in values {
            digest.update(value.to_le_bytes());
        }
        digest.update(u64::MAX.to_le_bytes());
    };
    let number = |value: &Value| value.as_u64().unwrap_or(u64::MAX);
    for edge in items(&model["edges"]) {
        let collapsed = u64::from(edge["degenerate"].as_bool() == Some(true));
        add(&mut items(&edge["vertices"]).map(number).chain([collapsed]));
    }
    for wire in items(&model["loops"]) {
        add(&mut items(&wire["coedges"]).flat_map(|coedge| {
            let reversed = u64::from(coedge["reversed"].as_bool() == Some(true));
            [number(&coedge["edge"]), reversed]
        }));
    }
    for face in items(&model["faces"]) {
        add(&mut items(&face["holes"]).chain([&face["outer"]]).map(number));
    }
    let digest = digest.finalize();
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::brep_graph::report;
    use super::*;

    fn step(id: usize, mut node: Value) -> Value {
        node["id"] = json!(id);
        node["valueType"] = json!({"space":"d3","geometryKind":"solid-set","representation":"analytic-brep","evidence":{"tag":"representation-preserving"}});
        node
    }
    fn cube(id: usize, size: [u32; 3]) -> Value {
        step(id, json!({"kind":"box","size":size,"center":false}))
    }
    /// A plate, a rod moved to its middle, and the plate drilled by the rod.
    fn drilled(width: u32) -> Vec<Value> {
        vec![
            cube(0, [width, 20, 5]),
            step(
                1,
                json!({"kind":"cylinder-analytic","height":9,"radiusBottom":3,"radiusTop":3,"center":false}),
            ),
            step(
                2,
                json!({"kind":"transform","input":1,"matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 10,10,-2,1]}),
            ),
            step(
                3,
                json!({"kind":"boolean","operation":"difference","inputs":[0,2]}),
            ),
        ]
    }
    fn run(nodes: Vec<Value>, output: usize) -> Value {
        let report =
            report(json!({"maxNodes":16,"maxBytes":4_000_000,"nodes":nodes,"outputs":[output]}));
        assert_eq!(report["tag"].as_str(), Some("committed"), "{report}");
        report
    }

    #[test]
    fn a_cube_keeps_its_places_when_it_grows() {
        let [small, large] = [[4, 5, 6], [4, 9, 6]].map(|size| run(vec![cube(0, size)], 0));
        let [before, after] = [&small, &large].map(|report| &report["construction"][0][0]);
        assert_eq!(before["node"].as_u64(), Some(0));
        assert_eq!(before["structure"], after["structure"]);
        for (part, count) in [("faces", 6), ("edges", 12)] {
            let names = |body: &Value| -> Vec<String> {
                let listed = items(&body[part]).enumerate();
                listed
                    .map(|(place, entry)| {
                        assert_eq!(entry[0].as_u64(), Some(place as u64));
                        entry[1].as_str().unwrap().to_owned()
                    })
                    .collect()
            };
            assert_eq!(names(before).len(), count);
            assert_ne!(names(before), names(after));
            let model = &small["outcomes"][0]["geometry"]["model"];
            assert_eq!(json!(names(before)), model["topologyIds"][part]);
        }
    }

    #[test]
    fn a_drilled_plate_remembers_both_bodies_it_is_made_of() {
        let report = run(drilled(30), 3);
        let construction = report["construction"][0].as_array().unwrap();
        let steps: Vec<_> = construction
            .iter()
            .map(|body| body["node"].as_u64().unwrap())
            .collect();
        // The move of the rod is no step of its own: a moved body keeps its names.
        assert_eq!(steps, [0, 1]);
        assert_eq!(construction[0]["faces"].as_array().unwrap().len(), 6);
        // Of the rod only its wall is left in the plate, not its ends.
        let wall = construction[1]["faces"].as_array().unwrap();
        assert!(!wall.is_empty() && wall.len() < 6, "{wall:?}");
        assert_ne!(construction[0]["structure"], construction[1]["structure"]);
    }

    #[test]
    fn an_empty_result_has_no_origins() {
        let nodes = vec![
            cube(0, [1, 1, 1]),
            step(
                1,
                json!({"kind":"boolean","operation":"difference","inputs":[0,0]}),
            ),
        ];
        let report = run(nodes, 1);
        assert_eq!(report["outcomes"][0]["tag"].as_str(), Some("empty"));
        assert_eq!(report["construction"], json!([[]]));
    }
}
