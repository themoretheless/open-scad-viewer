use super::*;
use crate::pause::pause;

/// A mesh and the tag of the face behind each of its triangles.
pub(super) type Tagged = (Mesh, Vec<u32>);

/// All vertices on the edge between two of them, in order along it.
fn points_on_edge(
    key: (usize, usize),
    points: &[Point],
    grid: &FxHashMap<[i64; 3], Vec<usize>>,
    span: f64,
    eps: f64,
    budget: &mut Budget,
) -> Result<Vec<usize>> {
    let p = points[key.0];
    let q = points[key.1];
    let direction = sub(q, p);
    let length = norm(direction);
    if length <= eps {
        return Err(numeric("Collapsed Boolean edge"));
    }
    let mut along = vec![(0., key.0), (1., key.1)];
    // Cells overlapping the eps-expanded edge bbox: with a
    // cell size of at least the longest edge span this is a
    // constant number of cells per axis. Every point passing
    // the precise filter below lies in one of these cells.
    let low: [f64; 3] = std::array::from_fn(|axis| (p[axis].min(q[axis]) - eps) / span);
    let high: [f64; 3] = std::array::from_fn(|axis| (p[axis].max(q[axis]) + eps) / span);
    for cx in low[0].floor() as i64..=high[0].floor() as i64 {
        for cy in low[1].floor() as i64..=high[1].floor() as i64 {
            for cz in low[2].floor() as i64..=high[2].floor() as i64 {
                let Some(cell) = grid.get(&[cx, cy, cz]) else {
                    continue;
                };
                for &id in cell {
                    budget.tick(1)?;
                    if id == key.0 || id == key.1 {
                        continue;
                    }
                    let delta = sub(points[id], p);
                    let t = dot(delta, direction) / (length * length);
                    if t > eps / length
                        && t < 1. - eps / length
                        && norm(sub(delta, scale(direction, t))) <= eps
                    {
                        along.push((t, id));
                    }
                }
            }
        }
    }
    // Parameter order along the edge; the index tiebreak keeps
    // the sequence deterministic when two candidates share a
    // bitwise-equal parameter.
    along.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    Ok(along.into_iter().map(|(_, i)| i).collect())
}

/// Canonical triangle accounting removes coincident zero-thickness faces.
fn without_films(points: &[Point], indices: &[usize], tags: &[u32]) -> Tagged {
    let mut unique = BTreeMap::<[usize; 3], ([usize; 3], i32, [u32; 2])>::new();
    for (t, &tag) in indices.as_chunks::<3>().0.iter().zip(tags) {
        let t = [t[0], t[1], t[2]];
        let mut key = t;
        key.sort();
        let inversions =
            usize::from(t[0] > t[1]) + usize::from(t[0] > t[2]) + usize::from(t[1] > t[2]);
        let sign = if inversions % 2 == 0 { 1 } else { -1 };
        let entry = unique.entry(key).or_insert((t, 0, [tag; 2]));
        entry.1 += sign;
        entry.2[usize::from(sign < 0)] = tag;
    }
    let mut out = Mesh {
        positions: vec![],
        indices: vec![],
        uv: None,
    };
    let mut out_tags = Vec::new();
    let mut remap = BTreeMap::new();
    for (_, (mut t, count, sides)) in unique {
        if count == 0 {
            continue;
        }
        let inversions =
            usize::from(t[0] > t[1]) + usize::from(t[0] > t[2]) + usize::from(t[1] > t[2]);
        if (inversions % 2 == 0) != (count > 0) {
            t.swap(1, 2);
        }
        out_tags.push(sides[usize::from(count < 0)]);
        for old in t {
            let id = *remap.entry(old).or_insert_with(|| {
                let id = out.positions.len() / 3;
                out.positions.extend(points[old]);
                id
            });
            out.indices.push(id);
        }
    }
    (out, out_tags)
}

/// The mesh and the tag of the polygon behind each of its triangles.
pub(super) fn stitch(polys: Vec<Polygon>, eps: f64, budget: &mut Budget) -> Result<Tagged> {
    let mut vertices = Vertices::new(eps);
    let mut faces = Vec::new();
    for p in polys {
        let mut face: Vec<usize> = p.vertices.into_iter().map(|v| vertices.insert(v)).collect();
        face.dedup();
        if face.len() > 1 && face.first() == face.last() {
            face.pop();
        }
        if face.len() >= 3 {
            faces.push((face, p.tag));
        }
    }
    // All fragment vertices participate in edge splitting, including those
    // introduced by an adjacent face. This removes BSP T junctions.
    // Split candidates must lie within the eps-expanded bbox of the edge
    // (projection inside the segment plus perpendicular distance <= eps
    // implies per-axis containment), so a uniform grid with cells no smaller
    // than the longest edge span finds them in O(1) cell lookups per edge.
    // This replaces three sorted sweeps over all vertices (3 * O(n log n)
    // plus three index arrays). The eps-sized `Vertices.cells` cannot serve
    // here: walking it along an edge costs O((length / eps)^3) cell visits.
    let mut span = eps;
    for (face, _) in &faces {
        for i in 0..face.len() {
            let (a, b) = (face[i], face[(i + 1) % face.len()]);
            if a == b {
                continue;
            }
            let (p, q) = (vertices.points[a], vertices.points[b]);
            for axis in 0..3 {
                span = span.max((p[axis] - q[axis]).abs());
            }
        }
    }
    // Buckets are filled in ascending vertex order, but the per-edge sequence
    // is fixed by the explicit sort below, so neither hash ordering nor cell
    // traversal order can affect the output.
    let mut grid = FxHashMap::<[i64; 3], Vec<usize>>::default();
    for (id, p) in vertices.points.iter().enumerate() {
        grid.entry(p.map(|v| (v / span).floor() as i64))
            .or_default()
            .push(id);
    }
    // Lookup-only map: output order is fixed by face/vertex traversal, so the
    // hasher cannot affect determinism.
    let mut edges = FxHashMap::<(usize, usize), Vec<usize>>::default();
    let mut indices = Vec::new();
    let mut tags = Vec::new();
    for (face, tag) in faces {
        let mut boundary = Vec::new();
        for i in 0..face.len() {
            let a = face[i];
            let b = face[(i + 1) % face.len()];
            if a == b {
                continue;
            }
            let key = (a.min(b), a.max(b));
            let sequence =
                match edges.entry(key) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => entry.insert(
                        points_on_edge(key, &vertices.points, &grid, span, eps, budget)?,
                    ),
                };
            if a == key.0 {
                boundary.extend_from_slice(&sequence[..sequence.len() - 1]);
            } else {
                boundary.extend(sequence.iter().rev().take(sequence.len() - 1));
            }
        }
        if boundary.len() < 3 {
            continue;
        }
        if boundary.len() == 3 {
            indices.extend(&boundary);
        } else {
            let center = std::array::from_fn(|a| {
                boundary.iter().map(|i| vertices.points[*i][a]).sum::<f64>() / boundary.len() as f64
            });
            // Do not re-use a boundary vertex as a centroid of a thin polygon.
            let id = vertices.points.len();
            vertices.points.push(center);
            for i in 0..boundary.len() {
                indices.extend([id, boundary[i], boundary[(i + 1) % boundary.len()]]);
            }
        }
        tags.resize(indices.len() / 3, tag);
        if indices.len() / 3 > budget.options.max_output_triangles {
            return Err(limit());
        }
    }
    Ok(without_films(&vertices.points, &indices, &tags))
}
/// A closed surface as a valid solid: where it only touches itself, along an edge or at a corner,
/// every pass gets vertices of its own.
pub fn apart(mesh: Mesh) -> Result<Mesh> {
    let tags = vec![0; mesh.indices.len() / 3];
    Ok(separated(mesh, tags)?.0)
}
fn separated(mesh: Mesh, tags: Vec<u32>) -> Result<Tagged> {
    let Err(refusal) = validate_solid(&mesh) else {
        return Ok((mesh, tags));
    };
    contacts::separate(mesh, tags)
        .filter(|(mesh, _)| validate_solid(mesh).is_ok())
        .ok_or(refusal)
}
/// The same for the raw result of an operation.
pub(super) fn solid(mesh: Mesh, tags: Vec<u32>) -> Result<Tagged> {
    separated(mesh, tags).map_err(|refusal| {
        error(
            "POLYGON_BOOLEAN_NON_MANIFOLD_RESULT",
            format!(
                "Boolean result is not a valid solid at this tolerance: {}",
                refusal.message
            ),
        )
    })
}
/// Combined input above which the arrangement is tried first: the clipping tree is quadratic on
/// curved surfaces and refuses two overlapping spheres of a hundred segments.
const ARRANGEMENT_TRIANGLES: usize = 1_500;

/// The pair by arrangement, as a checked solid.
async fn arranged(
    solids: [&Mesh; 2],
    tags: [&[u32]; 2],
    operation: Operation,
    eps: f64,
    budget: &mut Budget,
) -> Result<Tagged> {
    budget.stage = "arrangement";
    let (mesh, tags) = arrangement::boolean(solids[0], solids[1], tags, operation, eps, budget)
        .await?
        .map_err(|broken| {
            error(
                "POLYGON_BOOLEAN_NON_MANIFOLD_RESULT",
                format!(
                    "The surfaces cannot be joined at this tolerance: {}",
                    broken.0
                ),
            )
        })?;
    pause().await;
    if mesh.indices.len() / 3 > mesh_topology::MAX_MESH_TRIANGLES {
        return Err(limit());
    }
    let result = solid(mesh, tags)?;
    budget.arranged = true;
    Ok(result)
}
/// Solids whose surfaces meet. Small ones go through the clipping trees first and larger ones
/// through the arrangement; each covers for the other.
async fn intersecting(
    solids: [&Mesh; 2],
    tags: [&[u32]; 2],
    operation: Operation,
    eps: f64,
    audited: bool,
    budget: &mut Budget,
) -> Result<Finished> {
    let count = solids.iter().map(|m| m.indices.len() / 3).sum::<usize>();
    let by_arrangement: &[bool] = if count <= ARRANGEMENT_TRIANGLES {
        &[false, true]
    } else if count <= BSP_INPUT_TRIANGLES {
        &[true, false]
    } else {
        &[true]
    };
    let limited = |e: &Error| e.code == "POLYGON_BOOLEAN_RESOURCE_LIMIT";
    let mut refusal: Option<Error> = None;
    for &by_arrangement in by_arrangement {
        if refusal.is_some() {
            // What the first way spent says nothing about the second one.
            let options = budget.options.clone();
            *budget = Budget {
                stage: "",
                work: 0,
                fragments: 0,
                options,
                arranged: false,
            };
        }
        let raw = if by_arrangement {
            arranged(solids, tags, operation, eps, budget).await
        } else {
            clip(solids, tags, operation, eps, budget).await
        };
        let done = match raw {
            Ok(raw) => finished(raw, eps, audited, false, budget).await,
            Err(e) => Err(e),
        };
        match done {
            // A place that cannot be part of a solid says more than a spent budget.
            Err(e)
                if refusal
                    .as_ref()
                    .is_none_or(|first| limited(first) && !limited(&e)) =>
            {
                refusal = Some(e);
            }
            Err(_) => {}
            done => return done,
        }
    }
    Err(refusal.unwrap_or_else(limit))
}
/// A result, the tags of its triangles and whether the audit went over it.
type Finished = (Mesh, Vec<u32>, bool);
/// Joins coplanar triangles of a raw result and audits it. `fast` results consist of whole
/// input surfaces.
async fn finished(
    raw: Tagged,
    eps: f64,
    audited: bool,
    fast: bool,
    budget: &mut Budget,
) -> Result<Finished> {
    // The arrangement adds only the faces along the seam, so the mesh size bounds its output
    // unless the caller asked for less than the default.
    let most = if budget.arranged && budget.options.max_output_triangles == default_output() {
        mesh_topology::MAX_MESH_TRIANGLES
    } else {
        budget.options.max_output_triangles
    };
    if !fast && raw.0.indices.len() / 3 > most {
        return Err(limit());
    }
    // The arrangement has already checked its own.
    let (mesh, tags) = if budget.arranged {
        raw
    } else {
        solid(raw.0, raw.1)?
    };
    pause().await;
    // Remove internal triangulation seams before the expensive intersection
    // audit. The audit still checks the final surface, including its topology.
    // Whole input surfaces that are too large for the audit stay as they are.
    if (!fast || audited) && !mesh.indices.is_empty() {
        // Joining faces is an optimization: without it they keep their pieces.
        if let Ok((mesh, tags)) = super::simplify::simplify_tagged(&mesh, &tags).await {
            pause().await;
            match audit(&mesh, eps, audited, budget) {
                Err(e) if e.code != "POLYGON_BOOLEAN_RESOURCE_LIMIT" => {}
                checked => return Ok((mesh, tags, checked?)),
            }
        }
    }
    pause().await;
    let checked = audit(&mesh, eps, audited, budget)?;
    Ok((mesh, tags, checked))
}
/// Looks for surfaces that cross or face the wrong way. Tells whether it went over the whole result.
fn audit(result: &Mesh, eps: f64, audited: bool, budget: &mut Budget) -> Result<bool> {
    if !audited {
        return Ok(false);
    }
    budget.stage = "result validation";
    let audit = validation::touching_geometry(result, eps, budget)
        .map_err(|e| {
            if e.code == "POLYGON_BOOLEAN_RESOURCE_LIMIT" {
                e
            } else {
                error("POLYGON_BOOLEAN_NON_MANIFOLD_RESULT", e.message)
            }
        })
        .and_then(|()| validation::orientation(result, eps, budget));
    match audit {
        // The audit covers for the clipping trees. The pieces of an arrangement meet by
        // construction, so without budget for the audit the report only says it did not run.
        Err(e) if budget.arranged && e.code == "POLYGON_BOOLEAN_RESOURCE_LIMIT" => Ok(false),
        audit => audit.map(|()| true),
    }
}
/// Regularized Boolean by oriented polygon clipping trees.
async fn clip(
    solids: [&Mesh; 2],
    tags: [&[u32]; 2],
    operation: Operation,
    eps: f64,
    budget: &mut Budget,
) -> Result<Tagged> {
    budget.stage = "BSP construction";
    let mut a = Bsp::build(polygons(solids[0], tags[0], eps, budget)?, eps, budget)
        .map_err(|e| error(e.code, format!("Build A: {}", e.message)))?;
    pause().await;
    let mut b = Bsp::build(polygons(solids[1], tags[1], eps, budget)?, eps, budget)
        .map_err(|e| error(e.code, format!("Build B: {}", e.message)))?;
    pause().await;
    budget.stage = "clipping";
    match operation {
        Operation::Union => {
            a.clip_to(&b, eps, budget)?;
            pause().await;
            b.clip_to(&a, eps, budget)?;
            pause().await;
            b.invert();
            b.clip_to(&a, eps, budget)?;
            pause().await;
            b.invert();
        }
        Operation::Difference => {
            a.invert();
            a.clip_to(&b, eps, budget)?;
            pause().await;
            b.clip_to(&a, eps, budget)?;
            pause().await;
            b.invert();
            b.clip_to(&a, eps, budget)?;
            pause().await;
            b.invert();
        }
        Operation::Intersection => {
            a.invert();
            b.clip_to(&a, eps, budget)?;
            pause().await;
            b.invert();
            a.clip_to(&b, eps, budget)?;
            pause().await;
            b.clip_to(&a, eps, budget)?;
            pause().await;
        }
    }
    let mut polys = a.polygons();
    polys.extend(b.polygons());
    if operation != Operation::Union {
        for p in &mut polys {
            p.flip();
        }
    }
    budget.stage = "stitch";
    stitch(polys, eps, budget).map_err(|e| error(e.code, format!("Stitch: {}", e.message)))
}
/// The result when it consists of whole input surfaces: the solids are apart, one lies inside
/// the other, they are the same or one is empty. Gives the solids back when their surfaces meet.
fn unclipped(
    a: Mesh,
    b: Mesh,
    tags: [&[u32]; 2],
    operation: Operation,
    eps: f64,
) -> Result<std::result::Result<Tagged, [Mesh; 2]>> {
    // Exact mesh identity avoids unnecessary splitting of densely sampled surfaces.
    // Validation above still applies: identity cannot admit malformed solids.
    let contains = |outer: &Mesh, inner: &Mesh| -> Result<bool> {
        if outer.indices.is_empty() || inner.indices.is_empty() || outer.indices.len() / 3 > 128 {
            return Ok(false);
        }
        for t in outer.indices.as_chunks::<3>().0 {
            let p = outer.point(t[0])?;
            let n = cross(sub(outer.point(t[1])?, p), sub(outer.point(t[2])?, p));
            let tolerance = eps * norm(n);
            if outer
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .any(|v| dot(n, sub([v[0], v[1], v[2]], p)) > tolerance)
                || inner
                    .positions
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .any(|v| dot(n, sub([v[0], v[1], v[2]], p)) >= -tolerance)
            {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let center = |m: &Mesh| {
        let mut cmin = [f64::INFINITY; 3];
        let mut cmax = [f64::NEG_INFINITY; 3];
        for p in m.positions.as_chunks::<3>().0 {
            for k in 0..3 {
                cmin[k] = cmin[k].min(p[k]);
                cmax[k] = cmax[k].max(p[k]);
            }
        }
        std::array::from_fn::<_, 3, _>(|k| cmin[k] / 2. + cmax[k] / 2.)
    };
    let axis = sub(center(&b), center(&a));
    let separated = !a.indices.is_empty()
        && !b.indices.is_empty()
        && a.positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| dot(axis, [p[0], p[1], p[2]]))
            .fold(f64::NEG_INFINITY, f64::max)
            + eps * norm(axis)
            < b.positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| dot(axis, [p[0], p[1], p[2]]))
                .fold(f64::INFINITY, f64::min);
    // Results assembled from whole input surfaces without clipping are bounded by the inputs
    // and carry no new seams, so the output cap does not apply to them.
    let owned = |sides: &[usize]| {
        sides
            .iter()
            .flat_map(|&s| tags[s].iter().copied())
            .collect::<Vec<_>>()
    };
    let whole = if separated {
        match operation {
            Operation::Union => (crate::solid::primitives::join(&[a, b])?, owned(&[0, 1])),
            Operation::Difference => (a, owned(&[0])),
            Operation::Intersection => (crate::solid::primitives::empty(), vec![]),
        }
    } else if contains(&a, &b)? {
        match operation {
            Operation::Union => (a, owned(&[0])),
            Operation::Intersection => (b, owned(&[1])),
            Operation::Difference => {
                let mut cavity = b;
                cavity.reverse_winding();
                (
                    crate::solid::primitives::join(&[a, cavity])?,
                    owned(&[0, 1]),
                )
            }
        }
    } else if contains(&b, &a)? {
        match operation {
            Operation::Union => (b, owned(&[1])),
            Operation::Intersection => (a, owned(&[0])),
            Operation::Difference => (crate::solid::primitives::empty(), vec![]),
        }
    } else if a.positions == b.positions && a.indices == b.indices {
        match operation {
            Operation::Union | Operation::Intersection => (a, owned(&[0])),
            Operation::Difference => (crate::solid::primitives::empty(), vec![]),
        }
    } else if a.indices.is_empty() || b.indices.is_empty() {
        match operation {
            Operation::Union => {
                if a.indices.is_empty() {
                    (b, owned(&[1]))
                } else {
                    (a, owned(&[0]))
                }
            }
            Operation::Difference => (a, owned(&[0])),
            Operation::Intersection => (crate::solid::primitives::empty(), vec![]),
        }
    } else {
        return Ok(Err([a, b]));
    };
    Ok(Ok(whole))
}
/// Union, intersection or A-minus-B of closed oriented solid meshes. Empty
/// meshes are valid identities. UVs are dropped because CSG creates new faces.
pub fn boolean(a: &Mesh, b: &Mesh, operation: Operation, options: &Options) -> Result<BuiltMesh> {
    let tags = [a, b].map(|m| vec![0; m.indices.len() / 3]);
    Ok(boolean_tagged(a, b, [&tags[0], &tags[1]], operation, options)?.0)
}
/// [`boolean`] that also returns, for every output triangle, the tag of the input triangle it lies on.
/// `tags` holds one id per triangle of each operand; faces with different ids are never joined.
pub fn boolean_tagged(
    a: &Mesh,
    b: &Mesh,
    tags: [&[u32]; 2],
    operation: Operation,
    options: &Options,
) -> Result<(BuiltMesh, Vec<u32>)> {
    crate::pause::complete(boolean_tagged_in_steps(a, b, tags, operation, options))
}
/// [`boolean_tagged`] that hands control back between its stages; see [`crate::pause`].
pub async fn boolean_tagged_in_steps(
    a: &Mesh,
    b: &Mesh,
    tags: [&[u32]; 2],
    operation: Operation,
    options: &Options,
) -> Result<(BuiltMesh, Vec<u32>)> {
    a.validate()?;
    b.validate()?;
    if tags[0].len() != a.indices.len() / 3 || tags[1].len() != b.indices.len() / 3 {
        return Err(invalid(
            "Boolean face tags must match the operand triangles",
        ));
    }
    if !(1e-12..=1e-5).contains(&options.relative_tolerance)
        || options.max_work == 0
        || options.max_work > 8_000_000
        || options.max_fragments == 0
        || options.max_fragments > 100_000
        || options.max_output_triangles == 0
        || options.max_output_triangles > MAX_TRIANGLES
    {
        return Err(error(
            "POLYGON_BOOLEAN_INVALID_OPTIONS",
            "Invalid Boolean tolerance or work/fragment/output limits",
        ));
    }
    let input_triangles = [a.indices.len() / 3, b.indices.len() / 3];
    // Inputs above the BSP admission cap can still take an exact fast path
    // (separated, nested, identical or empty operands). Those results are
    // bounded by their inputs, so only the BSP path keeps the cap; the
    // tolerance-budgeted intersection audits are skipped above it and the
    // report says so through `self_intersection_status`.
    let audited = input_triangles.iter().sum::<usize>() <= BSP_INPUT_TRIANGLES;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for mesh in [a, b] {
        for i in &mesh.indices {
            let p = mesh.point(*i)?;
            for axis in 0..3 {
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
        }
    }
    let empty = a.indices.is_empty() && b.indices.is_empty();
    let origin = if empty {
        [0.; 3]
    } else {
        std::array::from_fn(|i| min[i] / 2. + max[i] / 2.)
    };
    let extent = if empty {
        1.
    } else {
        (0..3).map(|i| max[i] - min[i]).fold(0., f64::max)
    };
    if !extent.is_finite() || extent <= 0. {
        return Err(numeric("Solid bounds cannot be normalized"));
    }
    let a = normalized(a, origin, extent)?;
    let b = normalized(b, origin, extent)?;
    pause().await;
    let (a, a_tags) = separated(a, tags[0].to_vec())?;
    pause().await;
    let (b, b_tags) = separated(b, tags[1].to_vec())?;
    pause().await;
    let tags: [&[u32]; 2] = [&a_tags, &b_tags];
    let eps = options.relative_tolerance;
    let mut budget = Budget {
        stage: "input validation",
        work: 0,
        fragments: 0,
        options: options.clone(),
        arranged: false,
    };
    if audited {
        for (index, mesh) in [&a, &b].into_iter().enumerate() {
            validation::touching_geometry(mesh, eps, &mut budget)
                .map_err(|e| error(e.code, format!("Input {index}: {}", e.message)))?;
            validation::orientation(mesh, eps, &mut budget)?;
            pause().await;
        }
    }
    let (mut result, face_tags, checked) = match unclipped(a, b, tags, operation, eps)? {
        Ok(result) => finished(result, eps, audited, true, &mut budget).await?,
        Err([a, b]) => intersecting([&a, &b], tags, operation, eps, audited, &mut budget).await?,
    };
    for p in result.positions.as_chunks_mut::<3>().0 {
        for axis in 0..3 {
            p[axis] = origin[axis] + p[axis] * extent;
        }
    }
    pause().await;
    let mut report = result.inspect()?;
    if !result.indices.is_empty() && !report.closed {
        return Err(numeric(
            "World-coordinate precision cannot represent the Boolean result",
        ));
    }
    report.construction = Construction::Boolean;
    report.self_intersection_status = if checked {
        "checked_with_tolerance".into()
    } else {
        "not_checked".into()
    };
    report.boolean = Some(BooleanReport {
        operation,
        tolerance_mm: eps * extent,
        work: budget.work,
        fragments: budget.fragments,
        input_triangles,
    });
    Ok((
        BuiltMesh {
            mesh: result,
            report,
        },
        face_tags,
    ))
}
/// Axis-aligned bounds of the vertices a mesh's triangles reference.
pub fn bounds(mesh: &Mesh) -> Option<(Point, Point)> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for &i in &mesh.indices {
        let p = mesh.point(i).ok()?;
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    (!mesh.indices.is_empty()).then_some((min, max))
}
/// Bounds that touch or overlap within `pad` are treated as connected, so face
/// contact is never mistaken for separation.
pub(super) fn bounds_touch(a: Option<(Point, Point)>, b: Option<(Point, Point)>, pad: f64) -> bool {
    match (a, b) {
        (Some((alo, ahi)), Some((blo, bhi))) => {
            (0..3).all(|k| alo[k] <= bhi[k] + pad && blo[k] <= ahi[k] + pad)
        }
        _ => false,
    }
}
