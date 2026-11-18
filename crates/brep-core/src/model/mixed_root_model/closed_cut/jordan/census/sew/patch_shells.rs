//! Assembly of oriented Boolean patches into topologically closed shells.
use super::{
    MixedBrep, MixedEdge, MixedPcurve, MixedTopology, PairedBooleanPatches, Result, RootSewIndex,
    bounds_separated, carrier_bounds, unproved,
};
use brep_topology::{FaceUse, Shell};

impl PairedBooleanPatches {
    /// Integrate the signed volume of a shell bounded by two paired SS faces.
    /// Material orientation is preserved, so cavity shells yield negative flux.
    pub fn paired_shell_signed_volume(
        &self,
        shell: usize,
        tolerance_mm: f64,
        limits: super::RootBoundaryVolumeLimits,
    ) -> Result<super::RootBoundaryVolumeReport> {
        let model = self.sew_closed_shells(tolerance_mm)?;
        let topology = model.topology();
        let shell = topology
            .shells
            .get(shell)
            .ok_or_else(|| unproved("Boolean shell does not exist"))?;
        let mut faces: [FaceUse; 2] = shell
            .faces
            .clone()
            .try_into()
            .map_err(|_| unproved("Signed root volume needs two paired SS faces"))?;
        let first = &topology.faces[faces[0].face];
        if matches!(&topology.loops[first.outer].coedges[0].pcurve, MixedPcurve::Root(p) if p.support == 1)
        {
            faces.swap(0, 1);
        }
        super::volume::root_shell_volume(topology, &faces, limits)
    }

    /// Integrate signed flux over the selected closed shell's finite UV faces.
    pub fn shell_signed_volume(
        &self,
        shell: usize,
        tolerance_mm: f64,
        tolerance_uv: f64,
        limits: super::RootBoundaryVolumeLimits,
    ) -> Result<super::RootBoundaryVolumeReport> {
        let layouts = self.arrangements().map(|layout| layout.model());
        let sources = (0..2).map(|side| {
            let cut_faces = self.regions[side].iter().map(|region| FaceUse {
                face: region.face(),
                reversed: region.material().boolean_material().reversed_surface(),
            });
            (layouts[side], cut_faces.chain(self.uncut[side].iter().cloned()).collect())
        });
        let (model, maps) = MixedBrep::sew_retained_faces_with_maps(sources, tolerance_mm)?;
        let domains = [(layouts[0], &maps[0], None), (layouts[1], &maps[1], None)];
        model.signed_resewn_shell_volume(shell, &domains, tolerance_uv, limits)
    }

    /// Compute complete ray parity against one selected shell. Crossing
    /// provenance indexes the face uses of that shell in sewing order.
    /// Interpreting parity as containment requires an embedded shell.
    pub fn classify_shell_point(
        &self,
        shell: usize,
        tolerance_mm: f64,
        point: [f64; 3],
        directions: &[[f64; 3]],
        limits: super::RootSolidPointLimits,
    ) -> Result<super::RootSolidPointReport> {
        let model = self.sew_closed_shells(tolerance_mm)?;
        let topology = model.topology();
        let shell = topology
            .shells
            .get(shell)
            .ok_or_else(|| unproved("Boolean shell does not exist"))?;
        super::volume::shell_point(topology, shell, point, directions, limits, true)
    }

    /// Determine whether the full source shell lies inside the target.
    /// Disjoint, connected shells have constant target parity along the source.
    pub fn shell_is_inside(
        &self,
        source: usize,
        target: usize,
        tolerance_mm: f64,
        directions: &[[f64; 3]],
        limits: super::RootMaterialBoxLimits,
    ) -> Result<bool> {
        if source == target {
            return Err(unproved("Shell containment needs two distinct shells"));
        }
        let model = self.sew_disjoint_shells(tolerance_mm)?;
        shell_is_inside(model.topology(), source, target, directions, limits)
    }

    /// XOR consists of two directed differences. Their interiors are
    /// disjoint by the Boolean truth table, but their boundaries may share an
    /// SS contour. Sew each material side before concatenating the two models.
    pub(super) fn assemble_symmetric_difference(
        self,
        tolerance_mm: f64,
        directions: &[[f64; 3]],
        containment: super::RootMaterialBoxLimits,
        volume: super::RootBoundaryVolumeLimits,
    ) -> Result<(MixedBrep, [f64; 2])> {
        let halves = self.into_directed_differences()?;
        // Split the tolerance between both differences and reserve room for rounding.
        let limit = super::RootBoundaryVolumeLimits {
            absolute_error: volume.absolute_error / 2.1,
            ..volume
        };
        let [first, second] = halves;
        let (a, [a_lo, a_hi]) =
            first.assemble_bodies(tolerance_mm, directions, containment, limit)?;
        let (b, [b_lo, b_hi]) =
            second.assemble_bodies(tolerance_mm, directions, containment, limit)?;
        combine_boolean_differences((a, [a_lo, a_hi]), (b, [b_lo, b_hi]), volume)
    }

    pub(super) fn into_directed_differences(self) -> Result<[Self; 2]> {
        let PairedBooleanPatches {
            layouts,
            regions,
            uncut,
        } = self;
        let mut halves = [
            Self {
                layouts: layouts.clone(),
                regions: [Vec::new(), Vec::new()],
                uncut: [Vec::new(), Vec::new()],
            },
            Self {
                layouts,
                regions: [Vec::new(), Vec::new()],
                uncut: [Vec::new(), Vec::new()],
            },
        ];
        for (side, (regions, uncut)) in regions.into_iter().zip(uncut).enumerate() {
            for region in regions {
                let reverse = region
                    .material()
                    .boolean_material()
                    .reverse_material_normal();
                halves[side ^ usize::from(reverse)].regions[side].push(region);
            }
            let topology = halves[0].layouts[side].model().topology();
            let mut original_normals = vec![None; topology.faces.len()];
            for use_ in topology.shells.iter().flat_map(|shell| &shell.faces) {
                original_normals[use_.face] = Some(use_.reversed);
            }
            for face in uncut {
                let original = original_normals[face.face]
                    .ok_or_else(|| unproved("XOR face has no original material orientation"))?;
                halves[side ^ usize::from(face.reversed != original)].uncut[side].push(face);
            }
        }
        Ok(halves)
    }

    /// Assemble material bodies using the complete containment forest and the
    /// independently integrated signed flux of each oriented boundary.
    pub fn assemble_bodies(
        &self,
        tolerance_mm: f64,
        directions: &[[f64; 3]],
        containment: super::RootMaterialBoxLimits,
        volume: super::RootBoundaryVolumeLimits,
    ) -> Result<(MixedBrep, [f64; 2])> {
        let model = self.sew_closed_shells(tolerance_mm)?;
        admit_disjoint_boolean_shells(model, directions, containment, volume)
    }

    /// Sew closed shells whose boundaries are pairwise disjoint.
    ///
    /// The admitted operands account for same-source contacts. The full SS
    /// census accounts for contacts between the two cut supports, and the
    /// material box covers exclude any opposing contacts on uncut faces.
    /// With those covers, any remaining inter-shell contact must be represented
    /// by shared topology. Ordinary edges already connect their incident faces
    /// into one shell, so check for contacts that survive only at vertices.
    pub fn sew_disjoint_shells(&self, tolerance_mm: f64) -> Result<MixedBrep> {
        let model = self.sew_closed_shells(tolerance_mm)?;
        require_separate_shell_vertices(model.topology())?;
        Ok(model)
    }

    /// Sew the closed SS selection together with oriented completion patches,
    /// including output from the open SS material selector. Replacements name
    /// uncut faces in the respective arrangements. The caller supplies the
    /// completed material selection and certifies embedding separately.
    pub fn sew_closed_shells_with_completion<'a>(
        &'a self,
        replaced_uncut: [&[usize]; 2],
        completion: impl IntoIterator<Item = (&'a MixedBrep, Vec<FaceUse>)>,
        max_pairs: usize,
        tolerance_mm: f64,
    ) -> Result<(MixedBrep, Vec<RetainedFaceMap>)> {
        let mut sources = Vec::new();
        for (side, replaced) in replaced_uncut.into_iter().enumerate() {
            let mut omitted = std::collections::BTreeSet::new();
            for &face in replaced {
                if !omitted.insert(face) || !self.uncut[side].iter().any(|use_| use_.face == face) {
                    return Err(unproved("Completion must replace distinct selected uncut faces"));
                }
            }
            let cut = self.regions[side].iter().map(|region| FaceUse {
                face: region.face(),
                reversed: region.material().boolean_material().reversed_surface(),
            });
            let uncut = self.uncut[side].iter().filter(|use_| !omitted.contains(&use_.face)).cloned();
            sources.push((self.layouts[side].model(), cut.chain(uncut).collect()));
        }
        sources.extend(completion);
        MixedBrep::sew_retained_faces_automatic(&sources, max_pairs, tolerance_mm)
    }

    /// Sew the selected faces by original topological identity and exact SS
    /// edges. Returns validated closed shells with body roles still unassigned.
    pub fn sew_closed_shells(&self, tolerance_mm: f64) -> Result<MixedBrep> {
        let sources = (0..2).map(|side| {
            let source = self.layouts[side].model().topology();
            let cut_faces = self.regions[side].iter().map(|region| FaceUse {
                face: region.face(),
                reversed: region.material().boolean_material().reversed_surface(),
            });
            (source, cut_faces.chain(self.uncut[side].iter().cloned()))
        });
        sew_selected_shells(sources, tolerance_mm)
    }
}

pub(super) fn combine_boolean_differences(
    (a, [a_lo, a_hi]): (MixedBrep, [f64; 2]),
    (b, [b_lo, b_hi]): (MixedBrep, [f64; 2]),
    volume: super::RootBoundaryVolumeLimits,
) -> Result<(MixedBrep, [f64; 2])> {
    use nurbs_core::interval_eval::Interval;

    if a.topology().bodies.is_empty() {
        return Ok((b, [b_lo, b_hi]));
    }
    if b.topology().bodies.is_empty() {
        return Ok((a, [a_lo, a_hi]));
    }
    let total = Interval::new(a_lo, a_hi)?.add(Interval::new(b_lo, b_hi)?)?;
    if total.lo <= 0.
        || Interval::point(total.hi).sub(Interval::point(total.lo))?.hi > volume.absolute_error
    {
        return Err(unproved(
            "Boolean XOR material volume does not meet accuracy",
        ));
    }
    let (model, _) = a.concatenate(&b)?.into_parts();
    Ok((model, [total.lo, total.hi]))
}

/// Admit bodies after the caller has established an embedded boundary.
pub(super) fn admit_disjoint_boolean_shells(
    model: MixedBrep,
    directions: &[[f64; 3]],
    containment: super::RootMaterialBoxLimits,
    mut volume: super::RootBoundaryVolumeLimits,
) -> Result<(MixedBrep, [f64; 2])> {
    use brep_topology::Body;
    use nurbs_core::interval_eval::Interval;

    let mut topology = model.topology;
    require_separate_shell_vertices(&topology)?;
    let count = topology.shells.len();
    if count > 64 || !volume.absolute_error.is_finite() || volume.absolute_error <= 0. {
        return Err(unproved(
            "Invalid Boolean body shell count or volume accuracy",
        ));
    }
    if count == 0 {
        return Ok((MixedBrep::from_topology(topology)?, [0., 0.]));
    }
    let absolute_error = volume.absolute_error;
    if count > 1 {
        // Leave room for outward rounding when combining shell intervals.
        volume.absolute_error /= 2. * count as f64;
    }
    // A shell's bounded interior is also inside its boundary's control box.
    // A strict gap therefore rules out nesting without casting a ray.
    let bounds: Vec<_> = topology.shells.iter().map(|shell| {
        carrier_bounds(shell.faces.iter().map(|use_| &topology.faces[use_.face].surface))
    }).collect();
    let mut inside = vec![vec![false; count]; count];
    for (source, row) in inside.iter_mut().enumerate() {
        for (target, cell) in row.iter_mut().enumerate() {
            if source != target && !bounds_separated(&bounds[source], &bounds[target]) {
                *cell = shell_is_inside(&topology, source, target, directions, containment)?;
            }
        }
    }
    let (parents, depths) = super::volume::analyze_shell_nesting(&inside)?;

    let mut total = Interval::point(0.);
    for (shell, &depth) in topology.shells.iter().zip(&depths) {
        let report = super::volume::shell_volume(
            &topology,
            &shell.faces,
            Some(containment.point.tolerance_uv),
            volume,
        )?;
        let [lo, hi] = report
            .signed_bounds
            .filter(|_| report.accuracy_proven)
            .ok_or_else(|| unproved(&format!("Boolean body shell signed volume is unresolved: {report:?}")))?;
        if (depth % 2 == 0 && lo <= 0.) || (depth % 2 != 0 && hi >= 0.) {
            return Err(unproved(
                "Boolean shell material orientation disagrees with nesting",
            ));
        }
        total = total.add(Interval::new(lo, hi)?)?;
    }
    if total.lo <= 0.
        || Interval::point(total.hi).sub(Interval::point(total.lo))?.hi > absolute_error
    {
        return Err(unproved(
            "Boolean body positive volume or accuracy is unresolved",
        ));
    }

    for (outer_shell, &depth) in depths.iter().enumerate() {
        if depth % 2 == 0 {
            let inner_shells = parents
                .iter()
                .enumerate()
                .filter_map(|(i, &parent)| (parent == Some(outer_shell)).then_some(i))
                .collect();
            topology.bodies.push(Body {
                outer_shell,
                inner_shells,
            });
        }
    }
    Ok((MixedBrep::from_topology(topology)?, [total.lo, total.hi]))
}

/// Correspondence of retained original faces to one validated sewn topology.
pub struct RetainedFaceMap {
    source: crate::mixed_root_model::StorageSnapshot,
    target: crate::mixed_root_model::StorageSnapshot,
    faces: Vec<Option<usize>>,
}

impl RetainedFaceMap {
    pub fn source_matches(&self, model: &MixedBrep) -> bool {
        self.source == model.snapshot
    }

    pub fn target_matches(&self, model: &MixedBrep) -> bool {
        self.target == model.snapshot
    }

    pub fn face(&self, source: usize) -> Option<usize> {
        self.faces.get(source).copied().flatten()
    }
}

impl MixedBrep {
    /// Assemble selected, oriented faces into closed shells, retaining
    /// rational and algebraic edge carriers and their original UV uses.
    /// This operation establishes topology; material admission is separate.
    pub fn sew_retained_faces<'a>(
        sources: impl IntoIterator<Item = (&'a MixedBrep, Vec<FaceUse>)>,
        tolerance_mm: f64,
    ) -> Result<Self> {
        sew_selected_shells(
            sources.into_iter().map(|(model, faces)| (model.topology(), faces)),
            tolerance_mm,
        )
    }

    /// Sew exact rational rims between retained patches from independent
    /// sources. Each pair names two `[source, edge]` owners with the same
    /// oriented carrier and active interval under an exact affine parameter
    /// map. SS edges still use exact root selectors.
    pub fn sew_retained_faces_with_rims(
        sources: &[(&MixedBrep, Vec<FaceUse>)],
        rims: &[[[usize; 2]; 2]],
        tolerance_mm: f64,
    ) -> Result<(Self, Vec<RetainedFaceMap>)> {
        let mut exact_work = cad_predicates::MAX_WORK;
        let bindings = RimBindings::new(sources, rims, &mut exact_work)?;
        Self::sew_bound_faces(sources, bindings, tolerance_mm)
    }

    fn sew_bound_faces(
        sources: &[(&MixedBrep, Vec<FaceUse>)],
        bindings: RimBindings,
        tolerance_mm: f64,
    ) -> Result<(Self, Vec<RetainedFaceMap>)> {
        let (model, mappings) = sew_selected_faces(
            sources.iter().map(|(model, faces)| (model.topology(), faces.iter().cloned())),
            tolerance_mm,
            bindings,
        )?;
        let maps = sources.iter().zip(mappings).map(|((source, _), faces)| RetainedFaceMap {
            source: source.snapshot.clone(), target: model.snapshot.clone(), faces,
        }).collect();
        Ok((model, maps))
    }

    /// Find unique, oppositely traversed rational rims across retained
    /// patches and sew them alongside the exact implicit SS edges.
    pub fn sew_retained_faces_automatic(
        sources: &[(&MixedBrep, Vec<FaceUse>)],
        max_pairs: usize,
        tolerance_mm: f64,
    ) -> Result<(Self, Vec<RetainedFaceMap>)> {
        let mut exact_work = cad_predicates::MAX_WORK;
        let rims = discover_rim_pairs(sources, max_pairs, &mut exact_work)?;
        let bindings = RimBindings::new(sources, &rims, &mut exact_work)?;
        Self::sew_bound_faces(sources, bindings, tolerance_mm)
    }

    /// Sew retained faces and record their source ownership. Each source
    /// topology must be supplied once so its rational edges stay shared.
    pub fn sew_retained_faces_with_maps<'a>(
        sources: impl IntoIterator<Item = (&'a MixedBrep, Vec<FaceUse>)>,
        tolerance_mm: f64,
    ) -> Result<(Self, Vec<RetainedFaceMap>)> {
        let mut snapshots = Vec::new();
        let (model, mappings) = sew_selected_faces(
            sources.into_iter().map(|(model, faces)| {
                snapshots.push(model.snapshot.clone());
                (model.topology(), faces)
            }),
            tolerance_mm,
            RimBindings::default(),
        )?;
        let maps = snapshots.into_iter().zip(mappings).map(|(source, faces)| RetainedFaceMap {
            source,
            target: model.snapshot.clone(),
            faces,
        }).collect();
        Ok((model, maps))
    }
}

/// Copy retained faces from one topology per operand into closed shells.
/// Rational indices are local to that topology. Exact SS curves can be shared
/// across operands when both faces reference the same root-edge definition.
pub(super) fn sew_selected_shells<'a>(
    sources: impl IntoIterator<Item = (&'a MixedTopology, impl IntoIterator<Item = FaceUse>)>,
    tolerance_mm: f64,
) -> Result<MixedBrep> {
    Ok(sew_selected_faces(sources, tolerance_mm, RimBindings::default())?.0)
}

type SourceEntity = [usize; 2];

type RimEndpoints = [[u64; 3]; 2];

struct RetainedRim<'a> {
    owner: SourceEntity,
    ends: RimEndpoints,
    curve: &'a crate::Curve,
    range: [f64; 2],
    reversed: bool,
}

fn orient<T>(mut pair: [T; 2], reversed: bool) -> [T; 2] {
    if reversed {
        pair.reverse();
    }
    pair
}

// Verify the affine clock in exact arithmetic, including knots outside the
// active period. Reverse the poles along with the knot order.
fn same_rim_interval(
    a: &crate::Curve,
    ra: [f64; 2],
    b: &crate::Curve,
    rb: [f64; 2],
    flipped: bool,
    remaining: &mut u64,
) -> Result<bool> {
    if !flipped && a == b {
        return Ok(ra == rb);
    }
    use crate::contact::rim_curve::{map_clock, same_curve};
    let matches_window = ra.into_iter().zip(orient(rb, flipped))
        .all(|(x, y)| map_clock(x, a.domain(), b.domain(), flipped) == Some(y));
    if !matches_window {
        return Ok(false);
    }
    same_curve(a, b, flipped, remaining)
}

fn discover_rim_pairs(
    sources: &[(&MixedBrep, Vec<FaceUse>)],
    max_pairs: usize,
    remaining: &mut u64,
) -> Result<Vec<[SourceEntity; 2]>> {
    if !(1..=1_000_000).contains(&max_pairs) {
        return Err(unproved("Automatic rim pairing needs a bounded pair budget"));
    }
    let mut candidates = std::collections::BTreeMap::<RimEndpoints, Vec<RetainedRim<'_>>>::new();
    for (side, (model, selected)) in sources.iter().enumerate() {
        let topology = model.topology();
        let mut uses = vec![None; topology.edges.len()];
        let mut repeated = vec![false; topology.edges.len()];
        for use_ in selected {
            let face = topology.faces.get(use_.face)
                .ok_or_else(|| unproved("Automatic rim source face is absent"))?;
            for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &topology.loops[wire].coedges {
                    let edge = &topology.edges[coedge.edge];
                    let MixedEdge::Rational(curve) = &edge.curve else { continue };
                    if edge.degenerate {
                        continue;
                    }
                    let mut range = coedge.trim().map_or_else(|| curve.domain(), |trim| trim.curve_parameter);
                    range.sort_by(f64::total_cmp);
                    if uses[coedge.edge].replace((range, use_.reversed ^ coedge.reversed)).is_some() {
                        repeated[coedge.edge] = true;
                    }
                }
            }
        }
        for (id, use_) in uses.into_iter().enumerate() {
            let Some((range, reversed)) = use_ else { continue };
            if repeated[id] {
                continue;
            }
            let edge = &topology.edges[id];
            let [a, b] = edge.vertices.map(|v| &topology.vertices[v].point);
            let (super::MixedVertex::Rational(a), super::MixedVertex::Rational(b)) = (a, b)
                else { continue };
            let MixedEdge::Rational(curve) = &edge.curve else { unreachable!() };
            let ends = [a, b].map(|point| point.map(|x| if x == 0. { 0 } else { x.to_bits() }));
            let mut key = ends;
            key.sort_unstable();
            candidates.entry(key).or_default().push(RetainedRim {
                owner: [side, id], ends, curve, range, reversed,
            });
        }
    }
    let mut pairs = Vec::new();
    let mut tested = 0;
    for rims in candidates.values() {
        let mut matches = vec![None; rims.len()];
        for (i, a) in rims.iter().enumerate() {
            for (j, b) in rims[..i].iter().enumerate() {
                if tested == max_pairs {
                    return Err(unproved("Automatic rim pairing exhausted its pair budget"));
                }
                tested += 1;
                let flipped = a.reversed == b.reversed;
                if a.owner[0] == b.owner[0] || a.ends != orient(b.ends, flipped)
                    || !same_rim_interval(a.curve, a.range, b.curve, b.range, flipped, remaining)?
                {
                    continue;
                }
                if matches[i].replace(j).is_some() || matches[j].replace(i).is_some() {
                    return Err(unproved("Automatic rim pairing found multiple exact counterparts"));
                }
                pairs.push([b.owner, a.owner]);
            }
        }
    }
    Ok(pairs)
}

#[derive(Default)]
struct RimBindings {
    edges: std::collections::BTreeMap<SourceEntity, SourceEntity>,
    vertices: std::collections::BTreeMap<SourceEntity, SourceEntity>,
    remapped: std::collections::BTreeMap<SourceEntity, ([f64; 2], bool)>,
}

impl RimBindings {
    fn new(
        sources: &[(&MixedBrep, Vec<FaceUse>)],
        pairs: &[[SourceEntity; 2]],
        remaining: &mut u64,
    ) -> Result<Self> {
        let mut result = Self::default();
        for &[a, b] in pairs {
            if a[0] == b[0] || result.edges.contains_key(&a) || result.edges.contains_key(&b) {
                return Err(unproved("Rim pairs must name distinct independent edge owners"));
            }
            let edge = |[side, id]: SourceEntity| -> Result<_> {
                let (model, faces) = sources.get(side).ok_or_else(|| unproved("Rim source is absent"))?;
                let topology = model.topology();
                let edge = topology.edges.get(id).filter(|edge| !edge.degenerate)
                    .ok_or_else(|| unproved("Rim edge is absent or degenerate"))?;
                let mut uses = Vec::new();
                for selection in faces {
                    let face = topology.faces.get(selection.face)
                        .ok_or_else(|| unproved("Retained rim face is absent"))?;
                    for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                        uses.extend(topology.loops[wire].coedges.iter().filter(|c| c.edge == id)
                            .map(|c| (c, c.reversed ^ selection.reversed)));
                    }
                }
                let [(coedge, reversed)] = uses.as_slice() else {
                    return Err(unproved("A paired rim needs one retained use per source"));
                };
                let range = coedge.trim().map(|trim| {
                    let mut range = trim.curve_parameter;
                    range.sort_by(f64::total_cmp);
                    range
                });
                Ok((topology, edge, range, *reversed))
            };
            let (first, ea, range_a, reversed_a) = edge(a)?;
            let (second, eb, range_b, reversed_b) = edge(b)?;
            let (MixedEdge::Rational(ca), MixedEdge::Rational(cb)) = (&ea.curve, &eb.curve) else {
                return Err(unproved("Explicit rim bindings require original rational carriers"));
            };
            let flipped = reversed_a == reversed_b;
            let range_a = range_a.unwrap_or_else(|| ca.domain());
            let range_b = range_b.unwrap_or_else(|| cb.domain());
            if !same_rim_interval(ca, range_a, cb, range_b, flipped, remaining)? {
                return Err(unproved("Paired rims differ in their original oriented curve or active use"));
            }
            let canonical = a.min(b);
            result.edges.insert(a, canonical);
            result.edges.insert(b, canonical);
            if a < b {
                result.remapped.insert(b, (range_a, flipped));
            } else {
                result.remapped.insert(a, (range_b, flipped));
            }
            for (v, w) in ea.vertices.into_iter().zip(orient(eb.vertices, flipped)) {
                match (&first.vertices[v].point, &second.vertices[w].point) {
                    (super::MixedVertex::Rational(p), super::MixedVertex::Rational(q)) if p == q => {}
                    _ => return Err(unproved("Paired rims have different original endpoints")),
                }
                let a = result.vertex_key([a[0], v]);
                let b = result.vertex_key([b[0], w]);
                if a != b {
                    result.vertices.insert(a.max(b), a.min(b));
                }
            }
        }
        Ok(result)
    }

    fn vertex_key(&self, mut vertex: SourceEntity) -> SourceEntity {
        while let Some(&parent) = self.vertices.get(&vertex) {
            vertex = parent;
        }
        vertex
    }
}

fn sew_selected_faces<'a>(
    sources: impl IntoIterator<Item = (&'a MixedTopology, impl IntoIterator<Item = FaceUse>)>,
    tolerance_mm: f64,
    rims: RimBindings,
) -> Result<(MixedBrep, Vec<Vec<Option<usize>>>)> {
    if !tolerance_mm.is_finite() || tolerance_mm <= 0. {
        return Err(unproved(
            "Boolean shell assembly needs positive finite tolerance",
        ));
    }
    let mut target = MixedTopology {
        vertices: Vec::new(),
        edges: Vec::new(),
        loops: Vec::new(),
        faces: Vec::new(),
        shells: Vec::new(),
        bodies: Vec::new(),
        tolerance_mm,
    };
    let mut face_uses = Vec::new();
    let mut root_index = RootSewIndex::default();
    let mut mappings = Vec::new();
    let mut paired_edges = std::collections::BTreeMap::new();
    let mut rational_vertices = std::collections::BTreeMap::new();
    for (side, (source, selected_faces)) in sources.into_iter().enumerate() {
        // Original indices remain local unless a rim or root selector joins them.
        let mut vertices = vec![None; source.vertices.len()];
        let mut edges = vec![None; source.edges.len()];
        let mut mapping = vec![None; source.faces.len()];
        for face_use in selected_faces {
            let id = face_use.face;
            let mut face = source.faces.get(id)
                .ok_or_else(|| unproved("Retained face index is outside its source topology"))?
                .clone();
            if mapping[id].replace(target.faces.len()).is_some() {
                return Err(unproved("Retained source face appears twice"));
            }
            for loop_id in std::iter::once(&mut face.outer).chain(&mut face.holes) {
                let mut wire = source.loops[*loop_id].clone();
                for coedge in &mut wire.coedges {
                    let old_id = coedge.edge;
                    let remapped = rims.remapped.get(&[side, old_id]);
                    let (edge_id, reversed) = if let Some(binding) = edges[old_id] {
                        binding
                    } else {
                        let old = &source.edges[old_id];
                        let rim = rims.edges.get(&[side, old_id]);
                        let binding = if let Some(&id) = rim.and_then(|rim| paired_edges.get(rim)) {
                            (id, remapped.is_some_and(|&(_, flipped)| flipped))
                        } else {
                            let binding = match &old.curve {
                                MixedEdge::Root(root) => root_index.insert_edge(&mut target, root)?,
                                MixedEdge::Rational(_) | MixedEdge::RestrictedRim(_) => {
                                    let mut edge = old.clone();
                                    edge.vertices = old.vertices.map(|vertex| {
                                        *vertices[vertex].get_or_insert_with(|| {
                                            match &source.vertices[vertex].point {
                                                super::MixedVertex::Root(point) => root_index.insert_vertex(&mut target, point),
                                                super::MixedVertex::Rational(_) => {
                                                    let key = rims.vertex_key([side, vertex]);
                                                    *rational_vertices.entry(key).or_insert_with(|| {
                                                        target.vertices.push(source.vertices[vertex].clone());
                                                        target.vertices.len() - 1
                                                    })
                                                }
                                            }
                                        })
                                    });
                                    target.edges.push(edge);
                                    (target.edges.len() - 1, false)
                                }
                            };
                            if let Some(&rim) = rim {
                                paired_edges.insert(rim, binding.0);
                            }
                            binding
                        };
                        edges[old_id] = Some(binding);
                        binding
                    };
                    if let Some((&(range, _), mut trim)) = remapped.zip(coedge.trim()) {
                        let decreasing = trim.curve_parameter[0] > trim.curve_parameter[1];
                        trim.curve_parameter = if decreasing { [range[1], range[0]] } else { range };
                        *coedge = if coedge.edge_interval().is_some() {
                            coedge.clone().with_edge_interval(trim)?
                        } else {
                            coedge.clone().with_trim(trim)?
                        };
                    }
                    coedge.edge = edge_id;
                    coedge.reversed ^= reversed;
                    if let MixedPcurve::Root(pcurve) = &mut coedge.pcurve {
                        pcurve.world_edge = edge_id;
                        pcurve.reversed = coedge.reversed;
                    }
                }
                *loop_id = target.loops.len();
                target.loops.push(wire);
            }
            face_uses.push(FaceUse {
                face: target.faces.len(),
                reversed: face_use.reversed,
            });
            target.faces.push(face);
        }
        mappings.push(mapping);
    }

    let mut incident = vec![Vec::new(); target.edges.len()];
    for face_use in &face_uses {
        let face = &target.faces[face_use.face];
        for loop_id in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for coedge in &target.loops[loop_id].coedges {
                if !target.edges[coedge.edge].degenerate {
                    incident[coedge.edge].push(face_use.face);
                }
            }
        }
    }
    let mut adjacent = vec![Vec::new(); face_uses.len()];
    for (edge, uses) in target.edges.iter().zip(incident) {
        if edge.degenerate {
            continue;
        }
        let [a, b] = uses.as_slice() else {
            return Err(unproved(
                "Boolean shell edge needs exactly two incident uses",
            ));
        };
        adjacent[*a].push(*b);
        adjacent[*b].push(*a);
    }
    let mut seen = vec![false; face_uses.len()];
    for first in 0..face_uses.len() {
        if seen[first] {
            continue;
        }
        let mut faces = Vec::new();
        let mut pending = vec![first];
        while let Some(face) = pending.pop() {
            if !std::mem::replace(&mut seen[face], true) {
                faces.push(face_uses[face].clone());
                pending.extend_from_slice(&adjacent[face]);
            }
        }
        target.shells.push(Shell {
            faces,
            closed: true,
        });
    }
    Ok((MixedBrep::from_topology(target)?, mappings))
}

/// All rational vertices preserve source identity, while the sewn SS edges
/// share exact root selectors across the two operands.
fn require_separate_shell_vertices(topology: &MixedTopology) -> Result<()> {
    let mut owner = vec![None; topology.vertices.len()];
    for (shell_id, shell) in topology.shells.iter().enumerate() {
        for use_ in &shell.faces {
            let face = &topology.faces[use_.face];
            for loop_id in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for coedge in &topology.loops[loop_id].coedges {
                    for vertex in topology.edges[coedge.edge].vertices {
                        if owner[vertex]
                            .replace(shell_id)
                            .is_some_and(|other| other != shell_id)
                        {
                            return Err(unproved("Boolean shells touch at a shared vertex"));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn shell_is_inside(
    topology: &MixedTopology,
    source: usize,
    target: usize,
    directions: &[[f64; 3]],
    limits: super::RootMaterialBoxLimits,
) -> Result<bool> {
    let source = topology
        .shells
        .get(source)
        .ok_or_else(|| unproved("Containment source shell does not exist"))?;
    let target = topology
        .shells
        .get(target)
        .ok_or_else(|| unproved("Containment target shell does not exist"))?;
    let face = &topology.faces[source.faces[0].face];
    let coedge = &topology.loops[face.outer].coedges[0];
    let bounds = match &coedge.pcurve {
        MixedPcurve::Root(_) => {
            let edge = &topology.edges[coedge.edge];
            let super::MixedVertex::Root(point) = &topology.vertices[edge.vertices[0]].point else {
                return Err(unproved("Containment SS rim has no exact vertex"));
            };
            point.enclose(limits.point.geometry)?.world
        }
        MixedPcurve::RestrictedRim(_) => {
            return Err(unproved("Containment requires a restricted rim witness"));
        }
        MixedPcurve::Rational(pcurve) => {
            use nurbs_core::{curve_distance, interval_eval::Interval};
            let range = coedge
                .trim()
                .map_or_else(|| pcurve.domain(), |trim| trim.pcurve_parameter);
            let parameter = range[0] * 0.5 + range[1] * 0.5;
            let span = (pcurve.degree..pcurve.control_points.len())
                .find(|&i| pcurve.knots[i] <= parameter && parameter < pcurve.knots[i + 1])
                .ok_or_else(|| unproved("Containment pcurve witness has no active span"))?;
            let uv = curve_distance::enclosure(pcurve, span, Interval::point(parameter))?;
            witness_surface_bounds(&face.surface, [[uv[0].lo, uv[0].hi], [uv[1].lo, uv[1].hi]])?
        }
    };
    let (report, _, _) =
        super::volume::shell_material_box(topology, target, bounds, directions, limits, true)?;
    report
        .parity
        .ok_or_else(|| unproved("Shell containment witness parity unresolved"))
}

fn witness_surface_bounds(surface: &crate::Surface, uv: [[f64; 2]; 2]) -> Result<[[f64; 2]; 3]> {
    use nurbs_core::interval_eval::{Interval, evaluate_surface_interval};

    let native = crate::boolean_robustness::surface_uv_domains(surface);
    let ranges = |axis: usize| {
        let [lo, hi] = uv[axis];
        let [first, last] = native[axis];
        if [surface.periodic_u, surface.periodic_v][axis] && (lo < first || hi > last) {
            if nurbs_core::periodic_trim::verify_surface_seam_identity(surface, axis)?.is_none() {
                return Err(unproved("Containment witness has no exact periodic seam identity"));
            }
            return super::super::periodic_cover_ranges(uv[axis], native[axis])
                .ok_or_else(|| unproved("Containment witness does not fit in one period"));
        }
        Ok(vec![[lo.max(first), hi.min(last)]])
    };
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    let [u_ranges, v_ranges] = [ranges(0)?, ranges(1)?];
    for [u0, u1] in u_ranges {
        for &[v0, v1] in &v_ranges {
            let image: [Interval; 3] =
                evaluate_surface_interval(surface, Interval::new(u0, u1)?, Interval::new(v0, v1)?)?
                    .try_into()
                    .map_err(|_| unproved("Containment witness must be spatial"))?;
            for (bound, value) in bounds.iter_mut().zip(image) {
                bound[0] = bound[0].min(value.lo);
                bound[1] = bound[1].max(value.hi);
            }
        }
    }
    Ok(bounds)
}

#[cfg(test)]
mod containment_witness_tests {
    use super::*;

    #[test]
    fn wrapped_containment_witness_encloses_both_sides_and_accepts_an_exact_seam_point() {
        let wall = super::super::super::finite_cover_tests::periodic_test_wall();
        let bounds = witness_surface_bounds(&wall, [[0.875, 1.125], [0.25, 0.75]]).unwrap();
        let translated = witness_surface_bounds(&wall, [[-0.125, 0.125], [0.25, 0.75]]).unwrap();
        assert_eq!(bounds, translated);
        for point in [[0., 0.5, 0.25], [0.5, 0., 0.75], [0., 0., 0.5]] {
            assert!(bounds.iter().zip(point).all(|([lo, hi], value)| *lo <= value && value <= *hi));
        }
        assert!(bounds[0][1] < 0.6 && bounds[1][1] < 0.6);
        assert_eq!(
            witness_surface_bounds(&wall, [[2., 2.], [0.5, 0.5]]).unwrap(),
            witness_surface_bounds(&wall, [[0., 0.], [0.5, 0.5]]).unwrap(),
        );
        let directions = [[0., 0., 1.], [1., 0.317, 0.173]];
        for (min, max, expected) in [
            ([-1.; 3], [2.; 3], true),
            ([2.; 3], [3.; 3], false),
        ] {
            let target = MixedBrep::from_legacy(&crate::cuboid(min, max).unwrap()).unwrap();
            let topology = target.topology();
            let (proof, _, _) = super::super::volume::shell_material_box(
                topology, &topology.shells[0], bounds, &directions, Default::default(), true,
            ).unwrap();
            assert_eq!(proof.parity, Some(expected));
        }
    }
}
