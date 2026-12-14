//! Vertex insertion/removal with stable owner identities and per-face clocks.
//! The topological operation alone never authorizes a replacement curve.
use crate::{Coedge, Model, TopoId, TopologyLineageRecord};
use nurbs_core::{
    Error, Result,
    curve::Curve,
    curve_partition_agreement::concatenate::{self, Input},
};

fn refused(message: &str) -> Error {
    Error::new("BREP_EULER_UNSUPPORTED", message)
}
fn validate(m: &Model) -> Result<()> {
    m.validate()?;
    m.validate_continuous(1_000_000)?;
    Ok(())
}
fn tolerance(m: &Model, id: TopoId) -> f64 {
    m.1.local_tolerances_mm
        .get(&id)
        .copied()
        .unwrap_or(m.tolerance_mm)
        .min(m.tolerance_mm)
}

fn finish(
    source: &Model,
    mut m: Model,
    parents: Vec<TopoId>,
    children: Vec<TopoId>,
) -> Result<Model> {
    let operation = if parents.len() == 1 { "split" } else { "merge" };
    let relation = TopologyLineageRecord {
        operation: operation.into(),
        entity_kind: "edge".into(),
        parents,
        children,
    };
    m.1.lineage.push(relation.clone());
    m.refresh_change_set(&[source]);
    if !m.1.lineage.contains(&relation) || !m.persistent_naming_complete() {
        return Err(refused(
            "The new edge relation needs complete acyclic history",
        ));
    }
    validate(&m)?;
    Ok(m)
}

/// MEV at a native parameter. Preserve the identities of the unchanged
/// faces, loops, solids and outer vertices, including imported authored IDs.
pub fn insert_edge_vertex(source: &Model, edge: usize, parameter: f64) -> Result<Model> {
    validate(source)?;
    let (mut m, _) = super::split_edge(source, edge, parameter)?;
    let parent = source.1.edges[edge];
    let fresh = |id: TopoId, role: &str| {
        TopoId::derive(
            id.kind(),
            "insert-edge-vertex",
            &parent.to_string(),
            role,
            id.to_string().as_bytes(),
        )
    };
    let a = fresh(m.1.edges[edge], "first");
    let b = fresh(m.1.edges[source.edges.len()], "second");
    let v = fresh(m.1.vertices[source.vertices.len()], "vertex");
    m.1 = source.1.clone();
    m.1.edges[edge] = a;
    m.1.edges.push(b);
    m.1.vertices.push(v);
    if let Some(tol) = m.1.local_tolerances_mm.remove(&parent) {
        for id in [a, b, v] {
            m.1.local_tolerances_mm.insert(id, tol);
        }
    }
    if m.1.sewed_edges.remove(&parent) {
        m.1.sewed_edges.extend([a, b]);
    }
    finish(source, m, vec![parent], vec![a, b])
}

fn whole_use(m: &Model, c: &Coedge) -> Result<Curve> {
    let Some(trim) = c.trim() else {
        return Ok(c.pcurve.clone());
    };
    // A diagnostic subinterval on the 3D curve is not an authorization
    // to discard its remainder or reinterpret just one periodic winding.
    if trim.curve_parameter != m.edges[c.edge].curve.domain()
        || trim.periodic_lift != [[0; 2]; 2]
        || c.pcurve.periodic
    {
        return Err(refused(
            "Joining requires whole edges with unwrapped owner intervals",
        ));
    }
    let [a, b] = trim.pcurve_parameter;
    let part = c.pcurve.trim(a.min(b), a.max(b))?;
    if a > b { part.reverse() } else { Ok(part) }
}

fn concat(a: &Curve, ra: bool, b: &Curve, rb: bool, tol: f64) -> Result<Curve> {
    let parts = [
        Input {
            curve: a,
            reversed: ra,
        },
        Input {
            curve: b,
            reversed: rb,
        },
    ];
    Ok(concatenate::concatenate(&parts, false, tol, 100_000)?
        .curve()
        .clone())
}

/// KEV. The surviving 3D curve and every owning pcurve receive the same
/// two unit intervals, reversed in traversal order where required. Corners
/// remain explicit interior knots. No smoothing or tolerance growth occurs.
pub fn remove_edge_vertex(source: &Model, edge: usize, vertex: usize) -> Result<Model> {
    validate(source)?;
    let removed = source
        .edges
        .get(edge)
        .filter(|e| !e.degenerate && e.vertices.contains(&vertex))
        .ok_or_else(|| refused("Select an incident regular edge and vertex"))?;
    let mut incident = source
        .edges
        .iter()
        .enumerate()
        .filter(|(i, e)| *i != edge && e.vertices.contains(&vertex));
    let Some((survivor, keep)) = incident
        .next()
        .filter(|(_, e)| !e.degenerate && incident.next().is_none())
    else {
        return Err(refused("Only a degree-two vertex can be dissolved"));
    };
    let mut parents = vec![source.1.edges[edge], source.1.edges[survivor]];
    parents.sort_unstable();
    let tol = tolerance(source, parents[0]).min(tolerance(source, parents[1]));
    let curve = if keep.vertices[0] == vertex {
        concat(
            &removed.curve,
            removed.vertices[0] == vertex,
            &keep.curve,
            false,
            tol,
        )?
    } else {
        concat(
            &keep.curve,
            false,
            &removed.curve,
            removed.vertices[1] == vertex,
            tol,
        )?
    };
    let topology = source
        .0
        .kill_edge_vertex_mapped(edge, vertex, curve, |_, [a, b]| {
            let a = whole_use(source, a)?;
            let b = whole_use(source, b)?;
            concat(&a, false, &b, false, 1e-10)
        })?;
    let mut m = Model(topology, source.1.clone());
    let occurrence = format!("{}/{}", parents[0], parents[1]);
    let id = TopoId::derive(
        parents[0].kind(),
        "remove-edge-vertex",
        &occurrence,
        "edge",
        source.1.vertices[vertex].to_string().as_bytes(),
    );
    m.1.edges[survivor] = id;
    m.1.edges.remove(edge);
    let v = m.1.vertices.remove(vertex);
    m.1.local_tolerances_mm.remove(&v);
    if parents
        .iter()
        .any(|k| m.1.local_tolerances_mm.contains_key(k))
    {
        m.1.local_tolerances_mm.insert(id, tol);
    }
    for &k in &parents {
        m.1.local_tolerances_mm.remove(&k);
        if m.1.sewed_edges.remove(&k) {
            m.1.sewed_edges.insert(id);
        }
    }
    finish(source, m, parents, vec![id])
}
