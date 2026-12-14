use super::*;
impl<C: Clone, S: Clone, P: Clone> Model<C, S, P> {
    /// Split an edge at a new vertex (MEV), duplicating every face-local use.
    ///
    /// `first_curve` replaces the original edge curve and `second_curve` is the
    /// appended second half. Trimmed coedges are refused because their 3D and
    /// UV intervals require owner-specific splitting evidence.
    pub fn make_edge_vertex(
        &self,
        edge: usize,
        vertex: [f64; 3],
        first_curve: C,
        second_curve: C,
    ) -> Result<Self> {
        self.validate_topology()?;
        let original = self
            .edges
            .get(edge)
            .ok_or_else(|| euler_invalid("MEV references an unknown edge"))?;
        require_euler(!original.degenerate, "MEV cannot split a pole edge")?;
        require_euler(
            original.vertices[0] != original.vertices[1],
            "MEV requires an edge with distinct endpoints",
        )?;
        if self
            .loops
            .iter()
            .flat_map(|loop_| &loop_.coedges)
            .any(|coedge| coedge.edge == edge && coedge.trim().is_some())
        {
            return Err(euler_unsupported(
                "MEV of trimmed coedges requires explicit UV split parameters",
            ));
        }

        let mut next = self.clone();
        let new_vertex = next.vertices.len();
        let new_edge = next.edges.len();
        let end = next.edges[edge].vertices[1];
        next.vertices.push(Vertex { point: vertex });
        next.edges[edge].vertices[1] = new_vertex;
        next.edges[edge].curve = first_curve;
        next.edges.push(Edge {
            degenerate: false,
            vertices: [new_vertex, end],
            curve: second_curve,
        });
        for loop_ in &mut next.loops {
            let mut coedges = Vec::with_capacity(loop_.coedges.len() + 1);
            for coedge in loop_.coedges.drain(..) {
                if coedge.edge != edge {
                    coedges.push(coedge);
                    continue;
                }
                let second = Coedge::new(new_edge, coedge.reversed, coedge.pcurve.clone());
                if coedge.reversed {
                    coedges.push(second);
                    coedges.push(coedge);
                } else {
                    coedges.push(coedge);
                    coedges.push(second);
                }
            }
            loop_.coedges = coedges;
        }
        next.validate_topology()?;
        Ok(next)
    }

    /// Merge the two edges at a degree-two vertex and remove that vertex (KEV).
    /// This is the inverse of MEV when `merged_curve` restores the original curve.
    pub fn kill_edge_vertex(&self, edge: usize, vertex: usize, merged_curve: C) -> Result<Self> {
        self.kill_edge_vertex_mapped(edge, vertex, merged_curve, |_, [a, b]| {
            if a.trim().is_some() || b.trim().is_some() {
                return Err(euler_unsupported(
                    "KEV of trimmed coedges requires explicit merged UV parameters",
                ));
            }
            Ok(if a.edge == edge { b } else { a }.pcurve.clone())
        })
    }

    /// KEV with owner-specific geometry. `mapped` is called for each pair
    /// in traversal order. Its result replaces both uses with one full pcurve.
    /// The survivor retains its original world orientation at the kept end.
    pub fn kill_edge_vertex_mapped(
        &self,
        edge: usize,
        vertex: usize,
        merged_curve: C,
        mut mapped: impl FnMut(usize, [&Coedge<P>; 2]) -> Result<P>,
    ) -> Result<Self> {
        self.validate_topology()?;
        let removed = self
            .edges
            .get(edge)
            .ok_or_else(|| euler_invalid("KEV references an unknown edge"))?;
        require_euler(!removed.degenerate, "KEV cannot remove a pole edge")?;
        require_euler(
            removed.vertices.contains(&vertex),
            "KEV vertex is not incident to the removed edge",
        )?;
        let incident: Vec<usize> = self
            .edges
            .iter()
            .enumerate()
            .filter_map(|(index, candidate)| {
                (!candidate.degenerate && candidate.vertices.contains(&vertex)).then_some(index)
            })
            .collect();
        require_euler(
            incident.len() == 2 && incident.contains(&edge),
            "KEV requires a vertex of degree two",
        )?;
        let Some(&survivor_edge) = incident.iter().find(|&&index| index != edge) else {
            return Err(euler_invalid("KEV requires a vertex of degree two"));
        };
        let survivor_vertex = self.edges[survivor_edge].vertices
            [usize::from(self.edges[survivor_edge].vertices[0] == vertex)];
        let removed_other = removed.vertices[usize::from(removed.vertices[0] == vertex)];
        require_euler(
            survivor_vertex != removed_other
                && survivor_vertex != vertex
                && removed_other != vertex,
            "KEV cannot merge a closed or repeated edge",
        )?;
        require_euler(
            !self
                .edges
                .iter()
                .any(|e| e.degenerate && e.vertices.contains(&vertex)),
            "KEV cannot remove a vertex of a pole edge",
        )?;
        let mut next = self.clone();
        let mut count = 0;
        for (wire, original) in self.loops.iter().enumerate() {
            let uses = &original.coedges;
            let mut consumed = std::collections::BTreeSet::new();
            let mut out = Vec::with_capacity(uses.len());
            for (i, c) in uses.iter().enumerate() {
                if c.edge == edge {
                    continue;
                }
                if c.edge != survivor_edge {
                    out.push(c.clone());
                    continue;
                }
                let before = coedge_start(self, survivor_edge, c.reversed) == vertex;
                let j = if before {
                    (i + uses.len() - 1) % uses.len()
                } else {
                    (i + 1) % uses.len()
                };
                require_euler(
                    uses[j].edge == edge && consumed.insert(j),
                    "KEV needs disjoint consecutive pairs on every owner",
                )?;
                let pair = if before { [&uses[j], c] } else { [c, &uses[j]] };
                out.push(Coedge::new(survivor_edge, c.reversed, mapped(wire, pair)?));
                count += 1;
            }
            require_euler(
                consumed.len() == uses.iter().filter(|c| c.edge == edge).count(),
                "KEV has an unpaired use of the removed edge",
            )?;
            next.loops[wire].coedges = out;
        }
        require_euler(count > 0, "KEV edge has no face use")?;
        next.edges[survivor_edge].vertices = self.edges[survivor_edge]
            .vertices
            .map(|i| if i == vertex { removed_other } else { i });
        next.edges[survivor_edge].curve = merged_curve;
        next.edges.remove(edge);
        next.vertices.remove(vertex);
        for edge_ in &mut next.edges {
            for endpoint in &mut edge_.vertices {
                if *endpoint > vertex {
                    *endpoint -= 1;
                }
            }
        }
        for coedge in next.loops.iter_mut().flat_map(|loop_| &mut loop_.coedges) {
            if coedge.edge > edge {
                coedge.edge -= 1;
            }
        }
        next.validate_topology()?;
        Ok(next)
    }
}
