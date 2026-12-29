//! The change set of a model: inherited changes, new lineage and authored
//! entities.
use super::*;
use std::collections::{HashMap, HashSet};

/// Children of every entity, to refuse a change that would close a circle.
#[derive(Default)]
struct Descent(HashMap<TopoId, Vec<TopoId>>);

impl Descent {
    /// Adds a change unless one of its parents already descends from one of
    /// its children.
    fn add(&mut self, change: &TopologyChange) -> bool {
        if change
            .children
            .iter()
            .any(|&child| self.returns(child, change))
        {
            return false;
        }
        self.record(change);
        true
    }

    fn record(&mut self, change: &TopologyChange) {
        for &parent in &change.parents {
            let children = change.children.iter().filter(|&&child| child != parent);
            self.0.entry(parent).or_default().extend(children);
        }
    }

    fn returns(&self, start: TopoId, change: &TopologyChange) -> bool {
        let mut seen = HashSet::new();
        let mut open = vec![start];
        while let Some(id) = open.pop() {
            if id != start && change.parents.contains(&id) {
                return true;
            }
            let mut follow = |next: TopoId| {
                if seen.insert(next) {
                    open.push(next);
                }
            };
            for &next in self.0.get(&id).into_iter().flatten() {
                follow(next);
            }
            if change.parents.contains(&id) {
                for &next in change.children.iter().filter(|&&next| next != id) {
                    follow(next);
                }
            }
        }
        false
    }
}

fn lineage_change(record: &TopologyLineageRecord) -> Option<TopologyChange> {
    let topo_kind = TopoKind::parse(&record.entity_kind)?;
    let kind = match record.operation.as_str() {
        "split" => ChangeKind::Split,
        "merge" => ChangeKind::Merge,
        "persist" if record.parents == record.children => ChangeKind::Persisted,
        "persist" => ChangeKind::Modified,
        _ => return None,
    };
    Some(TopologyChange {
        kind,
        topo_kind,
        parents: record.parents.clone(),
        children: record.children.clone(),
        provenance: ChangeProvenance {
            operation: record.operation.clone(),
            operand: None,
            occurrence: record
                .parents
                .first()
                .or(record.children.first())
                .map(ToString::to_string)
                .unwrap_or_else(|| "unknown".into()),
        },
        role: topo_kind.as_str().into(),
        anchor: None,
    })
}

fn generated(kind: TopoKind, id: TopoId) -> TopologyChange {
    TopologyChange {
        kind: ChangeKind::Generated,
        topo_kind: kind,
        parents: vec![],
        children: vec![id],
        provenance: ChangeProvenance {
            operation: "authored-geometry".into(),
            operand: None,
            occurrence: id.to_string(),
        },
        role: kind.as_str().into(),
        anchor: None,
    }
}

impl Model {
    pub(crate) fn refresh_change_set(&mut self, sources: &[&Model]) {
        let mut change_set = ChangeSet::default();
        let mut inherited = HashSet::new();
        let mut descent = Descent::default();
        for (order, source) in sources.iter().enumerate() {
            let set = &source.1.change_set;
            change_set
                .nodes
                .extend(set.nodes.iter().map(|(id, kind)| (*id, *kind)));
            for change in &set.changes {
                if inherited.contains(change) {
                    continue;
                }
                // Each history is in order by itself. Two of them may name the same pair
                // in opposite order, when one body returned to an identity the other left.
                if order == 0 {
                    descent.record(change);
                } else if !descent.add(change) {
                    continue;
                }
                inherited.insert(change);
                change_set.changes.push(change.clone());
            }
        }
        for (kind, ids) in self.identity_groups() {
            for id in ids {
                change_set.nodes.insert(*id, kind);
            }
        }
        let mut lineage = Vec::new();
        let mut added = HashSet::new();
        let mut seen = HashSet::new();
        for record in std::mem::take(&mut self.1.lineage) {
            // One relation may be recorded by several steps of an operation.
            if !seen.insert(record.clone()) {
                continue;
            }
            if let Some(kind) = TopoKind::parse(&record.entity_kind) {
                for id in record.parents.iter().chain(&record.children) {
                    change_set.nodes.insert(*id, kind);
                }
            }
            let Some(change) = lineage_change(&record) else {
                continue;
            };
            if inherited.contains(&change) || added.contains(&change) {
                lineage.push(record);
            } else if descent.add(&change) {
                // A rebuild may return to an already persistent authored
                // identity. Reusing that node is persistence, not a new
                // backwards lineage edge, and such a change is left out.
                added.insert(change.clone());
                change_set.changes.push(change);
                lineage.push(record);
            }
        }
        self.1.lineage = lineage;
        let referenced: HashSet<_> = change_set
            .changes
            .iter()
            .flat_map(|change| change.children.iter().copied())
            .collect();
        for (kind, ids) in self.identity_groups() {
            for id in ids.iter().filter(|id| !referenced.contains(id)) {
                change_set.changes.push(generated(kind, *id));
            }
        }
        self.1.change_set = change_set;
    }
}
