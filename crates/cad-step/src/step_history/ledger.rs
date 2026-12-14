//! A compact, ordered change set. A bare ID encodes exactly one canonical
//! source node. Every other change retains its provenance, role and anchor.
use super::{Result, refuse};
use brep_core::{
    ChangeKind, ChangeProvenance, ChangeSet, Model, TopoId, TopoKind, TopologyChange,
    TopologyLineageRecord,
};
use std::collections::{BTreeMap, BTreeSet};
use value_codec::{Serialize, Value as Json};

const RECORD_LIMIT: usize = 65_536;
pub(super) const BYTE_LIMIT: usize = 1024 * 1024;

fn ordinary(c: &TopologyChange) -> bool {
    c.kind == ChangeKind::Generated
        && c.parents.is_empty()
        && c.children.len() == 1
        && c.children[0].kind() == c.topo_kind
        && c.provenance.operation == "authored-geometry"
        && c.provenance.operand.is_none()
        && c.provenance.occurrence == c.children[0].to_string()
        && c.role == c.topo_kind.as_str()
        && c.anchor.is_none()
}

fn generated(id: TopoId) -> TopologyChange {
    TopologyChange {
        kind: ChangeKind::Generated,
        topo_kind: id.kind(),
        parents: Vec::new(),
        children: vec![id],
        provenance: ChangeProvenance {
            operation: "authored-geometry".into(),
            operand: None,
            occurrence: id.to_string(),
        },
        role: id.kind().as_str().into(),
        anchor: None,
    }
}

pub(super) fn has_history(model: &Model) -> bool {
    let ids = &model.1;
    !ids.lineage.is_empty()
        || ids.change_set.nodes.len()
            != ids.vertices.len()
                + ids.edges.len()
                + ids.loops.len()
                + ids.faces.len()
                + ids.shells.len()
                + ids.bodies.len()
        || ids.change_set.changes.iter().any(|c| !ordinary(c))
}

fn endpoints(changes: &[TopologyChange]) -> BTreeMap<TopoId, TopoKind> {
    changes
        .iter()
        .flat_map(|c| c.parents.iter().chain(&c.children))
        .map(|&id| (id, id.kind()))
        .collect()
}

fn check_lineage(lineage: &[TopologyLineageRecord], graph: &ChangeSet) -> Result<()> {
    for r in lineage {
        let kind =
            TopoKind::parse(&r.entity_kind).ok_or_else(|| refuse("Unknown STEP lineage kind"))?;
        if r.operation.is_empty()
            || (r.parents.is_empty() && r.children.is_empty())
            || r.parents
                .iter()
                .chain(&r.children)
                .any(|id| graph.nodes.get(id) != Some(&kind))
        {
            return Err(refuse("Invalid or detached STEP lineage endpoint"));
        }
    }
    Ok(())
}

/// Large or incomplete annotations must not make a geometrically valid
/// export impossible. The writer reports that loss explicitly.
pub(super) fn encode(model: &Model) -> Result<Option<String>> {
    let graph = &model.1.change_set;
    let lineage = &model.1.lineage;
    if graph.nodes.len() > RECORD_LIMIT
        || graph.changes.len() > RECORD_LIMIT
        || lineage.len() > RECORD_LIMIT
        || check_lineage(lineage, graph).is_err()
        || !model.persistent_naming_complete()
    {
        return Ok(None);
    }
    let used = endpoints(&graph.changes);
    let other: Vec<_> = graph
        .nodes
        .keys()
        .filter(|id| !used.contains_key(*id))
        .copied()
        .collect();
    let items = graph
        .changes
        .iter()
        .map(|change| {
            if ordinary(change) {
                change.children[0].to_value()
            } else {
                change.to_value()
            }
        })
        .collect();
    let content = Json::Array(vec![
        lineage.to_value(),
        other.to_value(),
        Json::Array(items),
    ]);
    let bytes =
        value_codec::to_string(&content).map_err(|_| refuse("STEP history encoding failed"))?;
    Ok((bytes.len() <= BYTE_LIMIT).then_some(bytes))
}

fn parse<T: for<'de> value_codec::Deserialize<'de>>(value: Json) -> Result<T> {
    value_codec::from_value(value).map_err(|_| refuse("Invalid typed STEP history value"))
}

pub(super) fn restore(data: &str, model: &mut Model) -> Result<()> {
    let [lineage, extras, changes]: [Json; 3] =
        value_codec::from_str_strict(data).map_err(|_| refuse("Malformed STEP history"))?;
    let lineage: Vec<TopologyLineageRecord> = parse(lineage)?;
    let extras: Vec<TopoId> = parse(extras)?;
    let changes: Vec<Json> = parse(changes)?;
    if lineage.len() > RECORD_LIMIT || extras.len() > RECORD_LIMIT || changes.len() > RECORD_LIMIT {
        return Err(refuse("STEP history exceeds the change budget"));
    }
    let changes = changes
        .into_iter()
        .map(|v| match v {
            Json::String(s) => TopoId::parse(&s).map(generated).map_err(refuse),
            other => parse(other),
        })
        .collect::<Result<Vec<_>>>()?;
    let mut nodes = endpoints(&changes);
    for id in extras {
        if nodes.insert(id, id.kind()).is_some() {
            return Err(refuse("Duplicate node in STEP history"));
        }
    }
    if nodes.len() > RECORD_LIMIT {
        return Err(refuse("STEP history exceeds the node budget"));
    }
    let graph = ChangeSet { nodes, changes };
    graph
        .validate()
        .map_err(|_| refuse("Invalid or cyclic STEP change set"))?;
    check_lineage(&lineage, &graph)?;
    let produced: BTreeSet<_> = graph
        .changes
        .iter()
        .flat_map(|c| c.children.iter().copied())
        .collect();
    if model
        .1
        .change_set
        .nodes
        .keys()
        .any(|id| !produced.contains(id))
    {
        return Err(refuse("STEP history omits a current entity"));
    }
    model.1.lineage = lineage;
    model.1.change_set = graph;
    Ok(())
}
