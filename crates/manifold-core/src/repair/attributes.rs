//! Vertex attributes (normals, UV) and face ids across a repair.
//!
//! A render mesh repeats a vertex wherever its attributes jump: at a sharp edge or a UV seam. Repair
//! must weld those copies, or every seam would count as a hole, but the attributes have to survive.
//! So the repaired mesh keeps its welded topology, and the attributes are read back per triangle
//! corner from the triangle it came from.

use super::RepairOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttributeError {
    /// The attribute, index or face id buffer does not match the mesh that was repaired.
    WrongLength,
    /// An attribute or tolerance is not finite, or the tolerance is negative.
    NotFinite,
    /// The normal does not fit into one vertex record.
    NormalOutsideRecord,
}

impl std::fmt::Display for AttributeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::WrongLength => "The attributes do not match the mesh",
            Self::NotFinite => "Attributes must be finite and the tolerance not negative",
            Self::NormalOutsideRecord => "The normal does not fit into the attribute record",
        })
    }
}
impl std::error::Error for AttributeError {}

/// Attributes of the mesh before the repair, one record per vertex.
#[derive(Debug, Clone, Copy)]
pub struct VertexAttributes<'a> {
    pub values: &'a [f64],
    /// Record used at triangles that hole filling added; its length is the record length.
    pub fill: &'a [f64],
    /// Where a normal starts in the record. It is negated when the repair flips its triangle.
    pub normal_at: Option<usize>,
    /// Records of one vertex join when no value differs by more than this.
    pub tolerance: f64,
}

/// The repaired mesh with a vertex repeated only where its attributes differ.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributedMesh {
    pub positions: Vec<f64>,
    pub indices: Vec<usize>,
    pub attributes: Vec<f64>,
    /// Vertex of [`RepairOutcome::positions`] behind every vertex here; it joins the seams again.
    pub welded_vertices: Vec<usize>,
}

impl RepairOutcome {
    /// Carry vertex attributes over the repair. `source_indices` are the indices given to the repair.
    pub fn carry_attributes(
        &self,
        source_indices: &[usize],
        attributes: VertexAttributes<'_>,
    ) -> Result<AttributedMesh, AttributeError> {
        let VertexAttributes { values, fill, normal_at, tolerance } = attributes;
        let stride = fill.len();
        let triangles_fit = self.source_triangles.iter().flatten().all(|&t| 3 * t + 3 <= source_indices.len());
        let vertices_fit = source_indices.iter().all(|&v| v < self.vertex_remap.len());
        if stride == 0 || values.len() != stride * self.vertex_remap.len() || !triangles_fit || !vertices_fit {
            return Err(AttributeError::WrongLength);
        }
        if normal_at.is_some_and(|at| at.checked_add(3).is_none_or(|end| end > stride)) {
            return Err(AttributeError::NormalOutsideRecord);
        }
        if !(tolerance >= 0.0 && tolerance.is_finite()) || values.iter().chain(fill).any(|v| !v.is_finite()) {
            return Err(AttributeError::NotFinite);
        }
        let mut out = AttributedMesh {
            positions: Vec::with_capacity(self.positions.len()),
            indices: Vec::with_capacity(self.indices.len()),
            attributes: Vec::new(),
            welded_vertices: Vec::new(),
        };
        // Vertices made so far for every welded vertex.
        let mut copies: Vec<Vec<usize>> = vec![Vec::new(); self.positions.len() / 3];
        let mut record = vec![0.0; stride];
        for (id, triangle) in self.indices.as_chunks::<3>().0.iter().enumerate() {
            let corners = self.source_triangles[id].map(|t| self.source_corners(triangle, &source_indices[3 * t..3 * t + 3]));
            for (k, &vertex) in triangle.iter().enumerate() {
                match corners {
                    Some((source, flipped)) => {
                        record.copy_from_slice(&values[stride * source[k]..stride * (source[k] + 1)]);
                        if let (true, Some(at)) = (flipped, normal_at) {
                            record[at..at + 3].iter_mut().for_each(|v| *v = -*v);
                        }
                    }
                    None => record.copy_from_slice(fill),
                }
                let same = |&copy: &usize| {
                    let known = &out.attributes[stride * copy..stride * (copy + 1)];
                    known.iter().zip(&record).all(|(a, b)| (a - b).abs() <= tolerance)
                };
                let found = copies[vertex].iter().copied().find(same);
                let index = found.unwrap_or_else(|| {
                    let index = out.welded_vertices.len();
                    copies[vertex].push(index);
                    out.welded_vertices.push(vertex);
                    out.positions.extend_from_slice(&self.positions[3 * vertex..3 * vertex + 3]);
                    out.attributes.extend_from_slice(&record);
                    index
                });
                out.indices.push(index);
            }
        }
        Ok(out)
    }

    /// Carry one id per triangle over the repair; triangles added by hole filling get `fill`.
    pub fn carry_face_ids(&self, face_ids: &[u32], fill: u32) -> Result<Vec<u32>, AttributeError> {
        self.source_triangles
            .iter()
            .map(|source| match source {
                Some(t) => face_ids.get(*t).copied().ok_or(AttributeError::WrongLength),
                None => Ok(fill),
            })
            .collect()
    }

    /// Input vertex behind each corner of an output triangle, and whether the repair flipped it.
    ///
    /// Splitting gives a vertex new copies without a remap entry, so corners are matched by position:
    /// a copy has the position of its original, and welded vertices all differ in position.
    fn source_corners(&self, triangle: &[usize; 3], source: &[usize]) -> ([usize; 3], bool) {
        let bits = |v: usize| -> [u64; 3] { std::array::from_fn(|k| self.positions[3 * v + k].to_bits()) };
        let place = |v: usize| {
            let at = bits(triangle[v]);
            (0..3).find(|&k| self.vertex_remap[source[k]].is_some_and(|w| w == triangle[v] || bits(w) == at))
        };
        // A triangle that lives through the repair keeps its three places; the corner order is a safe default.
        let slots = [0, 1, 2].map(|v| place(v).unwrap_or(v));
        (slots.map(|k| source[k]), (slots[0] + 1) % 3 != slots[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repair::{RepairMode, repair, repair_with_mode};

    /// A box as a renderer stores it: four vertices with one normal on each of the six sides.
    fn render_box() -> (Vec<f64>, Vec<usize>, Vec<f64>) {
        let (mut positions, mut indices, mut normals) = (Vec::new(), Vec::new(), Vec::new());
        for axis in 0..3 {
            for side in [0.0, 1.0] {
                let first = positions.len() / 3;
                for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let mut p = [side; 3];
                    p[(axis + 1) % 3] = u;
                    p[(axis + 2) % 3] = v;
                    positions.extend(p);
                    let mut n = [0.0; 3];
                    n[axis] = 2.0 * side - 1.0;
                    normals.extend(n);
                }
                let order = if side > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                indices.extend(order.map(|k| first + k));
            }
        }
        (positions, indices, normals)
    }
    fn normals(values: &[f64]) -> VertexAttributes<'_> {
        VertexAttributes { values, fill: &[0.0; 3], normal_at: Some(0), tolerance: 1e-9 }
    }
    /// The carried normal of every corner points along the normal of its triangle.
    fn assert_normals_match(mesh: &AttributedMesh, triangles: std::ops::Range<usize>) {
        for t in mesh.indices.as_chunks::<3>().0[triangles].iter() {
            let p = t.map(|v| [mesh.positions[3 * v], mesh.positions[3 * v + 1], mesh.positions[3 * v + 2]]);
            let e = |k: usize| -> [f64; 3] { std::array::from_fn(|i| p[k][i] - p[0][i]) };
            let (a, b) = (e(1), e(2));
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            for &v in t {
                assert_eq!(&mesh.attributes[3 * v..3 * v + 3], &n);
            }
        }
    }

    #[test]
    fn a_render_box_becomes_closed_and_keeps_its_hard_edges() {
        let (p, t, n) = render_box();
        assert!(!crate::check(&p, &t).is_manifold());
        let repaired = repair(&p, &t, 0.0);
        assert!(repaired.is_manifold());
        assert_eq!(repaired.positions.len(), 24);
        let mesh = repaired.carry_attributes(&t, normals(&n)).unwrap();
        assert_eq!(mesh.welded_vertices.len(), 24);
        assert_normals_match(&mesh, 0..12);
        let joined: Vec<usize> = mesh.indices.iter().map(|&v| mesh.welded_vertices[v]).collect();
        assert_eq!(joined, repaired.indices);
    }

    #[test]
    fn equal_records_share_a_vertex() {
        let (p, t, _) = render_box();
        let repaired = repair(&p, &t, 0.0);
        let shades: Vec<f64> = (0..24).map(|v| 0.5 + 1e-6 * v as f64).collect();
        let count = |tolerance| {
            let attributes = VertexAttributes { values: &shades, fill: &[0.0], normal_at: None, tolerance };
            repaired.carry_attributes(&t, attributes).unwrap().welded_vertices.len()
        };
        assert_eq!((count(1e-3), count(0.0)), (8, 24));
    }

    #[test]
    fn a_flipped_triangle_turns_its_normals() {
        let (p, mut t, mut n) = render_box();
        // The last side is stored inside out, with normals that agree with its wrong order.
        t[30..].as_chunks_mut::<3>().0.iter_mut().for_each(|t| t.swap(1, 2));
        n[60..].iter_mut().for_each(|v| *v = -*v);
        let repaired = repair(&p, &t, 0.0);
        assert!(repaired.report.flipped_triangles > 0 && repaired.is_manifold());
        assert_normals_match(&repaired.carry_attributes(&t, normals(&n)).unwrap(), 0..12);
    }

    #[test]
    fn filled_triangles_take_the_fill_record_and_id() {
        let (p, t, n) = render_box();
        let open = &t[..30];
        let repaired = repair_with_mode(&p, open, 0.0, RepairMode::Full);
        assert!(repaired.is_manifold());
        let ids: Vec<u32> = (0..10).map(|t| t / 2).collect();
        assert_eq!(repaired.carry_face_ids(&ids, 99).unwrap(), [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 99, 99]);
        assert_eq!(repaired.carry_face_ids(&ids[..4], 99), Err(AttributeError::WrongLength));
        let mesh = repaired.carry_attributes(open, normals(&n)).unwrap();
        assert_normals_match(&mesh, 0..10);
        for &v in &mesh.indices[30..] {
            assert_eq!(&mesh.attributes[3 * v..3 * v + 3], &[0.0; 3]);
        }
    }

    #[test]
    fn split_vertices_keep_their_attributes() {
        // Two boxes that share one corner: the pinched vertex gets a second copy.
        let (mut p, mut t, mut n) = render_box();
        let (q, u, m) = render_box();
        p.extend(q.iter().map(|v| v + 1.0));
        t.extend(u.iter().map(|v| v + 24));
        n.extend(m);
        let repaired = repair_with_mode(&p, &t, 0.0, RepairMode::Full);
        assert!(repaired.report.split_vertices > 0 && repaired.is_manifold());
        assert_normals_match(&repaired.carry_attributes(&t, normals(&n)).unwrap(), 0..24);
    }

    #[test]
    fn mismatched_buffers_are_refused() {
        let (p, t, n) = render_box();
        let repaired = repair(&p, &t, 0.0);
        let refused = |attributes| repaired.carry_attributes(&t, attributes).unwrap_err();
        assert_eq!(refused(normals(&n[3..])), AttributeError::WrongLength);
        assert_eq!(refused(VertexAttributes { normal_at: Some(1), ..normals(&n) }), AttributeError::NormalOutsideRecord);
        assert_eq!(refused(VertexAttributes { tolerance: f64::NAN, ..normals(&n) }), AttributeError::NotFinite);
        assert_eq!(repaired.carry_attributes(&t[3..], normals(&n)), Err(AttributeError::WrongLength));
    }
}
