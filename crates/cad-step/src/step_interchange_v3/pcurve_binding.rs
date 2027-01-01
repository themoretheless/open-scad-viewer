//! Bind ordinary shared-support pcurves by continuous correspondence, not order.
use super::*;
/// One oriented use of an edge on a face support.
#[derive(Clone, Copy)]
pub(super) struct EdgeUse<'a> {
    pub world: &'a Curve,
    pub surface: &'a Surface,
    pub reversed: bool,
    /// The edge is a pole: its world curve is a single point.
    pub degenerate: bool,
}
impl DirectBuilder<'_> {
    pub(super) fn matching_pcurves(
        &mut self,
        associations: &Value,
        surface_id: usize,
        usage: parameter_edges::Use,
    ) -> Result<Vec<Curve>> {
        let mut matching = Vec::new();
        for p in list(associations, "SURFACE_CURVE pcurves")? {
            let (_, pa) = call(self.entities, one_ref(p, "SURFACE_CURVE pcurve")?)?;
            if pa.len() != 3 {
                return Err(refuse("Malformed PCURVE"));
            }
            if one_ref(&pa[1], "PCURVE surface")? == surface_id {
                let rep = one_ref(&pa[2], "PCURVE reference_to_curve")?;
                let mut curve_id = rep;
                if self.ap242_composition {
                    curve_id = chart_units::parameter_item(self.entities, curve_id)?;
                }
                // The export shares identical pcurves between coedges; build
                // each pcurve entity once and clone it for every use.
                let pcurve = if let Some(cached) = self.pcurve_cache.get(&curve_id) {
                    cached.clone()
                } else {
                    let built = if self.ap242_composition {
                        curve_v5(
                            self.entities,
                            curve_id,
                            2,
                            1.,
                            self.interior_point_selectors,
                        )?
                    } else {
                        curve(self.entities, curve_id, 2, 1.)?
                    };
                    self.pcurve_cache.insert(curve_id, built.clone());
                    built
                };
                // The same parameter geometry may be instanced on two charts
                // with different dimensional meanings. Cache unscaled data.
                matching.push(if self.ap242_composition {
                    if let Some(ellipse) = usage.ellipse
                        && let Some(arc) =
                            self.elliptic_lift(surface_id, curve_id, ellipse, &pcurve)?
                    {
                        matching.push(if usage.reversed { arc.reverse()? } else { arc });
                        continue;
                    }
                    let pc = chart_units::chart(
                        self.entities,
                        surface_id,
                        pcurve,
                        self.scale,
                        self.angle,
                    )?;
                    if let Some(bounded) = usage.bound(self, surface_id, curve_id, &pc)? {
                        bounded
                    } else if usage.reversed {
                        parameter_edges::loop_clock(self.entities, rep, pc)?
                    } else {
                        pc
                    }
                } else {
                    pcurve
                });
            }
        }
        if matching.is_empty() {
            return Err(refuse("No PCURVE corresponds to ADVANCED_FACE surface"));
        }
        Ok(matching)
    }
    pub(super) fn select_pcurve(
        &mut self,
        (id, surface_id): (usize, usize),
        kind: &str,
        matching: Vec<Curve>,
        edge: EdgeUse<'_>,
        require_exact: bool,
    ) -> Result<Curve> {
        let EdgeUse {
            world,
            surface,
            reversed,
            degenerate,
        } = edge;
        // Periodic shore and pole association retains the existing ordered
        // contract. World correspondence alone cannot choose a lifted UV shore.
        if matching.len() == 1 && kind != "SEAM_CURVE" {
            let pc = matching.into_iter().next().unwrap();
            let checked = verify_correspondence(
                world,
                &pc,
                surface,
                reversed,
                self.whole_domain_proofs,
                require_exact,
            );
            let repairable = self.repair_pcurves
                && !degenerate
                && !require_exact
                && !surface.periodic_u
                && !surface.periodic_v;
            return match checked {
                Ok(_) => Ok(pc),
                Err(original) => {
                    // A curve that is only as near to its face as the file declares has no
                    // closer image there, so the declared accuracy decides last.
                    let mended = if repairable {
                        self.mend_pcurve((id, surface_id), &pc, edge, original)
                    } else {
                        Err(original)
                    };
                    mended.or_else(|error| {
                        self.agrees_as_declared(&pc, edge, require_exact)
                            .map_or(Err(error), |_| Ok(pc))
                    })
                }
            };
        }
        if kind == "SEAM_CURVE" || surface.periodic_u || surface.periodic_v || degenerate {
            let cursor = self.seam_use.get(&(id, surface_id)).copied().unwrap_or(0);
            let pc = matching
                .get(cursor)
                .ok_or_else(|| refuse("Surface curve has fewer pcurves than oriented uses"))?
                .clone();
            verify_correspondence(
                world,
                &pc,
                surface,
                reversed,
                self.whole_domain_proofs,
                require_exact,
            )
            .or_else(|error| {
                self.agrees_as_declared(&pc, edge, require_exact)
                    .map_err(|_| error)
            })?;
            let cursor = self.seam_use.entry((id, surface_id)).or_insert(0);
            *cursor += 1;
            return Ok(pc);
        }
        choose_regular(
            world,
            surface,
            PcurveFlags {
                reversed,
                whole: self.whole_domain_proofs,
                require_exact,
            },
            &matching,
            self.pcurve_use.entry((id, surface_id)).or_default(),
        )
    }

    fn mend_pcurve(
        &mut self,
        (id, surface_id): (usize, usize),
        pc: &Curve,
        edge: EdgeUse<'_>,
        original: Error,
    ) -> Result<Curve> {
        let EdgeUse {
            world,
            surface,
            reversed,
            ..
        } = edge;
        let repaired = rebuild_pcurve(id, world, pc, surface, reversed).map_err(|_| original)?;
        let whole = self.whole_domain_proofs;
        let agreement_cells =
            verify_correspondence(world, &repaired, surface, reversed, whole, false)?;
        self.trim_repairs.push(crate::TrimRepair {
            entity: surface_id,
            curve: Some(id),
            action: "rebuildPCurve",
            chart_origin: None,
            agreement_cells,
        });
        Ok(repaired)
    }

    /// How far a curve on a face may lie from its edge at the accuracy that the file declares,
    /// with a trace for the roundoff of a miss of exactly that size.
    pub(super) fn declared_agreement_mm(&self) -> f64 {
        if self.interior_point_selectors { self.tolerance_mm.clamp(1e-5, 1e-2) * (1. + 1e-6) } else { 1e-5 }
    }

    /// The check at the accuracy that the file declares, where it is coarser than the usual one.
    fn agrees_as_declared(
        &self,
        pc: &Curve,
        edge: EdgeUse<'_>,
        require_exact: bool,
    ) -> Result<usize> {
        if !self.interior_point_selectors || require_exact {
            return Err(refuse("The declared accuracy is not used here"));
        }
        super::correspondence::verify_correspondence_within(
            edge.world,
            pc,
            edge.surface,
            edge.reversed,
            self.whole_domain_proofs,
            false,
            self.declared_agreement_mm(),
        )
    }
}
/// Replace an imported ordinary pcurve that disagrees with its 3D edge by the
/// certified pullback of that edge (`pcurve_repair::resolve_step_trim`). The
/// caller re-runs the independent correspondence check on the result.
fn rebuild_pcurve(
    id: usize,
    world: &Curve,
    imported: &Curve,
    surface: &Surface,
    reversed: bool,
) -> Result<Curve> {
    use brep_core::pcurve_repair::{AuditOptions, resolve_step_trim};
    let resolution = resolve_step_trim(
        format!("#{id}"),
        world,
        imported,
        surface,
        !reversed,
        AuditOptions {
            tolerance: 1e-5,
            ..AuditOptions::default()
        },
        nurbs_core::curve_pullback::Limits {
            tolerance: 1e-5,
            max_segments: 256,
            max_iterations: 32,
            agreement_cells: 100_000,
        },
    )?;
    Ok(resolution.pcurve)
}
/// Orientation, whole-domain proof and exact-agreement requirements of one
/// pcurve selection.
#[derive(Clone, Copy, Debug)]
struct PcurveFlags {
    reversed: bool,
    whole: bool,
    require_exact: bool,
}
fn choose_regular(
    world: &Curve,
    surface: &Surface,
    flags: PcurveFlags,
    matching: &[Curve],
    used: &mut BTreeSet<usize>,
) -> Result<Curve> {
    choose_regular_with_budget(world, surface, flags, matching, used, 100000)
}
fn choose_regular_with_budget(
    world: &Curve,
    surface: &Surface,
    flags: PcurveFlags,
    matching: &[Curve],
    used: &mut BTreeSet<usize>,
    max_cells: usize,
) -> Result<Curve> {
    let PcurveFlags {
        reversed,
        whole,
        require_exact,
    } = flags;
    use nurbs_core::curve_surface_agreement::{self, Status};
    let mut candidates = Vec::new();
    let mut cells = 0;
    for (i, pc) in matching
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
    {
        if cells == max_cells {
            return Err(refuse(
                "Shared-support PCURVE correspondence budget exhausted",
            ));
        }
        let proof =
            curve_surface_agreement::verify(world, pc, surface, reversed, 1e-5, max_cells - cells)?;
        cells += proof.cells;
        match proof.status {
            Status::Mismatch => {}
            Status::Unresolved => {
                return Err(refuse(
                    "Shared-support PCURVE continuous correspondence is unresolved",
                ));
            }
            Status::WithinTolerance => {
                correspondence::validated_trim(world, pc, surface, reversed, whole, require_exact)?;
                candidates.push(i);
            }
        }
    }
    let Some(&selected) = candidates.first() else {
        return Err(refuse(
            "Surface curve has no unused continuously corresponding PCURVE",
        ));
    };
    if candidates
        .iter()
        .any(|&i| matching[i] != matching[selected])
    {
        return Err(refuse(
            "Ambiguous shared-support PCURVE correspondence; native clocks or UV definitions differ",
        ));
    }
    used.insert(selected);
    Ok(matching[selected].clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    const WHOLE: PcurveFlags = PcurveFlags {
        reversed: false,
        whole: true,
        require_exact: false,
    };
    const WHOLE_REVERSED: PcurveFlags = PcurveFlags {
        reversed: true,
        ..WHOLE
    };
    fn surface() -> Surface {
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        }
    }
    #[test]
    fn full_edge_proof_detects_a_deviation_between_all_nine_legacy_nodes() {
        let s = surface();
        for y in [0., 0.25] {
            let c = crate::line(vec![0., y, 0.], vec![1., y, 0.]);
            let mut pc =
                Curve::from_polyline((0..=16).map(|i| vec![i as f64 / 16., y]).collect()).unwrap();
            verify_correspondence(&c, &pc, &s, false, true, false).unwrap();
            pc.control_points[1][1] += 0.125;
            for i in 0..=8 {
                let t = i as f64 / 8.;
                assert_eq!(pc.evaluate(16. * t).unwrap().point, vec![t, y]);
            }
            for whole in [true, false] {
                let e = verify_correspondence(&c, &pc, &s, false, whole, false).unwrap_err();
                assert!(e.message.contains("correspondence"), "{e:?}");
            }
        }
    }

    #[test]
    fn association_order_does_not_replace_oriented_correspondence_or_reuse_a_pcurve() {
        let s = surface();
        let world = crate::line(vec![0., 0.25, 0.], vec![1., 0.25, 0.]);
        let forward = crate::line(vec![0., 0.25], vec![1., 0.25]);
        let back = forward.reverse().unwrap();
        for pcs in [
            vec![forward.clone(), back.clone()],
            vec![back.clone(), forward.clone()],
        ] {
            let mut used = BTreeSet::new();
            assert_eq!(
                choose_regular(&world, &s, WHOLE, &pcs, &mut used).unwrap(),
                forward
            );
            assert!(choose_regular(&world, &s, WHOLE, &pcs, &mut used).is_err());
            assert_eq!(used.len(), 1);
            assert_eq!(
                choose_regular(&world, &s, WHOLE_REVERSED, &pcs, &mut used).unwrap(),
                back
            );
            assert_eq!(used.len(), 2);
        }
    }
    #[test]
    fn sub_tolerance_or_native_clock_ambiguity_is_not_a_nearest_match() {
        let s = surface();
        let world = crate::line(vec![0., 0.25, 0.], vec![1., 0.25, 0.]);
        let pc = crate::line(vec![0., 0.25], vec![1., 0.25]);
        let mut other = pc.clone();
        for p in &mut other.control_points {
            p[1] += 1e-10;
        }
        assert!(
            choose_regular(
                &world,
                &s,
                WHOLE,
                &[pc.clone(), other],
                &mut BTreeSet::new()
            )
            .is_err()
        );
        let mut clock = pc.clone();
        clock.knots = vec![10., 10., 14., 14.];
        assert!(
            choose_regular(
                &world,
                &s,
                WHOLE,
                &[pc.clone(), clock],
                &mut BTreeSet::new()
            )
            .is_err()
        );
        assert_eq!(
            choose_regular(
                &world,
                &s,
                WHOLE,
                &[pc.clone(), pc.clone()],
                &mut BTreeSet::new()
            )
            .unwrap(),
            pc
        );
    }
    #[test]
    fn inconclusive_competitor_cannot_be_discarded_to_claim_a_unique_match() {
        let s = surface();
        let world = crate::line(vec![0., 0.25, 0.], vec![1., 0.25, 0.]);
        let pc = crate::line(vec![0., 0.25], vec![1., 0.25]);
        let hard = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![0., 0.25], vec![0.5, 0.25], vec![1., 0.25]],
            weights: vec![1., 0.875, 1.],
            periodic: false,
        };
        let proof =
            nurbs_core::curve_surface_agreement::verify(&world, &hard, &s, false, 1e-5, 1).unwrap();
        assert_eq!(
            proof.status,
            nurbs_core::curve_surface_agreement::Status::Unresolved
        );
        let mut used = BTreeSet::new();
        assert!(choose_regular_with_budget(&world, &s, WHOLE, &[pc, hard], &mut used, 2).is_err());
        assert!(used.is_empty());
    }
    #[test]
    fn one_matching_seam_pcurve_is_not_reused_after_its_only_oriented_use() {
        let entities = BTreeMap::new();
        let mut b = DirectBuilder {
            angle: 1.,
            entities: &entities,
            scale: 1.,
            tolerance_mm: 1e-5,
            analytic_surfaces: true,
            ap242_composition: true,
            allow_degenerate: true,
            whole_domain_proofs: true,
            interior_point_selectors: true,
            allow_open_shells: true,
            vertices: vec![],
            vertex_map: BTreeMap::new(),
            edges: vec![],
            edge_map: BTreeMap::new(),
            rebuilt_trims: BTreeSet::new(),
            world_curve_cache: BTreeMap::new(),
            pcurve_cache: BTreeMap::new(),
            seam_use: BTreeMap::new(),
            pcurve_use: BTreeMap::new(),
            trim_repairs: Vec::new(),
            remaining_trim_work: 4_000_000,
            curve_bounded_used: BTreeSet::new(),
            periodic_certificates: BTreeMap::new(),
            preserve_authored_charts: false,
            repair_pcurves: false,
            neighbours: None,
            loops: vec![],
            loop_entity: vec![],
            faces: vec![],
            face_entity: vec![],
            face_use_reversed: vec![],
            shells: vec![],
            shell_entity: vec![],
            bodies: vec![],
            body_entity: vec![],
        };
        let s = surface();
        let world = crate::line(vec![0., 0.25, 0.], vec![1., 0.25, 0.]);
        let pc = crate::line(vec![0., 0.25], vec![1., 0.25]);
        b.select_pcurve(
            (1, 2),
            "SEAM_CURVE",
            vec![pc.clone()],
            EdgeUse {
                world: &world,
                surface: &s,
                reversed: false,
                degenerate: false,
            },
            false,
        )
        .unwrap();
        assert!(
            b.select_pcurve(
                (1, 2),
                "SEAM_CURVE",
                vec![pc],
                EdgeUse {
                    world: &world,
                    surface: &s,
                    reversed: false,
                    degenerate: false,
                },
                false,
            )
            .is_err()
        );
    }
}
