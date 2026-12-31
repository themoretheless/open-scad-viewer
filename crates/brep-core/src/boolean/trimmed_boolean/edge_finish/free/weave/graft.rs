//! Putting the pieces of the new face into the body in place of the edges.
use super::clear::{apart, clear};
use super::*;

/// What the edges of the old body become.
struct Staged {
    model: Model,
    /// New vertices of every split, on the left and on the right.
    corners: Vec<[usize; 2]>,
    /// New edges beside every piece.
    contacts: Vec<[usize; 2]>,
    renewed: BTreeSet<usize>,
    touched: BTreeSet<usize>,
}

impl Loom<'_, '_> {
    pub(super) fn body(
        &self,
        crossings: &[Crossing],
        pieces: Vec<Piece>,
        guard: &mut BudgetGuard,
    ) -> Result<Model> {
        let spine = &self.chain.spine;
        let source = spine.model;
        let mut base = source.clone();
        // A place for the ball at every split where no edge ends.
        let mut corners = Vec::new();
        for (i, split) in self.splits.iter().enumerate() {
            let mut pair = [0; 2];
            for (k, slot) in pair.iter_mut().enumerate() {
                let point = if let Some(p) = split.points[k] {
                    p
                } else {
                    let (piece, end) = (pieces.iter())
                        .find_map(|p| (p.splits[0] == i).then_some((p, 0)))
                        .or_else(|| {
                            let last = pieces.iter().find(|p| p.splits[1] == i);
                            last.map(|p| (p, p.contacts[k].control_points.len() - 1))
                        })
                        .ok_or_else(|| refused("A piece of the new face is missing"))?;
                    let p = &piece.contacts[k].control_points[end];
                    [p[0], p[1], p[2]]
                };
                *slot = base.vertices.len();
                base.vertices.push(Vertex { point });
            }
            corners.push(pair);
        }
        for piece in &pieces {
            let [i, j] = piece.splits;
            for k in (0..2).filter(|k| piece.still[*k]) {
                corners[j][k] = corners[i][k];
            }
        }
        // Edges that came to the old one end at the new face.
        let mut shares: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
        let mut moved = BTreeMap::new();
        for c in crossings {
            let split = if let Some(s) = self
                .seams
                .iter()
                .find(|s| (s.1.edge, s.1.end, s.1.side) == (c.edge, c.end, c.side))
            {
                s.0
            } else if c.joint == 0 {
                0
            } else {
                self.splits.len() - 1
            };
            let v = corners[split][c.side];
            base.edges[c.edge].vertices[c.end] = v;
            moved.insert(v, (c.point, [0.; 2]));
            let part = shares.entry(c.edge).or_insert([0., 1.]);
            part[c.end] = if c.end == 0 { c.share } else { 1. - c.share };
            if part[0] >= part[1] {
                return Err(too_far());
            }
        }
        let mut model = base.clone();
        let mut touched = leading_away(&base, &mut model, &shares, &moved, guard)?;
        let mut contacts = Vec::new();
        let mut renewed: BTreeSet<usize> = shares.keys().copied().collect();
        for piece in &pieces {
            touched.extend(piece.faces);
            contacts.push([0, 1].map(|k| {
                let ends = piece.splits.map(|s| corners[s][k]);
                renewed.insert(model.edges.len());
                model.edges.push(Edge {
                    degenerate: piece.still[k],
                    vertices: ends,
                    curve: piece.contacts[k].clone(),
                });
                model.edges.len() - 1
            }));
        }
        let mut staged = Staged {
            model,
            corners,
            contacts,
            renewed,
            touched,
        };
        let sections = self.sections(&mut staged, crossings, &pieces, guard)?;
        self.rewire(&mut staged, &pieces, &sections)?;
        self.faces(&mut staged, pieces, &sections)?;
        self.done(staged, guard)
    }

    /// The edges across the new face at every split, from the left side to the right, with
    /// their trims on the pieces before and after, and for an open end on the face there.
    fn sections(
        &self,
        staged: &mut Staged,
        crossings: &[Crossing],
        pieces: &[Piece],
        guard: &mut BudgetGuard,
    ) -> Result<Vec<Across>> {
        let spine = &self.chain.spine;
        let mut out = Vec::new();
        for (i, corners) in staged.corners.clone().into_iter().enumerate() {
            let before = pieces.iter().find(|p| p.splits[1] == i);
            let after = pieces.iter().find(|p| p.splits[0] == i);
            let (piece, start) = after
                .map(|p| (p, true))
                .or_else(|| before.map(|p| (p, false)))
                .ok_or_else(|| refused("A piece of the new face is missing"))?;
            let rows = piece.surface.control_points.len();
            let row = if start { 0 } else { rows - 1 };
            let [s0, s1] = domains(&piece.surface)[0];
            let clock = if start { s0 } else { s1 };
            // The row as the piece has it.
            let (points, weights) = (
                &piece.surface.control_points[row],
                &piece.surface.weights[row],
            );
            let mut flat = Vec::new();
            for (k, (p, w)) in points.iter().zip(weights).enumerate() {
                let middle = k == 1 && points.len() == 3;
                flat.extend(p.iter().map(|x| if middle { x * w } else { *x }));
                if middle {
                    flat.push(*w);
                }
            }
            let mut across = Across {
                edge: staged.model.edges.len(),
                curve: arc(&flat),
                trims: [
                    before.map(|p| {
                        let u = domains(&p.surface)[0][1];
                        straight([u, 1.], [u, 0.], [0., 1.])
                    }),
                    after.map(|p| {
                        let u = domains(&p.surface)[0][0];
                        straight([u, 1.], [u, 0.], [0., 1.])
                    }),
                ],
                end: None,
            };
            if before.is_none() || after.is_none() {
                let joint = if start { 0 } else { spine.links.len() };
                let pair = self.end(crossings, joint);
                self.close(&mut across, (piece, start, clock), pair, guard)?;
            }
            staged.renewed.insert(across.edge);
            staged.model.edges.push(Edge {
                degenerate: false,
                vertices: corners,
                curve: across.curve.clone(),
            });
            out.push(across);
        }
        Ok(out)
    }

    /// The section of the new face with the face across an open end.
    fn close(
        &self,
        across: &mut Across,
        (piece, start, clock): (&Piece, bool, f64),
        ends: [&Crossing; 2],
        guard: &mut BudgetGuard,
    ) -> Result<()> {
        let source = self.chain.spine.model;
        let on = |f: usize, e: usize| {
            super::super::super::nodes::boundary(source, f).any(|c| c.edge == e)
        };
        let other: Vec<usize> = (0..source.faces.len())
            .filter(|&f| on(f, ends[0].edge) && on(f, ends[1].edge) && !piece.faces.contains(&f))
            .collect();
        let &[face] = &other[..] else {
            return Err(refused(
                "The edge does not end at one face; finish the other edges there first",
            ));
        };
        let mut surface = source.faces[face].surface.clone();
        for axis in 0..2 {
            if closed(&surface)[axis] {
                surface = unrolled(&surface, axis)?;
            }
        }
        let carrier = Carrier::new(&surface)?;
        let points = ends.map(|c| c.point);
        let from = carrier.far_foot(points[0], [0.; 3], carrier.near(points[0])?)?[0];
        let own = Carrier::new(&piece.surface)?;
        let mut stations = Vec::new();
        // The section across the spine, if the face lies across it.
        let mut flat = true;
        let mut uv = from;
        for i in 0..=8 {
            let t = f64::from(i) / 8.;
            let p = piece_of(&across.curve, t)?;
            let Ok([next, _]) = carrier.far_foot(p, [0.; 3], uv) else {
                flat = false;
                break;
            };
            uv = next;
            flat = flat && dist(carrier.point(uv)?, p) <= self.fine;
            stations.push(crate::features::direct_edit::replace::section::Station {
                t,
                uv: [[clock, 1. - t], uv],
            });
        }
        let clocks = [0, 1].map(|k| piece.contacts[k].domain()[usize::from(!start)]);
        let mut old = across.curve.clone();
        if !flat || clocks != [clock; 2] {
            let middle = f64::midpoint(clocks[0], clocks[1]);
            let row = piece.surface.iso(nurbs_core::surface::Axis::U, middle)?;
            old = row.reverse()?;
            // From one end to the other over the middle section.
            let last = old.control_points.len() - 1;
            old.control_points[0] = points[0].to_vec();
            old.control_points[last] = points[1].to_vec();
            stations.clear();
        }
        let mut section = Section {
            carriers: [&own, &carrier],
            old: &old,
            shift: [[0.; 3]; 2],
            common: [0.; 3],
            stations,
            touches: Vec::new(),
        };
        if section.stations.is_empty() {
            section.walk([[clocks[0], 1.], from], guard)?;
            let curve = section.curve(points, self.fine, guard)?;
            let trim = section.pcurve(&curve, 0, 2. * self.fine, guard)?;
            across.trims[usize::from(start)] = Some(trim);
            across.curve = curve;
        }
        let mut trim = section.pcurve(&across.curve, 1, 2. * self.fine, guard)?;
        self.back(&mut trim, face);
        across.end = Some((face, trim));
        Ok(())
    }

    /// Back onto the one turn that a closed face has.
    fn back(&self, trim: &mut Curve, face: usize) {
        let own = &self.chain.spine.model.faces[face].surface;
        for (axis, around) in closed(own).into_iter().enumerate() {
            if !around {
                continue;
            }
            let [a, b] = domains(own)[axis];
            let values = || trim.control_points.iter().map(|p| p[axis]);
            let low = values().fold(f64::INFINITY, f64::min);
            let high = values().fold(f64::NEG_INFINITY, f64::max);
            let turns = ((f64::midpoint(low, high) - a) / (b - a)).floor() * (b - a);
            trim.control_points
                .iter_mut()
                .for_each(|p| p[axis] -= turns);
        }
    }

    /// The loops of the old faces: the new edges take the place of the chain, and an open
    /// end gets an edge between those that met there.
    fn rewire(&self, staged: &mut Staged, pieces: &[Piece], sections: &[Across]) -> Result<()> {
        let spine = &self.chain.spine;
        let source = spine.model;
        let n = spine.links.len();
        let link_of = |wire: usize, slot: usize| {
            spine.links.iter().enumerate().find_map(|(i, l)| {
                let side = l
                    .uses
                    .iter()
                    .position(|u| (u.wire, u.slot) == (wire, slot))?;
                Some((i, side))
            })
        };
        let tips = [spine.joint(0), spine.joint(n)];
        for (wire, record) in source.loops.iter().enumerate() {
            let mut fresh = Vec::new();
            let mut changed = false;
            for (slot, c) in record.coedges.iter().enumerate() {
                if let Some((link, side)) = link_of(wire, slot) {
                    changed = true;
                    self.beside(staged, pieces, (link, side), c.reversed, &mut fresh)?;
                    continue;
                }
                fresh.push(staged.model.loops[wire].coedges[slot].clone());
                let after = (slot + 1) % record.coedges.len();
                if spine.closed || link_of(wire, after).is_some() {
                    continue;
                }
                let head = source.edges[c.edge].vertices[usize::from(!c.reversed)];
                for (end, tip) in tips.into_iter().enumerate() {
                    let across = &sections[[0, sections.len() - 1][end]];
                    let Some((face, trim)) = &across.end else {
                        continue;
                    };
                    let own = super::super::super::nodes::boundary(source, *face)
                        .any(|x| std::ptr::eq(x, c));
                    if head != tip || !own {
                        continue;
                    }
                    changed = true;
                    // It starts where the edge before it ends now.
                    let at = staged.model.edges[c.edge].vertices[usize::from(!c.reversed)];
                    let split = [0, sections.len() - 1][end];
                    let reversed = staged.corners[split][0] != at;
                    let trim = if reversed {
                        trim.reverse()?
                    } else {
                        trim.clone()
                    };
                    fresh.push(brep_topology::Coedge::new(across.edge, reversed, trim));
                    staged.touched.insert(*face);
                }
            }
            if changed {
                staged.model.loops[wire].coedges = fresh;
            }
        }
        Ok(())
    }

    /// The new edges in place of a link, if its region of the side starts with it.
    fn beside(
        &self,
        staged: &Staged,
        pieces: &[Piece],
        (link, side): (usize, usize),
        reversed: bool,
        out: &mut Vec<Coedge>,
    ) -> Result<()> {
        let n = self.chain.spine.links.len();
        let joints: BTreeSet<usize> = (self.seams.iter())
            .filter(|s| s.1.side == side)
            .map(|s| s.1.joint % n)
            .collect();
        let last = |l: usize| {
            let next = (l + 1) % n;
            joints.contains(&next)
                || (joints.is_empty() && next == 0)
                || (!self.chain.spine.closed && l + 1 == n)
        };
        let first = |l: usize| {
            joints.contains(&l)
                || (joints.is_empty() && l == 0)
                || (!self.chain.spine.closed && l == 0)
        };
        // Loops may run along the chain or against it.
        let back = reversed == self.chain.spine.links[link].forward;
        let leads = if back { last(link) } else { first(link) };
        if !leads {
            return Ok(());
        }
        // The joint where the region begins.
        let mut begin = link;
        while !first(begin) {
            begin = (begin + n - 1) % n;
        }
        let region = joints.contains(&begin).then_some(begin);
        let mut own: Vec<usize> = (0..pieces.len())
            .filter(|&p| pieces[p].regions[side].map(|j| j % n) == region)
            .collect();
        // From the split of the region on, around a closed chain.
        if let Some(at) = region.and_then(|r| {
            (self.seams.iter())
                .find(|s| s.1.side == side && s.1.joint % n == r)
                .map(|s| s.0)
        }) {
            let from = own.iter().position(|&p| pieces[p].splits[0] == at);
            own.rotate_left(from.unwrap_or(0));
        }
        if back {
            own.reverse();
        }
        for p in own.into_iter().filter(|p| !pieces[*p].still[side]) {
            let trim = &pieces[p].trims[side];
            let trim = if back { trim.reverse()? } else { trim.clone() };
            out.push(brep_topology::Coedge::new(
                staged.contacts[p][side],
                back,
                trim,
            ));
        }
        Ok(())
    }

    /// The new faces themselves.
    fn faces(&self, staged: &mut Staged, pieces: Vec<Piece>, sections: &[Across]) -> Result<()> {
        let source = self.chain.spine.model;
        let beside = pieces[0].faces[0];
        let shell = (source.shells.iter())
            .position(|s| s.faces.iter().any(|u| u.face == beside))
            .ok_or_else(|| refused("The edge belongs to no body"))?;
        for (i, piece) in pieces.into_iter().enumerate() {
            let line = |v: f64, k: usize| {
                let [a, b] = piece.contacts[k].domain();
                straight([a, v], [b, v], [a, b])
            };
            let missing = || refused("A section of the new face is missing");
            let [from, to] = piece.splits;
            let start = sections[from].trims[1].clone().ok_or_else(missing)?;
            let stop = sections[to].trims[0].clone().ok_or_else(missing)?;
            let [left, right] = staged.contacts[i];
            let use_ = brep_topology::Coedge::new;
            let coedges = vec![
                use_(right, false, line(0., 1)),
                use_(sections[to].edge, true, stop.reverse()?),
                use_(left, true, line(1., 0).reverse()?),
                use_(sections[from].edge, false, start),
            ];
            let model = &mut staged.model;
            let face = model.faces.len();
            let outer = model.loops.len();
            model.loops.push(Loop { coedges });
            model.faces.push(Face {
                surface: piece.surface,
                outer,
                holes: Vec::new(),
            });
            model.shells[shell].faces.push(FaceUse {
                face,
                reversed: false,
            });
            staged.touched.insert(face);
        }
        Ok(())
    }

    fn done(&self, staged: Staged, guard: &mut BudgetGuard) -> Result<Model> {
        let Staged {
            mut model,
            renewed,
            touched,
            ..
        } = staged;
        let spine = &self.chain.spine;
        let source = spine.model;
        for &f in &touched {
            model.faces[f].surface = room_for(&model, f, None, f)?;
            settle(&mut model, f, &renewed);
        }
        let tolerance = source.tolerance_mm.max(ROOM * self.fine);
        certify(&model, &renewed, None, 8. * tolerance, guard)?;
        model.tolerance_mm = tolerance;
        apart(&model, &renewed, &touched, guard)?;
        clear(
            &model,
            (
                source.faces.len(),
                self.chain.inner,
                matches!(self.chain.finish, Finish::Smooth { .. }),
            ),
            guard,
        )?;
        model.install_placeholder_ids();
        let links: BTreeSet<usize> = spine.links.iter().map(|l| l.edge).collect();
        // Where the ball turns about a point, one of two new vertices is left over.
        let used: BTreeSet<usize> = (model.edges.iter().enumerate())
            .filter(|(e, _)| !links.contains(e))
            .flat_map(|(_, e)| e.vertices)
            .collect();
        let joints = (0..model.vertices.len())
            .filter(|v| !used.contains(v))
            .collect();
        let none = BTreeSet::new();
        let mut out = compact(&model, &none, &none, &links, &joints)?;
        out.inherit_topology_ids(&[source]);
        out.validate()?;
        crate::solid_audit::audit_measured_solid(&out)?;
        Ok(out)
    }
}

/// An edge across the new face.
struct Across {
    edge: usize,
    curve: Curve,
    /// On the pieces before and after it.
    trims: [Option<Curve>; 2],
    /// The face across an open end with the trim there.
    end: Option<(usize, Curve)>,
}
