//! Sew a clipped two-wall branch whose internal tangency splits one wall patch.
use super::independent::{SectionCarrier::*, profile_box_section_loop};
use super::independent_ports::{EndCutSlab, outward, profile_box_wall_segments};
use super::*;
use std::collections::BTreeMap;

fn canonical_box(cutter: &Model) -> Result<Option<[[f64; 3]; 2]>> {
    if cutter.vertices.len() != 8 {
        return Ok(None);
    }
    let lo = std::array::from_fn(|i| {
        cutter
            .vertices
            .iter()
            .map(|v| v.point[i])
            .fold(f64::INFINITY, f64::min)
    });
    let hi = std::array::from_fn(|i| {
        cutter
            .vertices
            .iter()
            .map(|v| v.point[i])
            .fold(f64::NEG_INFINITY, f64::max)
    });
    if (0..3).any(|i| lo[i] >= hi[i]) || crate::cuboid(lo, hi)? != *cutter {
        return Ok(None);
    }
    Ok(Some([lo, hi]))
}

/// Outward-rounded material volume of a box with verified canonical topology.
pub fn canonical_box_volume(model: &Model) -> Result<Option<[f64; 2]>> {
    let Some([lo, hi]) = canonical_box(model)? else {
        return Ok(None);
    };
    let volume: Q = (0..3).map(|axis| q(hi[axis]) - q(lo[axis])).product();
    Ok(Some(outward(&[volume.clone(), volume])?))
}

/// Distribute intersection with one more axis-aligned box over the two
/// source solids, preserving their curved walls and the finite cut domain.
pub fn intersect_box_section_probe(
    a: &Model,
    b: &Model,
    cutter: &Model,
    probe: &Model,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some([lo, hi]) = canonical_box(cutter)? else {
        return Ok(None);
    };
    let Some([other_lo, other_hi]) = canonical_box(probe)? else {
        return Ok(None);
    };
    let lo: [f64; 3] = std::array::from_fn(|i| lo[i].max(other_lo[i]));
    let hi: [f64; 3] = std::array::from_fn(|i| hi[i].min(other_hi[i]));
    if (0..3).any(|i| lo[i] >= hi[i]) {
        return Ok(Some(EndCutSlab::Solid(
            Model::empty(a.tolerance_mm.max(b.tolerance_mm))?,
            [0.; 2],
        )));
    }
    super::independent_ports::clip_end_cut_slab(
        a,
        b,
        1,
        &crate::cuboid(lo, hi)?,
        "intersection",
        tolerance,
    )
}

/// Reconstruct the common stock over two cutters whose regularized union is a box.
pub fn union_box_sections(
    a: &Model,
    b: &Model,
    first: &Model,
    second: &Model,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some([mut lo, mut hi]) = canonical_box(first)? else {
        return Ok(None);
    };
    let Some([other_lo, other_hi]) = canonical_box(second)? else {
        return Ok(None);
    };
    let mut changed = (0..3).filter(|&k| lo[k] != other_lo[k] || hi[k] != other_hi[k]);
    if let Some(axis) = changed.next() {
        if changed.next().is_some() || hi[axis] < other_lo[axis] || other_hi[axis] < lo[axis] {
            return Ok(None);
        }
        lo[axis] = lo[axis].min(other_lo[axis]);
        hi[axis] = hi[axis].max(other_hi[axis]);
    }
    super::independent_ports::clip_end_cut_slab(
        a,
        b,
        1,
        &crate::cuboid(lo, hi)?,
        "intersection",
        tolerance,
    )
}

/// Clip the common stock when removing the overlap leaves one rectangular slab.
pub fn subtract_box_section_probe(
    a: &Model,
    b: &Model,
    outer: &Model,
    inner: &Model,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some([mut lo, mut hi]) = canonical_box(outer)? else {
        return Ok(None);
    };
    let Some([inner_lo, inner_hi]) = canonical_box(inner)? else {
        return Ok(None);
    };
    let inner_lo: [f64; 3] = std::array::from_fn(|k| inner_lo[k].max(lo[k]));
    let inner_hi: [f64; 3] = std::array::from_fn(|k| inner_hi[k].min(hi[k]));
    if (0..3).any(|k| inner_lo[k] >= inner_hi[k]) {
        return Ok(None);
    }
    let mut faces = (0..3)
        .flat_map(|k| [(k, false), (k, true)])
        .filter(|&(k, upper)| {
            if upper {
                hi[k] != inner_hi[k]
            } else {
                lo[k] != inner_lo[k]
            }
        });
    let Some((axis, upper)) = faces.next() else {
        return Ok(None);
    };
    if let Some((other_axis, other_upper)) = faces.next() {
        if faces.next().is_some() || axis != other_axis || upper || !other_upper {
            return Ok(None);
        }
        let mut lower_hi = hi;
        lower_hi[axis] = inner_lo[axis];
        let mut upper_lo = lo;
        upper_lo[axis] = inner_hi[axis];
        let cutters = [crate::cuboid(lo, lower_hi)?, crate::cuboid(upper_lo, hi)?];
        let piece = |cutter: &Model| {
            super::independent_ports::clip_end_cut_slab(
                a,
                b,
                1,
                cutter,
                "intersection",
                tolerance / 4.,
            )
        };
        let Some(EndCutSlab::BoxSection {
            mut topology,
            volume: left,
            ..
        }) = piece(&cutters[0])?
        else {
            return Ok(None);
        };
        let Some(EndCutSlab::BoxSection {
            topology: right_boundary,
            volume: right,
            ..
        }) = piece(&cutters[1])?
        else {
            return Ok(None);
        };
        super::independent_ports::append_profile_boundary(&mut topology, &right_boundary);
        topology.validate_topology_with_vertices(|_| Ok(()))?;
        let volume = outward(&std::array::from_fn(|k| q(left[k]) + q(right[k])))?;
        if volume[1] - volume[0] > tolerance {
            return Err(unproved("Separated box section volume tolerance exceeded"));
        }
        return Ok(Some(EndCutSlab::SeparatedBoxSections {
            cutters,
            topology,
            volume,
        }));
    }
    if upper {
        lo[axis] = inner_hi[axis];
    } else {
        hi[axis] = inner_lo[axis];
    }
    super::independent_ports::clip_end_cut_slab(
        a,
        b,
        1,
        &crate::cuboid(lo, hi)?,
        "intersection",
        tolerance,
    )
}

/// Reconstruct both components and their shared source provenance from the
/// ordered disjoint cutters stored by a middle-cut result.
pub fn replay_separated_box_sections(
    a: &Model,
    b: &Model,
    cutters: &[Model; 2],
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some([lo, left_hi]) = canonical_box(&cutters[0])? else {
        return Ok(None);
    };
    let Some([right_lo, hi]) = canonical_box(&cutters[1])? else {
        return Ok(None);
    };
    let Some(axis) = (0..3).find(|&k| left_hi[k] < right_lo[k]) else {
        return Ok(None);
    };
    if (0..3).any(|k| k != axis && (lo[k] != right_lo[k] || left_hi[k] != hi[k])) {
        return Ok(None);
    }
    let mut gap_lo = lo;
    let mut gap_hi = hi;
    gap_lo[axis] = left_hi[axis];
    gap_hi[axis] = right_lo[axis];
    subtract_box_section_probe(
        a,
        b,
        &crate::cuboid(lo, hi)?,
        &crate::cuboid(gap_lo, gap_hi)?,
        tolerance,
    )
}

/// Construct the two outside intervals of a one-axis symmetric difference.
pub fn symmetric_box_sections(
    a: &Model,
    b: &Model,
    first: &Model,
    second: &Model,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some([mut lo, mut hi]) = canonical_box(first)? else {
        return Ok(None);
    };
    let Some([other_lo, other_hi]) = canonical_box(second)? else {
        return Ok(None);
    };
    let mut axes = (0..3).filter(|&k| lo[k] != other_lo[k] || hi[k] != other_hi[k]);
    let Some(k) = axes.next() else {
        return Ok(None);
    };
    if axes.next().is_some() {
        return Ok(None);
    }
    let mut ends = [lo[k], hi[k], other_lo[k], other_hi[k]];
    ends.sort_by(f64::total_cmp);
    if ends.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Ok(None);
    }
    lo[k] = ends[0];
    hi[k] = ends[3];
    let outer = crate::cuboid(lo, hi)?;
    lo[k] = ends[1];
    hi[k] = ends[2];
    subtract_box_section_probe(a, b, &outer, &crate::cuboid(lo, hi)?, tolerance)
}

pub(super) fn intersect(
    a: &Model,
    b: &Model,
    cutter: &Model,
    tolerance: f64,
) -> Result<Option<EndCutSlab>> {
    let Some([lo, hi]) = canonical_box(cutter)? else {
        return Ok(None);
    };
    let Some(topology) = section_topology(a, b, cutter, lo, hi)? else {
        return Ok(None);
    };
    let Some(volume) =
        super::independent::independent_box_intersection_volume(a, b, lo, hi, tolerance)?
    else {
        return Ok(None);
    };
    Ok(Some(EndCutSlab::BoxSection {
        cutter: cutter.clone(),
        topology,
        volume,
    }))
}

fn section_topology(
    a: &Model,
    b: &Model,
    cutter: &Model,
    lo: [f64; 3],
    hi: [f64; 3],
) -> Result<Option<ProfileBoundary>> {
    if lo[1] <= 0. || hi[0] >= 0. {
        return Ok(None);
    }
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    if lo[2] < pa.ends[0] || hi[2] > pa.ends[1] {
        return Ok(None);
    }
    let Some((frame, [c, s])) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    if c <= q(0.) || s <= q(0.) {
        return Ok(None);
    }
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    let Some(segments) = profile_box_wall_segments(a, b, lo, hi)? else {
        return Ok(None);
    };
    if let [segment] = segments.as_slice() {
        let [left, right] = *segment;
        if left[2] == [hi[2]; 2] && right[2] == [hi[2]; 2] && left[1][1] < right[1][0] {
            let Some(mut entry) =
                profile_box_section_loop(a, b, lo[1], [lo[0], hi[0]], [lo[2], hi[2]])?
            else {
                return Ok(None);
            };
            let Some(start) = entry.iter().position(|p| p.incoming == MinVerticalWall) else {
                return Ok(None);
            };
            entry.rotate_left(start);
            if !entry
                .iter()
                .map(|p| p.incoming)
                .eq([MinVerticalWall, LowerCap, BoxMaxX, UpperCap])
            {
                return Ok(None);
            }
            if -hi[0] >= pa.radius {
                return Ok(None);
            }
            let end_y = outward(&extent_with_precision::<48>(
                &q(pa.radius),
                &q(pa.weight),
                &q(-hi[0]),
            ))?;
            if !(lo[1] < left[1][0] && right[1][1] < end_y[0] && end_y[1] < hi[1]) {
                return Ok(None);
            }
            let end_reach = extent_with_precision::<48>(&q(pb.radius), &q(pb.weight), &q(end_y[1]));
            if &c * q(hi[2]) - &s * q(hi[0]) >= end_reach[0] {
                return Ok(None);
            }
            // Split the transverse wall's upper rim at an interior station.
            // Its two endpoints also bound a distinct wall/wall intersection.
            let station = (left[1][1] + right[1][0]) * 0.5;
            if !(left[1][1] < station && station < right[1][0]) {
                return Ok(None);
            }
            let Some(section) =
                profile_box_section_loop(a, b, station, [lo[0], hi[0]], [lo[2], hi[2]])?
            else {
                return Ok(None);
            };
            let Some(mid) =
                section
                    .iter()
                    .zip(section.iter().cycle().skip(1))
                    .find_map(|(p, next)| {
                        ([p.incoming, next.incoming].contains(&MaxTransverseWall)
                            && [p.incoming, next.incoming].contains(&UpperCap))
                        .then_some(p.point)
                    })
            else {
                return Ok(None);
            };
            let mut points: Vec<_> = entry.iter().map(|p| p.point).collect();
            points.extend([
                [[hi[0]; 2], end_y, [lo[2]; 2]],
                [[hi[0]; 2], end_y, [hi[2]; 2]],
                left,
                right,
                mid,
            ]);
            let faces: Vec<(&Model, usize, &[usize])> = vec![
                (cutter, box_plane(cutter, 1, lo[1])?, &[0, 1, 2, 3]),
                (cutter, box_plane(cutter, 0, hi[0])?, &[2, 1, 4, 5]),
                (cutter, box_plane(cutter, 2, lo[2])?, &[1, 0, 4]),
                (cutter, box_plane(cutter, 2, hi[2])?, &[3, 2, 5, 7, 8, 6]),
                (a, pa.wall, &[0, 3, 6, 7, 5, 4]),
                (b, pb.wall, &[6, 8, 7]),
            ];
            return sew_section(a, b, cutter, points, faces);
        }
    }
    let (entry_port, exit_port, mut lower_contacts) = match segments.as_slice() {
        [one] => (one[0], one[1], vec![]),
        [first, second] if first[1][2] == [lo[2]; 2] && second[0][2] == [lo[2]; 2] => {
            (first[0], second[1], vec![first[1], second[0]])
        }
        _ => return Ok(None),
    };
    lower_contacts.dedup();
    if entry_port[1] != [lo[1]; 2] || exit_port[0] != [hi[0]; 2] {
        return Ok(None);
    }
    let Some(mut entry) = profile_box_section_loop(a, b, lo[1], [lo[0], hi[0]], [lo[2], hi[2]])?
    else {
        return Ok(None);
    };
    let Some(start) = entry.iter().position(|p| p.incoming == MinVerticalWall) else {
        return Ok(None);
    };
    entry.rotate_left(start);
    if !entry.iter().map(|p| p.incoming).eq([
        MinVerticalWall,
        LowerCap,
        BoxMaxX,
        UpperCap,
        MaxTransverseWall,
    ]) {
        return Ok(None);
    }
    // On this positive-Y shore the two profile widths strictly decrease.
    // B reaches the upper Xmax corner first; then A reaches Xmax and
    // the whole section collapses. Check this order using exact intervals.
    let normal = &c * q(hi[2]) - &s * q(hi[0]);
    if normal <= q(0.) || normal >= q(pb.radius) {
        return Ok(None);
    }
    let transition = outward(&extent_with_precision::<48>(
        &q(pb.radius),
        &q(pb.weight),
        &normal,
    ))?;
    if !(lower_contacts.last().map_or(lo[1], |p| p[1][1]) < transition[0]
        && transition[1] < exit_port[1][0]
        && exit_port[1][1] < hi[1]
        && exit_port[2][0] > lo[2]
        && exit_port[2][1] < hi[2])
    {
        return Ok(None);
    }
    let mut points: Vec<_> = entry.iter().map(|p| p.point).collect();
    if (0..3).any(|k| points[4][k][1] < entry_port[k][0] || entry_port[k][1] < points[4][k][0]) {
        return Ok(None);
    }
    points.extend([
        [[hi[0]; 2], transition, [hi[2]; 2]],
        [[hi[0]; 2], exit_port[1], [lo[2]; 2]],
        exit_port,
    ]);
    points.extend_from_slice(&lower_contacts);
    let plane = |axis: usize, value: f64| {
        cutter.faces.iter().position(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[axis] == value)
        })
    };
    let (Some(ymin), Some(bottom), Some(xmax), Some(top)) = (
        plane(1, lo[1]),
        plane(2, lo[2]),
        plane(0, hi[0]),
        plane(2, hi[2]),
    ) else {
        return Ok(None);
    };
    let mut faces: Vec<(&Model, usize, &[usize])> = vec![
        (cutter, ymin, &[0, 1, 2, 3, 4]),
        (cutter, xmax, &[2, 1, 6, 7, 5]),
        (cutter, top, &[3, 2, 5]),
    ];
    if lower_contacts.len() == 2 {
        faces.push((cutter, bottom, &[1, 0, 8, 9, 6]));
        faces.push((b, pb.wall, &[4, 3, 5, 7, 9, 8]));
        faces.push((a, pa.wall, &[0, 4, 8]));
        faces.push((a, pa.wall, &[9, 7, 6]));
    } else if lower_contacts.len() == 1 {
        faces.push((cutter, bottom, &[1, 0, 8, 6]));
        faces.push((b, pb.wall, &[4, 3, 5, 7, 8]));
        faces.push((a, pa.wall, &[0, 4, 8]));
        faces.push((a, pa.wall, &[8, 7, 6]));
    } else {
        faces.push((cutter, bottom, &[1, 0, 6]));
        faces.push((b, pb.wall, &[4, 3, 5, 7]));
        faces.push((a, pa.wall, &[0, 4, 7, 6]));
    }
    sew_section(a, b, cutter, points, faces)
}

fn box_plane(cutter: &Model, axis: usize, value: f64) -> Result<usize> {
    cutter
        .faces
        .iter()
        .position(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[axis] == value)
        })
        .ok_or_else(|| unproved("Missing box face"))
}

fn sew_section(
    a: &Model,
    b: &Model,
    cutter: &Model,
    points: Vec<[[f64; 2]; 3]>,
    faces: Vec<(&Model, usize, &[usize])>,
) -> Result<Option<ProfileBoundary>> {
    let mut topology = ProfileBoundary {
        vertices: points.into_iter().map(|point| Vertex { point }).collect(),
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![Shell {
            closed: true,
            faces: vec![],
        }],
        bodies: vec![Body {
            outer_shell: 0,
            inner_shells: vec![],
        }],
        tolerance_mm: a.tolerance_mm.max(b.tolerance_mm).max(cutter.tolerance_mm),
    };
    let mut edges = BTreeMap::new();
    let mut incident_walls = Vec::new();
    for (model, id, vertices) in faces {
        let reversed = model.shells[0]
            .faces
            .iter()
            .find(|u| u.face == id)
            .ok_or_else(|| unproved("Missing section carrier"))?
            .reversed;
        let mut coedges = Vec::new();
        for (&v, &w) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
            let pair = [v.min(w), v.max(w)];
            let e = *edges.entry(pair).or_insert_with(|| {
                let e = topology.edges.len();
                topology.edges.push(Edge {
                    vertices: pair,
                    degenerate: false,
                    curve: "box:edge",
                });
                incident_walls.push((false, false));
                e
            });
            incident_walls[e].0 |= std::ptr::eq(model, a);
            incident_walls[e].1 |= std::ptr::eq(model, b);
            coedges.push(Coedge::new(e, (v > w) ^ reversed, e));
        }
        if reversed {
            coedges.reverse();
        }
        let face = topology.faces.len();
        topology.faces.push(Face {
            surface: model.faces[id].surface.clone(),
            outer: topology.loops.len(),
            holes: vec![],
        });
        topology.loops.push(Loop { coedges });
        topology.shells[0].faces.push(FaceUse { face, reversed });
    }
    for (edge, walls) in topology.edges.iter_mut().zip(incident_walls) {
        edge.curve = match walls {
            (true, true) => "wall:first-second",
            (true, false) => "box:first-wall",
            (false, true) => "box:second-wall",
            (false, false) => "box:edge",
        };
    }
    topology.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(Some(topology))
}

/// Evaluate all physical trim edges in the same direction used by the
/// retained topology. Rebuild once for the whole batch of requested clocks.
pub fn box_section_edge_bounds(
    a: &Model,
    b: &Model,
    cutter: &Model,
    parameters: &[f64],
    tolerance: f64,
) -> Result<Option<(ProfileBoundary, Vec<Vec<[[f64; 2]; 3]>>)>> {
    if parameters.iter().any(|t| !(0.0..=1.0).contains(t)) {
        return Err(unproved("Invalid section edge parameter"));
    }
    let exact: Vec<_> = parameters.iter().copied().map(q).collect();
    section_edges(a, b, cutter, &exact, tolerance)
}

fn section_edges(
    a: &Model,
    b: &Model,
    cutter: &Model,
    parameters: &[Q],
    tolerance: f64,
) -> Result<Option<(ProfileBoundary, Vec<Vec<[[f64; 2]; 3]>>)>> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid volume tolerance"));
    }
    let Some([lo, hi]) = canonical_box(cutter)? else {
        return Ok(None);
    };
    let Some(topology) = section_topology(a, b, cutter, lo, hi)? else {
        return Ok(None);
    };
    let pa = profile(a, true)?.ok_or_else(|| unproved("Invalid vertical profile"))?;
    let (frame, [c, s]) = placement::Frame::horizontal_rotation(b)
        .ok_or_else(|| unproved("Invalid transverse frame"))?;
    let pb =
        profile(&frame.local(b)?, false)?.ok_or_else(|| unproved("Invalid transverse profile"))?;
    let width = |p: &Profile, y: &[Q; 2]| {
        let eval = |v: &Q| extent_with_precision::<48>(&q(p.radius), &q(p.weight), v);
        [eval(&y[1])[0].clone(), eval(&y[0])[1].clone()]
    };
    let mut curves = Vec::with_capacity(topology.edges.len());
    for edge in &topology.edges {
        let [start, end] = edge.vertices.map(|v| topology.vertices[v].point);
        let mut points = Vec::with_capacity(parameters.len());
        for t in parameters {
            if t.is_zero() || *t == q(1.) {
                points.push(if t.is_zero() { start } else { end });
                continue;
            }
            let lerp =
                |k: usize| std::array::from_fn(|i| q(start[k][i]) * (q(1.) - t) + q(end[k][i]) * t);
            let [mut x, y, mut z]: [[Q; 2]; 3] = std::array::from_fn(lerp);
            // A fixed-Y section is polygonal. At the final Y the two
            // generator endpoints share the same (enclosed) ordinate.
            if start[1] != end[1] {
                if matches!(edge.curve, "wall:first-second" | "box:first-wall") {
                    let [min, max] = width(&pa, &y);
                    x = [-max, -min];
                }
                if matches!(edge.curve, "wall:first-second" | "box:second-wall") {
                    let normal = width(&pb, &y);
                    if start[2] == end[2] && edge.curve == "box:second-wall" {
                        x = [
                            (&c * &z[0] - &normal[1]) / &s,
                            (&c * &z[1] - &normal[0]) / &s,
                        ];
                    } else {
                        z = [
                            (&normal[0] + &s * &x[0]) / &c,
                            (&normal[1] + &s * &x[1]) / &c,
                        ];
                    }
                }
            }
            points.push([outward(&x)?, outward(&y)?, outward(&z)?]);
        }
        curves.push(points);
    }
    Ok(Some((topology, curves)))
}

type UvBounds = [[f64; 2]; 2];

/// Evaluate coedges in their face chart, following each stored loop's direction.
/// The reconstructed section uses axis-aligned box charts and second-quadrant
/// circular or rational-quadratic wall charts on orthogonal extrusion rulings.
pub fn box_section_uv_bounds(
    a: &Model,
    b: &Model,
    cutter: &Model,
    clocks: &[f64],
    tolerance: f64,
) -> Result<Option<(ProfileBoundary, Vec<Vec<Vec<UvBounds>>>)>> {
    if clocks.iter().any(|t| !(0.0..=1.0).contains(t)) {
        return Err(unproved("Invalid section coedge parameter"));
    }
    let mut both: Vec<_> = clocks.iter().copied().map(q).collect();
    both.extend(clocks.iter().map(|t| q(1.) - q(*t)));
    let Some((topology, edges)) = section_edges(a, b, cutter, &both, tolerance)? else {
        return Ok(None);
    };
    let mut faces = Vec::with_capacity(topology.faces.len());
    for face in &topology.faces {
        let mut traces = Vec::new();
        for coedge in &topology.loops[face.outer].coedges {
            let start = if coedge.reversed { clocks.len() } else { 0 };
            let trace = edges[coedge.edge][start..start + clocks.len()]
                .iter()
                .map(|p| section_chart(&face.surface, p))
                .collect::<Result<Vec<_>>>()?;
            traces.push(trace);
        }
        faces.push(traces);
    }
    Ok(Some((topology, faces)))
}

fn section_chart(s: &Surface, p: &[[f64; 2]; 3]) -> Result<UvBounds> {
    let origin = &s.control_points[0][0];
    if !s.periodic_u {
        // Cuboid faces have independent affine U and V axes. Carry the
        // direction of each axis and the source knot domain into the bounds.
        let mut uv = [[0.; 2]; 2];
        for (i, (pole, knots)) in [
            (&s.control_points[1][0], &s.knots_u),
            (&s.control_points[0][1], &s.knots_v),
        ]
        .into_iter()
        .enumerate()
        {
            let k = (0..3)
                .find(|&k| pole[k] != origin[k])
                .ok_or_else(|| unproved("Degenerate box chart"))?;
            let scale = (q(knots[2]) - q(knots[1])) / (q(pole[k]) - q(origin[k]));
            let ends = p[k].map(|v| (q(v) - q(origin[k])) * &scale + q(knots[1]));
            uv[i] = outward(&if scale < q(0.) {
                [ends[1].clone(), ends[0].clone()]
            } else {
                ends
            })?;
        }
        return Ok(uv);
    }
    // On U in [1,2], Y(t) decreases from the quadrant radius to zero.
    // Compare homogeneous coordinates directly to bound the inverse.
    let clock = |y: Q| {
        // The coefficients are dyadic. Their largest denominator is a
        // common multiple, so bisection needs only integer sign tests.
        let weighted: [Q; 3] = std::array::from_fn(|i| {
            q(s.weights[i + 2][0]) * (q(s.control_points[i + 2][0][1]) - &y)
        });
        let denominator = weighted.iter().map(|c| c.denom()).max().unwrap();
        let coeff = weighted
            .each_ref()
            .map(|c| c.numer() * (denominator / c.denom()));
        let (mut lo, mut hi) = (0u64, 1u64 << 48);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            let u = (1u64 << 48) - mid;
            let residual =
                (&coeff[0] * u + &coeff[1] * mid) * u + (&coeff[1] * u + &coeff[2] * mid) * mid;
            if residual >= num_bigint::BigInt::zero() {
                lo = mid
            } else {
                hi = mid
            }
        }
        [lo, hi].map(|n| 1. + (n as f64) / (1u64 << 48) as f64)
    };
    let u = [clock(q(p[1][1]))[0], clock(q(p[1][0]))[1]];
    let d: [Q; 3] = std::array::from_fn(|k| q(s.control_points[0][1][k]) - q(origin[k]));
    let length2 = d.iter().map(|v| v * v).sum::<Q>();
    let mut v = [Q::zero(), Q::zero()];
    for k in 0..3 {
        let t = p[k].map(|x| (q(x) - q(origin[k])) * &d[k]);
        if d[k] < q(0.) {
            v[0] += &t[1];
            v[1] += &t[0];
        } else {
            v[0] += &t[0];
            v[1] += &t[1];
        }
    }
    Ok([u, outward(&v.map(|value| value / &length2))?])
}
