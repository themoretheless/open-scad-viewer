use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineBooleanBoundary {
    /// Directed exact boundary edges with interior seams removed.
    /// Junctions use identical coordinates; rings can meet at a vertex.
    pub edges_mm: Vec<[[Q; 3]; 2]>,
    pub exact_work: u64,
}

/// Extract the oriented boundary of a regularized planar Boolean result.
/// Partially shared cell edges cancel over their common subintervals.
pub fn boundary_of_exact_coplanar_planar_polyline_region_boolean(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanBoundary> {
    let (report, _) = planar_profile_boolean_boundary(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    Ok(report)
}

pub(super) fn planar_profile_boolean_boundary(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    max_exact_work: u64,
) -> Result<(ExactCoplanarPolylineBooleanBoundary, [usize; 2])> {
    let (report, [u, v]) = planar_profile_boolean_cells(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    let mut seams = BTreeMap::<[Q; 2], ([Q; 3], i32)>::new();
    let mut edges_mm = Vec::new();
    for cell in report.cells_mm {
        for (a, b) in cell.iter().zip(cell.iter().cycle().skip(1)) {
            let depth = u64::from((seams.len() + 2).ilog2()) + 1;
            spend(&mut remaining, 16 * depth)?;
            let start = seams
                .entry([a[u].clone(), a[v].clone()])
                .or_insert_with(|| (a.clone(), 0));
            if a[u] != b[u] {
                edges_mm.push([a.clone(), b.clone()]);
                continue;
            }
            // Accumulate signed edge multiplicity over the seam ordinate.
            // A descending edge starts at the upper endpoint.
            start.1 += 1;
            seams
                .entry([b[u].clone(), b[v].clone()])
                .or_insert_with(|| (b.clone(), 0))
                .1 -= 1;
        }
    }
    let mut previous: Option<[Q; 3]> = None;
    let mut winding = 0;
    for (_, (point, delta)) in seams {
        spend(&mut remaining, 8)?;
        if let Some(prior) = previous {
            if prior[u] != point[u] && winding != 0 {
                return Err(refuse("Unbalanced planar cell seam"));
            }
            match winding {
                0 => {}
                1 => edges_mm.push([prior, point.clone()]),
                -1 => edges_mm.push([point.clone(), prior]),
                _ => return Err(refuse("Overlapping planar cell seam edges")),
            }
        }
        winding += delta;
        previous = Some(point);
    }
    if winding != 0 {
        return Err(refuse("Unbalanced planar cell seam"));
    }
    Ok((
        ExactCoplanarPolylineBooleanBoundary {
            edges_mm,
            exact_work: max_exact_work - remaining,
        },
        [u, v],
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineBooleanBoundaryLoops {
    /// Directed walks with their initial vertex repeated at the end.
    /// Junction coordinates may be shared across walks.
    pub loops_mm: Vec<Vec<[Q; 3]>>,
    pub exact_work: u64,
}

/// Assemble the directed boundary of a regularized planar Boolean result.
/// At a junction, pair rays around the incident material sector.
pub fn loops_of_exact_coplanar_planar_polyline_region_boolean(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanBoundaryLoops> {
    let (report, [u, v]) = planar_profile_boolean_boundary(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    let edges = report.edges_mm;
    let mut outgoing = BTreeMap::<&[Q; 3], Vec<usize>>::new();
    let mut twice_area = Q::zero();
    for (index, [a, b]) in edges.iter().enumerate() {
        let depth = u64::from((outgoing.len() + 1).ilog2()) + 1;
        spend(&mut remaining, 16 + 8 * depth)?;
        twice_area += &a[u] * &b[v] - &a[v] * &b[u];
        outgoing.entry(a).or_default().push(index);
    }
    let positive = twice_area.is_positive();
    let mut successor = Vec::with_capacity(edges.len());
    let mut predecessor = vec![false; edges.len()];
    let lookup_cost = 8 * (u64::from((outgoing.len() + 1).ilog2()) + 1);
    for [start, end] in &edges {
        spend(&mut remaining, lookup_cost)?;
        let candidates = outgoing
            .get(end)
            .ok_or_else(|| refuse("Open Boolean boundary"))?;
        let reverse = [&start[u] - &end[u], &start[v] - &end[v]];
        let mut best: Option<([Q; 2], usize)> = None;
        for &index in candidates {
            spend(&mut remaining, 24)?;
            let tip = &edges[index][1];
            let ray = [&tip[u] - &end[u], &tip[v] - &end[v]];
            let cross = &reverse[0] * &ray[1] - &reverse[1] * &ray[0];
            let angle = [
                &reverse[0] * &ray[0] + &reverse[1] * &ray[1],
                if positive { -cross } else { cross },
            ];
            if best
                .as_ref()
                .is_none_or(|(current, _)| polar_angle_less(&angle, current))
            {
                best = Some((angle, index));
            }
        }
        let (_, next) = best.ok_or_else(|| refuse("Open Boolean boundary"))?;
        if std::mem::replace(&mut predecessor[next], true) {
            return Err(refuse("Ambiguous Boolean boundary junction"));
        }
        successor.push(next);
    }
    let mut visited = vec![false; edges.len()];
    let mut loops_mm = Vec::new();
    for start in 0..edges.len() {
        if visited[start] {
            continue;
        }
        let mut ring = vec![edges[start][0].clone()];
        let mut current = start;
        loop {
            spend(&mut remaining, 4)?;
            visited[current] = true;
            ring.push(edges[current][1].clone());
            current = successor[current];
            if current == start {
                break;
            }
        }
        loops_mm.push(ring);
    }
    Ok(ExactCoplanarPolylineBooleanBoundaryLoops {
        loops_mm,
        exact_work: max_exact_work - remaining,
    })
}

fn polar_angle_less(a: &[Q; 2], b: &[Q; 2]) -> bool {
    let lower = |[x, y]: &[Q; 2]| y.is_negative() || (y.is_zero() && x.is_negative());
    match lower(a).cmp(&lower(b)) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => (&a[0] * &b[1] - &a[1] * &b[0]).is_positive(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineBooleanMesh {
    pub vertices_mm: Vec<[Q; 3]>,
    /// Positively sized triangles, oriented like the first input profile.
    pub triangles: Vec<[usize; 3]>,
    pub exact_work: u64,
}

/// Build a conforming exact mesh for a regularized planar Boolean result.
/// Split every shared cell side at all incident vertices before triangulating.
pub fn triangulate_exact_coplanar_planar_polyline_region_boolean(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanMesh> {
    use std::ops::Bound::Excluded;

    let (report, [u, v]) = planar_profile_boolean_cells(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    let mut vertices_mm = Vec::new();
    let key = |point: &[Q; 3]| [point[u].clone(), point[v].clone()];
    let mut indices = BTreeMap::new();
    for point in report.cells_mm.iter().flatten() {
        let depth = u64::from((indices.len() + 1).ilog2()) + 1;
        spend(&mut remaining, 16 * depth)?;
        indices.entry(key(point)).or_insert_with(|| {
            let index = vertices_mm.len();
            vertices_mm.push(point.clone());
            index
        });
    }

    let lookup_cost = 16 * (u64::from((indices.len() + 1).ilog2()) + 1);
    let mut triangles = Vec::new();
    for cell in report.cells_mm {
        spend(&mut remaining, 24)?;
        let count = Q::from_integer(cell.len().into());
        let center =
            std::array::from_fn(|i| cell.iter().map(|point| &point[i]).sum::<Q>() / &count);
        let center_index = vertices_mm.len();
        vertices_mm.push(center);
        let mut ring = Vec::new();
        for (a, b) in cell.iter().zip(cell.iter().cycle().skip(1)) {
            spend(&mut remaining, lookup_cost)?;
            let start = key(a);
            let end = key(b);
            ring.push(indices[&start]);
            if a[u] != b[u] {
                continue;
            }
            spend(&mut remaining, lookup_cost)?;
            let forward = start < end;
            let (lo, hi) = if forward { (start, end) } else { (end, start) };
            let mut interior = indices.range((Excluded(lo), Excluded(hi)));
            while let Some((_, &index)) = if forward {
                interior.next()
            } else {
                interior.next_back()
            } {
                spend(&mut remaining, 4)?;
                ring.push(index);
            }
        }
        spend(&mut remaining, 4 * ring.len() as u64)?;
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            triangles.push([center_index, a, b]);
        }
    }
    Ok(ExactCoplanarPolylineBooleanMesh {
        vertices_mm,
        triangles,
        exact_work: max_exact_work - remaining,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCoplanarPolylineBooleanExtrusion {
    pub vertices_mm: Vec<[Q; 3]>,
    /// Outward-oriented triangles of the closed shell or shells.
    pub triangles: Vec<[usize; 3]>,
    pub volume_mm3: Q,
    pub exact_work: u64,
}

/// Extrude a regularized planar Boolean result along a rational vector.
/// Reject tangential sweeps of nonempty regions and point-pinched boundaries.
pub fn extrude_exact_coplanar_planar_polyline_region_boolean(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanExtrusion> {
    validate_point(sweep_mm)?;
    if sweep_mm.iter().all(Zero::is_zero) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Extrusion requires a nonzero vector",
        ));
    }
    let mesh = triangulate_exact_coplanar_planar_polyline_region_boolean(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - mesh.exact_work;
    let mut vertices_mm = mesh.vertices_mm;
    let vertex_count = vertices_mm.len();
    let mut edges = BTreeMap::<[usize; 2], i32>::new();
    let mut triangles = Vec::new();
    let mut twice_volume = Q::zero();
    for [a, b, c] in mesh.triangles {
        spend(&mut remaining, 32)?;
        let u = std::array::from_fn(|i| &vertices_mm[b][i] - &vertices_mm[a][i]);
        let v = std::array::from_fn(|i| &vertices_mm[c][i] - &vertices_mm[a][i]);
        let volume = super::super::determinant(&u, &v, sweep_mm);
        if volume.is_zero() {
            return Err(refuse("Extrusion vector lies in the profile plane"));
        }
        let [a, b, c] = if volume.is_positive() {
            [a, b, c]
        } else {
            [a, c, b]
        };
        twice_volume += volume.abs();
        triangles.push([a, c, b]);
        triangles.push([a + vertex_count, b + vertex_count, c + vertex_count]);
        for (from, to) in [(a, b), (b, c), (c, a)] {
            let depth = u64::from((edges.len() + 1).ilog2()) + 1;
            spend(&mut remaining, 8 * depth)?;
            *edges.entry([from.min(to), from.max(to)]).or_default() +=
                if from < to { 1 } else { -1 };
        }
    }
    spend(&mut remaining, 4 * vertex_count as u64)?;
    let mut boundary_degree = vec![0_u8; vertex_count];
    for ([a, b], winding) in edges {
        spend(&mut remaining, 8)?;
        let [a, b] = match winding {
            0 => continue,
            1 => [a, b],
            -1 => [b, a],
            _ => return Err(refuse("Invalid cap edge incidence")),
        };
        for index in [a, b] {
            boundary_degree[index] += 1;
            if boundary_degree[index] > 2 {
                return Err(refuse("Extrusion boundary is pinched at a vertex"));
            }
        }
        triangles.push([a, b, b + vertex_count]);
        triangles.push([a, b + vertex_count, a + vertex_count]);
    }
    if boundary_degree.contains(&1) {
        return Err(refuse("Extrusion boundary is open"));
    }
    for index in 0..vertex_count {
        spend(&mut remaining, 8)?;
        let lifted = std::array::from_fn(|i| &vertices_mm[index][i] + &sweep_mm[i]);
        vertices_mm.push(lifted);
    }
    Ok(ExactCoplanarPolylineBooleanExtrusion {
        vertices_mm,
        triangles,
        volume_mm3: twice_volume / Q::from_integer(2.into()),
        exact_work: max_exact_work - remaining,
    })
}

pub struct ExactCoplanarPolylineBooleanBrepExtrusion {
    pub solid: QualifiedClosedSolid,
    pub volume_mm3: Q,
    pub exact_work: u64,
}

/// Extrude a regularized planar Boolean profile into qualified planar B-rep
/// faces. Coordinates must be exactly representable by the model, and the
/// constructed solid must reproduce the exact swept volume.
pub fn extrude_exact_coplanar_polyline_boolean_brep(
    first_outer_mm: &[[Q; 3]],
    first_holes_mm: &[&[[Q; 3]]],
    second_outer_mm: &[[Q; 3]],
    second_holes_mm: &[&[[Q; 3]]],
    operation: CoplanarPolylineBoolean,
    sweep_mm: &[Q; 3],
    tolerance_mm: f64,
    policy: crate::closed_solid::AdmissionPolicy,
    max_exact_work: u64,
) -> Result<ExactCoplanarPolylineBooleanBrepExtrusion> {
    use crate::boolean::operations::{PlanarBoundary, model_from_trimmed_polygons};
    use num_traits::ToPrimitive;
    use std::collections::BTreeSet;

    if !tolerance_mm.is_finite() || tolerance_mm <= 0.0 {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "B-rep tolerance must be finite and positive",
        ));
    }
    validate_point(sweep_mm)?;
    let report = loops_of_exact_coplanar_planar_polyline_region_boolean(
        first_outer_mm,
        first_holes_mm,
        second_outer_mm,
        second_holes_mm,
        operation,
        max_exact_work,
    )?;
    let mut remaining = max_exact_work - report.exact_work;
    let mut vertices = BTreeSet::new();
    let mut rings = Vec::new();
    let mut net_volume = Q::zero();
    let mut normal = None;
    for mut ring in report.loops_mm {
        spend(&mut remaining, 8 * ring.len() as u64)?;
        ring.pop();
        let anchor = ring
            .iter()
            .enumerate()
            .min_by_key(|(_, point)| *point)
            .map(|(index, _)| index)
            .ok_or_else(|| refuse("Empty extrusion contour"))?;
        ring.rotate_left(anchor);
        ring.push(ring[0].clone());
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let simplified = simplify_exact_spatial_polyline(&ring, remaining)?;
        remaining -= simplified.exact_work;
        let ring = simplified.points_mm;
        if remaining == 0 {
            return Err(super::super::work_exhausted());
        }
        let area = exact_planar_spatial_polyline_area(&ring, remaining)?;
        remaining -= area.exact_work;
        let volume = dot(&area.area_vector_mm2, sweep_mm);
        if volume.is_zero() {
            return Err(refuse("Extrusion vector lies in the profile plane"));
        }
        net_volume += &volume;
        normal.get_or_insert(area.area_vector_mm2);
        let ring = &ring[..ring.len() - 1];
        for point in ring {
            spend(
                &mut remaining,
                8 * (u64::from((vertices.len() + 1).ilog2()) + 1),
            )?;
            if !vertices.insert(point.clone()) {
                return Err(refuse("Extrusion boundary is pinched at a vertex"));
            }
        }
        rings.push((ring.to_vec(), volume.is_positive()));
    }
    let Some(normal) = normal else {
        return Err(refuse("An empty profile cannot produce a closed solid"));
    };
    let axes = plane_axes(&normal);
    let along_sweep = net_volume.is_positive();
    let mut components = Vec::new();
    let mut holes = Vec::new();
    for (mut ring, positive) in rings {
        if !along_sweep {
            ring.reverse();
        }
        if positive == along_sweep {
            spend(&mut remaining, 8 * ring.len() as u64)?;
            let edges = ring
                .iter()
                .zip(ring.iter().cycle().skip(1))
                .map(|(a, b)| [a.clone(), b.clone()])
                .collect::<Vec<_>>();
            components.push((ring, edges, Vec::new()));
        } else {
            holes.push(ring);
        }
    }
    for hole in holes {
        let mut owner = None;
        for (index, (_, edges, _)) in components.iter().enumerate() {
            if point_in_face(edges, &hole[0], axes, &mut remaining)? == FaceLocation::Inside {
                if owner.replace(index).is_some() {
                    return Err(refuse(
                        "Nested extrusion components require separate shells",
                    ));
                }
            }
        }
        let owner = owner.ok_or_else(|| refuse("Extrusion hole has no exterior contour"))?;
        components[owner].2.push(hole);
    }

    let encode = |point: &[Q; 3]| -> Result<[f64; 3]> {
        let mut result = [0.0; 3];
        for (coord, out) in point.iter().zip(&mut result) {
            *out = coord
                .to_f64()
                .filter(|value| Q::from_float(*value).as_ref() == Some(coord))
                .ok_or_else(|| {
                    refuse("Extrusion vertex is not exactly representable in binary64")
                })?;
        }
        Ok(result)
    };
    let mut polygons = Vec::new();
    for (outer, _, holes) in components {
        let mut lower = Vec::new();
        let mut upper = Vec::new();
        for ring in std::iter::once(outer).chain(holes) {
            let mut bottom = Vec::new();
            let mut top = Vec::new();
            for point in ring {
                spend(&mut remaining, 24)?;
                bottom.push(encode(&point)?);
                top.push(encode(&std::array::from_fn(|i| &point[i] + &sweep_mm[i]))?);
            }
            for index in 0..bottom.len() {
                spend(&mut remaining, 4)?;
                let next = (index + 1) % bottom.len();
                polygons.push(PlanarBoundary {
                    outer: vec![bottom[index], bottom[next], top[next], top[index]],
                    holes: Vec::new(),
                });
            }
            bottom.reverse();
            lower.push(bottom);
            upper.push(top);
        }
        polygons.push(PlanarBoundary {
            outer: lower.remove(0),
            holes: lower,
        });
        polygons.push(PlanarBoundary {
            outer: upper.remove(0),
            holes: upper,
        });
    }

    let model = model_from_trimmed_polygons(polygons, tolerance_mm)?;
    let admission = crate::closed_solid::qualify(model, policy)?;
    let solid = admission.solid().cloned().ok_or_else(|| {
        refuse(&format!(
            "Extrusion B-rep closed-material proof failed (boundary={}, oriented shells={})",
            admission.geometry().boundary.proven,
            admission.geometry().orientations.len(),
        ))
    })?;
    if remaining == 0 {
        return Err(super::super::work_exhausted());
    }
    let volume = super::super::exact_polyhedral_volume(&solid, remaining)?;
    remaining -= volume.exact_work;
    if volume.volume_mm3 != net_volume.abs() {
        return Err(refuse("Extrusion B-rep changed the exact swept volume"));
    }
    Ok(ExactCoplanarPolylineBooleanBrepExtrusion {
        solid,
        volume_mm3: volume.volume_mm3,
        exact_work: max_exact_work - remaining,
    })
}
