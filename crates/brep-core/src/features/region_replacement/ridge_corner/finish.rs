use super::{
    graph::{ErrorBounds, world},
    layout::Design,
    *,
};

pub(super) struct Built {
    pub model: Model,
    smooth: Vec<usize>,
    bound: ErrorBounds,
    volume: Q,
}
type Segment = (Point, Point);
type Ledger = BTreeMap<Segment, usize>;
fn key(a: &Point, b: &Point) -> Segment {
    (a.min(b).clone(), a.max(b).clone())
}

fn seam(a: &Point, b: &Point, c: &Chart, d: &Chart) -> Result<()> {
    // Zero through second order in an independent transverse direction.
    // Differentiation of each zero trace supplies the remaining tangential
    // and mixed derivatives. Check coefficients, not finitely many stations.
    let transverse = usize::from(a[0] != b[0]);
    let mut diff = c.z.clone().sub(&d.z);
    for _ in 0..3 {
        if diff.degree() == 0 && diff.value(a).is_zero() {
            break;
        }
        let row = diff.line(a, b, diff.degree(), false).0;
        require(
            row.iter().all(Zero::is_zero),
            "Independent roof charts do not share their second jet",
        )?;
        diff = diff.derivative(transverse);
    }
    Ok(())
}
fn trace(d: &Domain, a: &Point, b: &Point) -> Result<Curve> {
    Curve::from_polyline(vec![world(d, a)?.to_vec(), world(d, b)?.to_vec()])
}
fn wall(d: &Domain, a: &Point, b: &Point) -> Result<(Surface, usize, bool)> {
    let a = world(d, a)?;
    let b = world(d, b)?;
    let k = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
    let reverse = a[k] > b[k];
    let (a, b) = if reverse { (b, a) } else { (a, b) };
    let [z, h] = [d.spec.base_z_mm, d.spec.apex[2]];
    let s = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![a[k], a[k], b[k], b[k]],
        knots_v: vec![z, z, h, h],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
        control_points: vec![
            vec![vec![a[0], a[1], z], vec![a[0], a[1], h]],
            vec![vec![b[0], b[1], z], vec![b[0], b[1], h]],
        ],
    };
    Ok((s, k, reverse))
}

fn sides(
    d: &Domain,
    b: &mut Build,
    roof: &BTreeMap<Point, usize>,
    mut free: Ledger,
    uses: &mut Vec<bool>,
) -> Result<()> {
    let mut bottom = vec![];
    for p in &d.ring {
        let [x, y] = world(d, p)?;
        bottom.push(b.node([x, y, d.spec.base_z_mm]));
    }
    let mut base = vec![];
    for (i, (a, end)) in edges(&d.ring).enumerate() {
        let j = (i + 1) % d.ring.len();
        let (s, k, reverse) = wall(d, a, end)?;
        let mut points: Vec<_> = roof
            .keys()
            .filter(|p| orient(a, end, p).is_zero())
            .collect();
        // Strict convexity makes each complete supporting line touch only
        // its own side. Split it at all incident top-face vertices.
        points.sort_by(|x, y| x[k].cmp(&y[k]));
        if reverse {
            points.reverse()
        }
        require(
            points.first() == Some(&a) && points.last() == Some(&end),
            "Incomplete outer side",
        )?;
        for pair in points.windows(2) {
            require(
                free.remove(&key(pair[0], pair[1])).is_some(),
                "Missing roof contour",
            )?;
        }
        let mut path = vec![bottom[i], bottom[j]];
        path.extend(points.iter().rev().map(|p| roof[*p]));
        let mut segments = vec![];
        for (index, (&u, &v)) in path.iter().zip(path.iter().cycle().skip(1)).enumerate() {
            let c = b.curve(u, v)?;
            if (2..path.len() - 1).contains(&index) {
                // On the return path the wall trim is the graph of one
                // height over the projected side, strictly above the floor.
                require(
                    c.control_points.iter().all(|p| p[2] > d.spec.base_z_mm)
                        && c.control_points.windows(2).all(|p| {
                            if reverse {
                                p[0][k] < p[1][k]
                            } else {
                                p[0][k] > p[1][k]
                            }
                        }),
                    "Collapsed or inverted wall trim",
                )?;
            }
            let mut pc = c.clone();
            pc.control_points = c.control_points.iter().map(|p| vec![p[k], p[2]]).collect();
            segments.push((u, v, c, pc));
        }
        b.face(s, segments)?;
        uses.push(reverse);
        base.push((
            bottom[i],
            bottom[j],
            b.curve(bottom[i], bottom[j])?,
            trace(d, a, end)?,
        ));
    }
    require(free.is_empty(), "Interior seam has one owner")?;
    let floor = Chart {
        poly: d.ring.clone(),
        z: Poly::constant(&q(d.spec.base_z_mm)),
        support: None,
        active: 0,
    };
    b.face(graph::surface(d, &floor)?.0, base)?;
    uses.push(true);
    Ok(())
}

fn projected(d: &Domain, poly: &Ring) -> Result<()> {
    let mut rounded = Vec::new();
    for p in poly {
        let [x, y] = world(d, p)?;
        rounded.push([q(x), q(y)]);
    }
    // A fan about the centroid avoids zero-area triangles at T junctions.
    let center = mul(
        &rounded.iter().fold([int(0), int(0)], |a, b| plus(&a, b)),
        &int(poly.len() as i64).recip(),
    );
    let mut turns = 0;
    for (a, b) in edges(&rounded) {
        turns += usize::from(a[1] <= center[1] && b[1] > center[1]);
        require(
            orient(a, b, &center).is_positive()
                && dot(&minus(b, a), &minus(b, a)) > q(4. * d.spec.tolerance_mm).pow(2),
            "Storage collapsed or inverted a ridge cell",
        )?;
    }
    require(turns == 1, "A rounded ridge fan winds more than once")?;
    Ok(())
}

pub(super) fn build(d: &Domain, cells: &[Chart], plan: Option<&Design>) -> Result<Built> {
    let mut b = Build::empty(d.spec.tolerance_mm);
    let mut nodes = BTreeMap::new();
    let mut free = Ledger::new();
    let mut paired = BTreeSet::new();
    let mut uses = Vec::new();
    let mut bound = ErrorBounds::default();
    let mut volume = int(0);
    for (i, c) in cells.iter().enumerate() {
        projected(d, &c.poly)?;
        let (s, err) = graph::surface(d, c)?;
        bound.update(&err);
        let mut segments = Vec::new();
        for (a, end) in edges(&c.poly) {
            let id = key(a, end);
            require(
                !paired.contains(&id),
                "A ridge seam has more than two owners",
            )?;
            if let Some(previous) = free.remove(&id) {
                if plan.is_some() {
                    seam(a, end, c, &cells[previous])?
                }
                paired.insert(id);
            } else {
                free.insert(id, i);
            }
            let (curve, v, e) = graph::boundary(d, &c.z, a, end)?;
            volume += v;
            bound.edge = bound.edge.max(e);
            let mut vertex = |p: &Point, pos: &Vec<f64>| -> usize {
                *nodes
                    .entry(p.clone())
                    .or_insert_with(|| b.node([pos[0], pos[1], pos[2]]))
            };
            let u = vertex(a, &curve.control_points[0]);
            let v = vertex(end, curve.control_points.last().unwrap());
            segments.push((u, v, curve, trace(d, a, end)?));
        }
        b.face(s, segments)?;
        uses.push(false);
    }
    volume -= q(d.spec.base_z_mm) * area2(&d.ring) / int(2);
    require(volume.is_positive(), "Nonpositive roof volume")?;
    sides(d, &mut b, &nodes, free, &mut uses)?;
    b.m.shells = vec![Shell {
        faces: uses
            .into_iter()
            .enumerate()
            .map(|(face, reversed)| FaceUse { face, reversed })
            .collect(),
        closed: true,
    }];
    b.m.bodies = vec![Body {
        outer_shell: 0,
        inner_shells: vec![],
    }];
    let mut counts = vec![0; b.m.edges.len()];
    for f in &b.m.faces[..cells.len()] {
        for c in &b.m.loops[f.outer].coedges {
            counts[c.edge] += 1
        }
    }
    let smooth: Vec<_> = counts
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| (v == 2).then_some(i))
        .collect();
    require(smooth.len() == paired.len(), "Incomplete ridge seam census")?;
    b.m.rebuild_topology_ids();
    b.m.validate()?;
    Ok(Built {
        model: b.m,
        smooth,
        bound,
        volume,
    })
}

fn lineage(m: &mut Model, source: &Model, cells: &[Chart], n: usize) -> Result<()> {
    m.inherit_topology_ids(&[source]);
    let mut pairs: Vec<_> = cells
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.support.map(|s| (s, i)))
        .collect();
    require(
        pairs.iter().map(|(i, _)| *i).collect::<BTreeSet<_>>().len() == n,
        "A requested blend consumed a support face",
    )?;
    pairs.extend((0..=n).map(|i| (n + i, cells.len() + i)));
    let mut children = BTreeMap::<_, Vec<_>>::new();
    for (old, new) in pairs {
        require(
            source.faces[old].surface == m.faces[new].surface,
            "Unchanged carrier moved",
        )?;
        children
            .entry(source.1.faces[old])
            .or_default()
            .push(m.1.faces[new]);
    }
    for (p, c) in children {
        if c.as_slice() != [p]
            && !m
                .1
                .lineage
                .iter()
                .any(|r| r.entity_kind == "face" && r.parents == [p] && r.children == c)
        {
            m.1.lineage.push(crate::TopologyLineageRecord {
                operation: if c.len() == 1 { "persist" } else { "split" }.into(),
                entity_kind: "face".into(),
                parents: vec![p],
                children: c,
            });
        }
    }
    m.refresh_change_set(&[source]);
    Ok(())
}

pub(super) fn round(
    d: &Domain,
    cells: &[Chart],
    source: &Model,
    plan: &Design,
    o: &RidgeFillet,
) -> Result<RoundedRidge> {
    let Built {
        mut model,
        bound,
        smooth,
        volume,
    } = build(d, cells, Some(plan))?;
    let tol = d.spec.tolerance_mm;
    let position = (2. * (bound.position + bound.edge)).next_up();
    let gradient = (2. * bound.gradient).next_up();
    let hessian = (2. * bound.hessian).next_up();
    require(
        position < tol && gradient < 1e-6 && hessian < 1e-5,
        "Insufficient ridge storage precision for the requested transition",
    )?;
    // Compare with max_i L_i at the *stored* XY position. Each plane
    // has componentwise slope below 128 by Domain::new. Include the
    // original carrier and the displacement of every projected fan.
    let allowance = (position + (128. * bound.xy_shift).next_up()).next_up();
    require(
        allowance < tol,
        "Ridge displacement exceeds the stock tolerance",
    )?;
    let original = d.volume();
    require(
        volume < original && plan.clearance > q(allowance),
        "Ridge blend does not retain a positive enclosed material",
    )?;
    let mut arms = vec![];
    for (i, &target) in o.radii_mm.iter().enumerate() {
        let station = mul(
            &d.ring[i],
            &((&plan.hi + &d.drops[i]) / (int(2) * &d.drops[i])),
        );
        let p = world(d, &station)?;
        let mut faces = cells.iter().enumerate().filter(|(_, c)| {
            c.active & (1 << i) != 0
                && edges(&c.poly).all(|(a, b)| !orient(a, b, &station).is_negative())
        });
        let (f, _) = faces
            .next()
            .ok_or_else(|| fail("Missing full ridge profile"))?;
        let mut radius = graph::arm(&model.faces[f].surface, p, target, tol)?;
        let mut paired = false;
        for (g, _) in faces {
            let r = graph::arm(&model.faces[g].surface, p, target, tol)?;
            radius = [radius[0].min(r[0]), radius[1].max(r[1])];
            paired = true;
        }
        require(paired, "Missing other half ridge profile")?;
        arms.push(RidgeArm {
            requested_radius_mm: target,
            radius_interval_mm: radius,
            chart_point: p,
            face: f,
        });
    }
    lineage(&mut model, source, cells, d.ring.len())?;
    model.validate_continuous(1_000_000)?;
    let [x, y, z] = d.spec.apex;
    Ok(RoundedRidge {
        model,
        report: RidgeReport {
            smooth_edges: smooth,
            clipped_ends: plan.clipped_ends.clone(),
            roof_faces: cells.len(),
            interacting_faces: cells
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (c.active.count_ones() > 1).then_some(i))
                .collect(),
            arms,
            centre_mm: [x, y, z - real(&((&plan.lo + &plan.hi) / int(2)))?],
            corner_radius_mm: real(&(int(2) * &plan.beta).recip())?,
            max_position_gap_mm: position,
            max_gradient_gap: gradient,
            max_hessian_gap_per_mm: hessian,
            material_allowance_mm: allowance,
            minimum_height_mm: (real(&plan.clearance)?.next_down() - allowance).next_down(),
            volume_mm3: real(&volume)?,
            original_volume_mm3: real(&original)?,
        },
    })
}
