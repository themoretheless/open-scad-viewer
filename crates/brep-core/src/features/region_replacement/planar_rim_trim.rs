//! Prepare replacement wall supports and face-local cap traces in source loop order.
use super::{join_planar_rim_sections, planar_rim_sections, refused};
use crate::Model;
use nurbs_core::{
    Result,
    curve::Curve,
    surface::{Axis, Surface},
};
use std::collections::BTreeSet;

pub struct RimWallTrim {
    pub source_edge: usize,
    pub source_face: usize,
    pub retained_wall: Surface,
    pub strips: Vec<Surface>,
    pub cap_pcurves: Vec<Curve>,
}
pub struct RimContourTrim {
    pub cap_face: usize,
    pub walls: Vec<RimWallTrim>,
}

pub fn prepare_planar_rim_trim(
    model: &Model,
    selected: &[usize],
    radius: f64,
    tolerance: f64,
    cells: usize,
) -> Result<RimContourTrim> {
    model.validate()?;
    let selection: BTreeSet<_> = selected.iter().copied().collect();
    if selection.is_empty() || selection.len() != selected.len() {
        return Err(refused("Expected distinct outer rim edges"));
    }
    let mut matches = model.faces.iter().enumerate().filter(|(_, f)| {
        let uses = &model.loops[f.outer].coedges;
        uses.len() == selection.len()
            && uses
                .iter()
                .all(|c| selection.contains(&c.edge) && !c.reversed && c.trim().is_none())
    });
    let (cap_face, cap) = matches
        .next()
        .ok_or_else(|| refused("Select a complete forward outer cap contour"))?;
    if matches.next().is_some() {
        return Err(refused("Ambiguous outer cap contour"));
    }
    let s = &cap.surface;
    if s.degree_u != 1
        || s.degree_v != 1
        || s.knots_u != [0., 0., 1., 1.]
        || s.knots_v != [0., 0., 1., 1.]
        || s.weights.iter().flatten().any(|&w| w != s.weights[0][0])
    {
        return Err(refused("Expected a bilinear affine cap"));
    }
    let p = &s.control_points;
    let (x, y, z) = (p[0][0][0], p[0][0][1], p[0][0][2]);
    let (x1, y1) = (p[1][0][0], p[0][1][1]);
    if p[1][0] != [x1, y, z]
        || p[0][1] != [x, y1, z]
        || p[1][1] != [x1, y1, z]
        || x1 <= x
        || y1 <= y
    {
        return Err(refused("Expected a horizontal XY cap chart"));
    }
    let mut walls = Vec::new();
    for co in &model.loops[cap.outer].coedges {
        let edge = &model.edges[co.edge].curve;
        let mut adjacent = model.faces.iter().enumerate().filter(|(_, f)| {
            model.loops[f.outer]
                .coedges
                .iter()
                .any(|c| c.edge == co.edge && c.reversed && c.trim().is_none())
        });
        let (source_face, wall) = adjacent
            .next()
            .ok_or_else(|| refused("Missing source rim wall"))?;
        if adjacent.next().is_some() || !wall.holes.is_empty() {
            return Err(refused("Expected one unperforated source rim wall"));
        }
        let mut retained_wall = wall.surface.clone();
        if retained_wall.degree_v != 1
            || retained_wall.knots_v != [0., 0., 1., 1.]
            || retained_wall.knots_u != edge.knots
            || retained_wall.degree_u != edge.degree
            || retained_wall.control_points.len() != edge.control_points.len()
        {
            return Err(refused("Expected a ruled wall matching the source edge"));
        }
        for ((row, w), (point, weight)) in retained_wall
            .control_points
            .iter_mut()
            .zip(&retained_wall.weights)
            .zip(edge.control_points.iter().zip(&edge.weights))
        {
            if row.len() != 2
                || row[1] != *point
                || row[0][..2] != point[..2]
                || point[2] != z
                || row[0][2] >= z - radius
                || w != &[*weight, *weight]
            {
                return Err(refused(
                    "Rim setback exceeds or differs from its vertical wall",
                ));
            }
            row[1][2] = z - radius;
        }
        retained_wall.validate()?;
        let mut planar = edge.clone();
        for p in &mut planar.control_points {
            p.truncate(2);
        }
        let strips =
            join_planar_rim_sections(&planar_rim_sections(&planar, z, radius, tolerance, cells)?)?;
        let mut cap_pcurves = Vec::new();
        for strip in &strips {
            let mut rail = strip.iso(Axis::V, 1.)?;
            for point in &mut rail.control_points {
                *point = vec![(point[0] - x) / (x1 - x), (point[1] - y) / (y1 - y)];
            }
            rail.validate()?;
            cap_pcurves.push(rail);
        }
        walls.push(RimWallTrim {
            source_edge: co.edge,
            source_face,
            retained_wall,
            strips,
            cap_pcurves,
        });
    }
    Ok(RimContourTrim { cap_face, walls })
}
