//! The ball that rolls into a corner of three planes with three rounded edges.
use super::*;

/// What goes away between the corner and the ball, or is added in an inner corner.
pub(super) struct Ball {
    pub(super) tools: Vec<Model>,
    /// How much of each edge the ball takes from the corner on. Less than nothing where the
    /// round of the edge begins before the corner.
    pub(super) taken: BTreeMap<usize, f64>,
    /// The corner and the planes there with the material behind them.
    pub(super) at: V3,
    pub(super) lifts: Vec<V3>,
    pub(super) inner: bool,
}

/// The ball at a vertex where three straight runs end; none where the corner is of
/// another kind or the ball does not stand between the starts of its edges.
pub(super) fn ball(tool: &Tool, runs: &[Run], vertex: usize, radius: f64) -> Result<Option<Ball>> {
    let model = tool.model;
    let here: Vec<&Run> = runs.iter().filter(|r| r.tips.contains(&vertex)).collect();
    let around = (model.edges.iter())
        .filter(|e| !e.degenerate && e.vertices.contains(&vertex))
        .count();
    let [a, b, c] = here[..] else {
        return Ok(None);
    };
    let inner = a.corner.inner;
    if around != 3
        || here
            .iter()
            .any(|r| r.frame.turned || r.closed || r.corner.inner != inner)
    {
        return Ok(None);
    }
    // Every two edges share one face.
    let shared = |x: &Run, y: &Run| x.faces.intersection(&y.faces).next().copied();
    let faces = [shared(b, c), shared(c, a), shared(a, b)];
    let [Some(f), Some(g), Some(h)] = faces else {
        return Ok(None);
    };
    let at = model.vertices[vertex].point;
    let mut normals = [[0.; 3]; 3];
    for (n, face) in normals.iter_mut().zip([f, g, h]) {
        if !tool.site(face)?.carrier.is_plane() {
            return Ok(None);
        }
        *n = super::super::nodes::plane_at(tool.site(face)?)?.1;
    }
    let out = if inner { -1. } else { 1. };
    let lift = normals.map(|n| scale(n, out));
    let volume = dot(lift[0], cross(lift[1], lift[2]));
    if volume.abs() < 0.05 {
        return Ok(None);
    }
    // At the radius below all three planes.
    let sum = (0..3).fold([0.; 3], |p, i| {
        add(p, cross(lift[(i + 1) % 3], lift[(i + 2) % 3]))
    });
    let center = sub(at, scale(sum, radius / volume));
    let touch = lift.map(|n| add(center, scale(n, radius)));
    let mut taken = BTreeMap::new();
    let mut feet = [at; 3];
    for (foot, run) in feet.iter_mut().zip([a, b, c]) {
        let away = if run.tips[0] == vertex {
            run.frame.axis
        } else {
            scale(run.frame.axis, -1.)
        };
        let far = dot(sub(center, at), away);
        if far <= 16. * tool.near {
            return Ok(None);
        }
        *foot = add(at, scale(away, far));
        taken.insert(run.edges[0], far);
    }
    let mut sides = Vec::new();
    for i in 0..3 {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        // On the plane between the edges `j` and `k`, and across the edge `i`.
        sides.push((vec![at, feet[j], touch[i], feet[k]], lift[i]));
        sides.push((vec![center, touch[j], feet[i], touch[k]], sub(feet[i], at)));
    }
    let polygons = (sides.into_iter())
        .map(|(mut ring, outward)| {
            let turn = cross(sub(ring[1], ring[0]), sub(ring[3], ring[0]));
            if dot(turn, outward) < 0. {
                ring.reverse();
            }
            ring
        })
        .collect();
    let block = crate::operations::model_from_polygons(polygons, 1e-7)?;
    // The patches of the ball start from a point of contact, so that one of them is
    // the whole new face of a square corner.
    let along = unit(sub(lift[0], scale(lift[2], dot(lift[0], lift[2]))))
        .ok_or_else(|| refused("Two faces of a corner are parallel"))?;
    let columns = [along, cross(lift[2], along), lift[2], center];
    let place = std::array::from_fn(|i| {
        if i == 3 {
            [0., 0., 0., 1.]
        } else {
            std::array::from_fn(|k| columns[k][i])
        }
    });
    let round = affine(&crate::sphere(radius)?, place)?;
    let mut cut = boolean_by_faces(&block, &round, "difference")?;
    cut.tolerance_mm = cut.tolerance_mm.max(model.tolerance_mm);
    Ok(Some(Ball {
        tools: vec![cut],
        taken,
        at,
        lifts: lift.to_vec(),
        inner,
    }))
}
