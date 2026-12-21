use super::admission::Cell;
use super::*;
type Caps = [(usize, bool); 2];

pub(super) fn caps(m: &Model, stock: &ProfilePrism) -> Result<Caps> {
    let mut ids = [(usize::MAX, false); 2];
    for u in &m.shells[0].faces {
        if let Some(z) = planar_cap_z(&m.faces[u.face].surface) {
            let i = usize::from(z == stock.z_max);
            if ids[i].0 != usize::MAX || (i == 0 && z != stock.z_min) {
                return Err(reject("Ambiguous lightening cap"));
            }
            ids[i] = (u.face, u.reversed);
        }
    }
    if ids.iter().any(|v| v.0 == usize::MAX) {
        return Err(reject("Missing prismatic end cap"));
    }
    Ok(ids)
}

fn reverse(loop_: &mut Loop) -> Result<()> {
    loop_.coedges.reverse();
    for edge in &mut loop_.coedges {
        edge.pcurve = edge.pcurve.reverse()?;
        edge.reversed = !edge.reversed;
    }
    Ok(())
}

/// Pull back XY coordinates into the original affine cap's complete chart.
/// Charts can run in opposite directions and use non-unit knot intervals.
fn attach(m: &mut Model, wire: usize, (cap, reversed): (usize, bool), top: bool) -> Result<()> {
    let s = &m.faces[cap].surface;
    let a = &s.control_points[0][0];
    let b = &s.control_points[1][0];
    let c = &s.control_points[0][1];
    let (ux, uy, vx, vy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
    let d = ux * vy - uy * vx;
    if d == 0. || !d.is_finite() {
        return Err(reject("Singular cap parameterization"));
    }
    let [u, v] = [&s.knots_u, &s.knots_v];
    let map = |p: &[f64]| {
        let (x, y) = (p[0] - a[0], p[1] - a[1]);
        vec![
            u[1] + (u[2] - u[1]) * (x * vy - y * vx) / d,
            v[1] + (v[2] - v[1]) * (y * ux - x * uy) / d,
        ]
    };
    let mut boundary = m.loops[wire].clone();
    for edge in &mut boundary.coedges {
        for point in &mut edge.pcurve.control_points {
            *point = map(point);
        }
    }
    // The input is clockwise in XY. A hole must be clockwise in UV.
    if reversed == top {
        reverse(&mut boundary)?;
    }
    m.loops[wire] = boundary;
    m.faces[cap].holes.push(wire);
    Ok(())
}

pub(super) fn cut(
    m: &mut Model,
    cell: &Cell,
    caps: Caps,
    z: [f64; 2],
    skin: [bool; 2],
) -> Result<()> {
    let mut uses = Vec::new();
    let points: Vec<_> = cell.points.iter().rev().collect();
    let wall: Vec<_> = points
        .iter()
        .enumerate()
        .map(|(i, p)| line(p.to_vec(), points[(i + 1) % points.len()].to_vec()))
        .collect();
    let (low, high) = build_prism_wall(m, &wall, z[0], z[1], Curve::clone, &mut uses);
    for (i, wire) in [low, high].into_iter().enumerate() {
        if !skin[i] {
            attach(m, wire, caps[i], i == 1)?;
            continue;
        }
        let face_wire = &mut m.loops[wire];
        reverse(face_wire)?;
        for edge in &mut face_wire.coedges {
            edge.pcurve = cap_pcurve(&edge.pcurve, cell.bounds);
        }
        uses.push(push_face(
            m,
            cap_surface(cell.bounds, z[i]),
            wire,
            vec![],
            i == 1,
        ));
    }
    if skin == [true, true] {
        let id = m.shells.len();
        m.shells.push(Shell {
            faces: uses,
            closed: true,
        });
        m.bodies[0].inner_shells.push(id);
    } else {
        m.shells[0].faces.extend(uses);
    }
    Ok(())
}
