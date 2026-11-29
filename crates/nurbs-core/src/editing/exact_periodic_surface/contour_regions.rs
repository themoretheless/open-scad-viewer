use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicPathRelation {
    FirstContainsSecond,
    SecondContainsFirst,
    Separate,
    BoundaryContact(PeriodicPathContact),
    NonSimple {
        contour: usize,
        contact: PeriodicPathContact,
    },
}

#[derive(Clone, Debug)]
pub struct PeriodicPathRelationReport {
    pub relation: Option<PeriodicPathRelation>,
    pub work_used: u64,
    pub refusal: Option<PeriodicPathAreaRefusal>,
}

/// Compare the bounded regions of two simple closed lifts projected onto
/// the periodic parameter chart. Certify simplicity and boundary separation
/// before using one point on each contour to distinguish strict nesting.
pub fn relate_exact_periodic_surface_paths(
    source: &Surface,
    first: &[[f64; 2]],
    second: &[[f64; 2]],
    max_work: u64,
) -> Result<PeriodicPathRelationReport> {
    use PeriodicPathRelation as Relation;

    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact periodic relation work must be in 1..=1000000",
    )?;
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let refused = |reason, work_used| PeriodicPathRelationReport {
        relation: None,
        work_used,
        refusal: Some(reason),
    };
    let [a, b] = match prepare_periodic_polygon_pair(source, first, second, &mut work)? {
        Ok(pair) => pair,
        Err(reason) => return Ok(refused(reason, work.used)),
    };
    let mut compare = || -> std::result::Result<Relation, ExactRefusal> {
        for (contour, polygon) in [&a, &b].into_iter().enumerate() {
            if let Some(contact) = find_cyclic_polygon_contact(polygon, &mut work)? {
                return Ok(Relation::NonSimple { contour, contact });
            }
        }
        if let Some(contact) = find_periodic_path_pair_contact(&a, &b, &mut work)? {
            return Ok(Relation::BoundaryContact(contact));
        }
        if classify_lifted_polygon(&a, second[0], &mut work)? == PeriodicPathLocation::Inside {
            Ok(Relation::FirstContainsSecond)
        } else if classify_lifted_polygon(&b, first[0], &mut work)? == PeriodicPathLocation::Inside
        {
            Ok(Relation::SecondContainsFirst)
        } else {
            Ok(Relation::Separate)
        }
    };
    Ok(match compare() {
        Ok(relation) => PeriodicPathRelationReport {
            relation: Some(relation),
            work_used: work.used,
            refusal: None,
        },
        Err(reason) => refused(PeriodicPathAreaRefusal::Arithmetic(reason), work.used),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicContourNode {
    /// Index of the immediate containing contour, in input order.
    pub parent: Option<usize>,
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeriodicContourForestRefusal {
    Path {
        contour: usize,
        reason: PeriodicPathAreaRefusal,
    },
    NonSimple {
        contour: usize,
        contact: PeriodicPathContact,
    },
    Contact {
        contours: [usize; 2],
        contact: PeriodicPathContact,
    },
    Arithmetic(ExactRefusal),
}

#[derive(Clone, Debug)]
pub struct PeriodicContourForestReport {
    pub nodes: Option<Vec<PeriodicContourNode>>,
    pub work_used: u64,
    pub refusal: Option<PeriodicContourForestRefusal>,
}

/// Build the containment forest of simple, mutually disjoint closed UV
/// contours on a periodic chart. Even depths bound filled regions; odd
/// depths bound holes under even-odd fill. The result uses input indices.
pub fn exact_periodic_surface_contour_forest(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicContourForestReport> {
    Ok(prepare_periodic_contour_forest(source, contours, max_work)?.0)
}

fn prepare_periodic_contour_forest(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<(PeriodicContourForestReport, Vec<LiftedPolygon>)> {
    use PeriodicContourForestRefusal as Failure;

    crate::check(
        (1..=256).contains(&contours.len()),
        "Periodic contour forest needs 1..=256 contours",
    )?;
    crate::check(
        contours
            .iter()
            .all(|path| (4..=4096).contains(&path.len()) && path.first() == path.last()),
        "Periodic contour forest needs closed polygons of 4..=4096 samples",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact contour forest work must be in 1..=1000000",
    )?;
    source.validate()?;
    let domains = [Axis::U, Axis::V].map(|axis| {
        let reference = row(source, axis, 0);
        reference.periodic.then(|| reference.domain())
    });
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let refused = |reason, work_used| {
        (
            PeriodicContourForestReport {
                nodes: None,
                work_used,
                refusal: Some(reason),
            },
            Vec::new(),
        )
    };
    let mut polygons = Vec::with_capacity(contours.len());
    for (contour, path) in contours.iter().enumerate() {
        if work.used == max_work {
            return Ok(refused(
                Failure::Arithmetic(ExactRefusal::ResourceLimit),
                work.used,
            ));
        }
        let lift = lift_exact_periodic_surface_path(source, path, max_work - work.used)?;
        work.used += lift.work_used;
        let Some(points) = lift.parameters else {
            let reason = PeriodicPathAreaRefusal::Lift(
                lift.refusal
                    .unwrap_or(PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput)),
            );
            return Ok(refused(Failure::Path { contour, reason }, work.used));
        };
        if points.first() != points.last() {
            return Ok(refused(
                Failure::Path {
                    contour,
                    reason: PeriodicPathAreaRefusal::NonzeroWinding,
                },
                work.used,
            ));
        }
        let polygon = match prepare_lifted_polygon(&points, domains, &mut work) {
            Ok(polygon) => polygon,
            Err(reason) => return Ok(refused(Failure::Arithmetic(reason), work.used)),
        };
        match find_cyclic_polygon_contact(&polygon, &mut work) {
            Ok(Some(contact)) => {
                return Ok(refused(Failure::NonSimple { contour, contact }, work.used));
            }
            Ok(None) => polygons.push(polygon),
            Err(reason) => return Ok(refused(Failure::Arithmetic(reason), work.used)),
        }
    }
    match build_periodic_contour_forest(&polygons, contours, &mut work) {
        Ok(nodes) => Ok((
            PeriodicContourForestReport {
                nodes: Some(nodes),
                work_used: work.used,
                refusal: None,
            },
            polygons,
        )),
        Err(reason) => Ok(refused(reason, work.used)),
    }
}

fn build_periodic_contour_forest(
    polygons: &[LiftedPolygon],
    native: &[&[[f64; 2]]],
    work: &mut Work,
) -> std::result::Result<Vec<PeriodicContourNode>, PeriodicContourForestRefusal> {
    use PeriodicContourForestRefusal as Failure;
    let mut containers = vec![Vec::new(); polygons.len()];
    for (i, a) in polygons.iter().enumerate() {
        for (j, b) in polygons.iter().enumerate().skip(i + 1) {
            if let Some(contact) =
                find_periodic_path_pair_contact(a, b, work).map_err(Failure::Arithmetic)?
            {
                return Err(Failure::Contact {
                    contours: [i, j],
                    contact,
                });
            }
            if classify_lifted_polygon(a, native[j][0], work).map_err(Failure::Arithmetic)?
                == PeriodicPathLocation::Inside
            {
                containers[j].push(i);
            } else if classify_lifted_polygon(b, native[i][0], work).map_err(Failure::Arithmetic)?
                == PeriodicPathLocation::Inside
            {
                containers[i].push(j);
            }
        }
    }
    Ok(containers
        .iter()
        .map(|ancestors| PeriodicContourNode {
            depth: ancestors.len(),
            parent: ancestors
                .iter()
                .copied()
                .max_by_key(|&index| containers[index].len()),
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct PeriodicRegionAreaReport {
    /// Exact area in squared UV parameter units.
    pub area: Option<BigRational>,
    pub work_used: u64,
    pub refusal: Option<PeriodicContourForestRefusal>,
}

/// Measure the UV area of a periodic region bounded by simple, strictly
/// nested or separate contours. Use even-odd fill independently of input
/// orientation. All topology checks and integrations share one budget.
pub fn exact_periodic_surface_region_area(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicRegionAreaReport> {
    use PeriodicContourForestRefusal as Failure;
    use num_traits::{Signed, Zero};

    let forest = exact_periodic_surface_contour_forest(source, contours, max_work)?;
    let mut work_used = forest.work_used;
    let refused = |reason, work_used| PeriodicRegionAreaReport {
        area: None,
        work_used,
        refusal: Some(reason),
    };
    let Some(nodes) = forest.nodes else {
        return Ok(refused(
            forest
                .refusal
                .unwrap_or(Failure::Arithmetic(ExactRefusal::InvalidOutput)),
            work_used,
        ));
    };
    let exhausted = Failure::Arithmetic(ExactRefusal::ResourceLimit);
    let mut area = BigRational::zero();
    for (contour, (path, node)) in contours.iter().zip(nodes).enumerate() {
        if work_used == max_work {
            return Ok(refused(exhausted, work_used));
        }
        let report = exact_periodic_surface_path_signed_area(source, path, max_work - work_used)?;
        work_used += report.work_used;
        let Some(signed) = report.signed_area else {
            let reason = report
                .refusal
                .unwrap_or(PeriodicPathAreaRefusal::Arithmetic(
                    ExactRefusal::InvalidOutput,
                ));
            return Ok(refused(Failure::Path { contour, reason }, work_used));
        };
        let mut work = Work {
            used: work_used,
            limit: max_work,
        };
        let magnitude = signed.abs();
        area = match work.op(&area, &magnitude, |a, b| {
            if node.depth % 2 == 0 { a + b } else { a - b }
        }) {
            Ok(sum) => sum,
            Err(reason) => return Ok(refused(Failure::Arithmetic(reason.into()), work.used)),
        };
        work_used = work.used;
    }
    Ok(PeriodicRegionAreaReport {
        area: Some(area),
        work_used,
        refusal: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicRegionComponentCentroid {
    pub outer_contour: usize,
    pub area: BigRational,
    /// Exact UV centroid in the lift anchored at the outer contour's start.
    pub centroid: [BigRational; 2],
}

#[derive(Clone, Debug)]
pub struct PeriodicRegionCentroidReport {
    /// One centroid per filled component, in outer-contour input order.
    pub components: Option<Vec<PeriodicRegionComponentCentroid>>,
    pub work_used: u64,
    pub refusal: Option<PeriodicContourForestRefusal>,
}

/// Compute exact UV centroids of the filled components of a simple
/// periodic contour forest. Move each direct hole into its outer contour's
/// lift before subtracting its area and moments. Islands get their own
/// centroids, since separate components have independent lifts.
pub fn exact_periodic_surface_region_component_centroids(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicRegionCentroidReport> {
    let report = measure_periodic_region_components(source, contours, max_work, false)?;
    Ok(PeriodicRegionCentroidReport {
        components: report.components.map(|components| {
            components
                .into_iter()
                .map(|component| component.geometry)
                .collect()
        }),
        work_used: report.work_used,
        refusal: report.refusal,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicRegionComponentInertia {
    pub geometry: PeriodicRegionComponentCentroid,
    /// Integrals of centered U², U·V and V² in the outer contour's lift.
    pub central_moments: [BigRational; 3],
}

#[derive(Clone, Debug)]
pub struct PeriodicRegionInertiaReport {
    pub components: Option<Vec<PeriodicRegionComponentInertia>>,
    pub work_used: u64,
    pub refusal: Option<PeriodicContourForestRefusal>,
}

/// Compute exact UV second moments about each filled component's centroid.
/// Translate the holes to the same lift before subtracting their moments.
pub fn exact_periodic_surface_region_component_inertia(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicRegionInertiaReport> {
    measure_periodic_region_components(source, contours, max_work, true)
}

struct ContourMoments {
    area: BigRational,
    center: [BigRational; 2],
    central: Option<[BigRational; 3]>,
}

fn measure_periodic_region_components(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
    inertia: bool,
) -> Result<PeriodicRegionInertiaReport> {
    use PeriodicContourForestRefusal as Failure;
    use num_traits::Signed;

    let forest = exact_periodic_surface_contour_forest(source, contours, max_work)?;
    let refused = |reason, work_used| PeriodicRegionInertiaReport {
        components: None,
        work_used,
        refusal: Some(reason),
    };
    let invalid = Failure::Arithmetic(ExactRefusal::InvalidOutput);
    let exhausted = Failure::Arithmetic(ExactRefusal::ResourceLimit);
    let Some(nodes) = forest.nodes else {
        return Ok(refused(forest.refusal.unwrap_or(invalid), forest.work_used));
    };
    let mut work = Work {
        used: forest.work_used,
        limit: max_work,
    };
    let mut moments = Vec::with_capacity(contours.len());
    for (contour, path) in contours.iter().enumerate() {
        if work.used == max_work {
            return Ok(refused(exhausted, work.used));
        }
        let (report, central) = periodic_path_moments(
            source,
            path,
            max_work - work.used,
            if inertia { 2 } else { 1 },
        )?;
        work.used += report.work_used;
        if let Some(reason) = report.refusal {
            return Ok(refused(Failure::Path { contour, reason }, work.used));
        }
        let (Some(area), Some(center)) = (report.signed_area, report.centroid) else {
            return Ok(refused(invalid, work.used));
        };
        if inertia && central.is_none() {
            return Ok(refused(invalid, work.used));
        }
        moments.push(ContourMoments {
            center,
            central: central.map(|values| {
                if area.is_negative() {
                    values.map(|value| -value)
                } else {
                    values
                }
            }),
            area: area.abs(),
        });
    }
    let domains = [Axis::U, Axis::V].map(|axis| {
        let reference = row(source, axis, 0);
        reference.periodic.then(|| reference.domain())
    });
    let mut components = Vec::new();
    for (outer_contour, _) in nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.depth % 2 == 0)
    {
        if work.used == max_work {
            return Ok(refused(exhausted, work.used));
        }
        let lift = lift_exact_periodic_surface_path(
            source,
            contours[outer_contour],
            max_work - work.used,
        )?;
        work.used += lift.work_used;
        let Some(points) = lift.parameters else {
            let reason = PeriodicPathAreaRefusal::Lift(
                lift.refusal
                    .unwrap_or(PeriodicLiftRefusal::Arithmetic(ExactRefusal::InvalidOutput)),
            );
            return Ok(refused(
                Failure::Path {
                    contour: outer_contour,
                    reason,
                },
                work.used,
            ));
        };
        let result = prepare_lifted_polygon(&points, domains, &mut work).and_then(|polygon| {
            measure_periodic_component(
                &polygon,
                outer_contour,
                &nodes,
                contours,
                &moments,
                &mut work,
            )
        });
        match result {
            Ok(component) => components.push(component),
            Err(reason) => return Ok(refused(Failure::Arithmetic(reason), work.used)),
        }
    }
    Ok(PeriodicRegionInertiaReport {
        components: Some(components),
        work_used: work.used,
        refusal: None,
    })
}

fn measure_periodic_component(
    polygon: &LiftedPolygon,
    outer: usize,
    nodes: &[PeriodicContourNode],
    contours: &[&[[f64; 2]]],
    moments: &[ContourMoments],
    work: &mut Work,
) -> std::result::Result<PeriodicRegionComponentInertia, ExactRefusal> {
    use num_traits::Signed;

    let ContourMoments {
        area,
        center,
        central,
    } = &moments[outer];
    let mut area = area.clone();
    let mut second = central.clone();
    if let Some(raw) = &mut second {
        shift_uv_second_moments(raw, &area, center, work)?;
    }
    let mut weighted = [
        work.op(&area, &center[0], |a, b| a * b)?,
        work.op(&area, &center[1], |a, b| a * b)?,
    ];
    for (hole, _) in nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent == Some(outer))
    {
        let (location, turns) =
            classify_lifted_polygon_with_shift(polygon, contours[hole][0], work)?;
        if location != PeriodicPathLocation::Inside {
            return Err(ExactRefusal::InvalidOutput);
        }
        let ContourMoments {
            area: hole_area,
            center,
            central,
        } = &moments[hole];
        let mut aligned = center.clone();
        area = work.op(&area, hole_area, |a, b| a - b)?;
        for i in 0..2 {
            let mut coordinate = center[i].clone();
            if let Some(period) = &polygon.periods[i] {
                let offset = work.op(
                    period,
                    &BigRational::from_integer(turns[i].into()),
                    |a, b| a * b,
                )?;
                coordinate = work.op(&coordinate, &offset, |a, b| a + b)?;
            }
            aligned[i] = coordinate;
            let term = work.op(hole_area, &aligned[i], |a, b| a * b)?;
            weighted[i] = work.op(&weighted[i], &term, |a, b| a - b)?;
        }
        if let Some(raw) = &mut second {
            let mut hole_raw = central.clone().ok_or(ExactRefusal::InvalidOutput)?;
            shift_uv_second_moments(&mut hole_raw, hole_area, &aligned, work)?;
            for (total, value) in raw.iter_mut().zip(hole_raw) {
                *total = work.op(total, &value, |a, b| a - b)?;
            }
        }
    }
    if !area.is_positive() {
        return Err(ExactRefusal::InvalidOutput);
    }
    let centroid = [
        work.op(&weighted[0], &area, |a, b| a / b)?,
        work.op(&weighted[1], &area, |a, b| a / b)?,
    ];
    let central_moments = if let Some(mut raw) = second {
        shift_uv_second_moments(&mut raw, &(-area.clone()), &centroid, work)?;
        raw
    } else {
        std::array::from_fn(|_| BigRational::default())
    };
    Ok(PeriodicRegionComponentInertia {
        geometry: PeriodicRegionComponentCentroid {
            outer_contour: outer,
            area,
            centroid,
        },
        central_moments,
    })
}

fn shift_uv_second_moments(
    moments: &mut [BigRational; 3],
    area: &BigRational,
    centroid: &[BigRational; 2],
    work: &mut Work,
) -> std::result::Result<(), ExactRefusal> {
    for (moment, (i, j)) in moments.iter_mut().zip([(0, 0), (0, 1), (1, 1)]) {
        let product = work.op(&centroid[i], &centroid[j], |a, b| a * b)?;
        let shift = work.op(area, &product, |a, b| a * b)?;
        *moment = work.op(moment, &shift, |a, b| a + b)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiftedPeriodicContour {
    pub contour: usize,
    /// Integer periods added to the contour's own shortest-step lift.
    pub translation: [i64; 2],
    /// Closed rational polygon in the component's chart.
    pub vertices: Vec<[BigRational; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiftedPeriodicComponent {
    pub outer: LiftedPeriodicContour,
    pub holes: Vec<LiftedPeriodicContour>,
}

#[derive(Clone, Debug)]
pub struct PeriodicRegionLiftReport {
    pub components: Option<Vec<LiftedPeriodicComponent>>,
    pub work_used: u64,
    pub refusal: Option<PeriodicContourForestRefusal>,
}

/// Export a rational UV chart for each filled component of a simple
/// periodic contour forest. Put each direct hole in the same lift as
/// its outer polygon. Input edge order and contour indices are preserved.
pub fn lift_exact_periodic_surface_region_components(
    source: &Surface,
    contours: &[&[[f64; 2]]],
    max_work: u64,
) -> Result<PeriodicRegionLiftReport> {
    use PeriodicContourForestRefusal as Failure;

    let (forest, polygons) = prepare_periodic_contour_forest(source, contours, max_work)?;
    let Some(nodes) = forest.nodes else {
        return Ok(PeriodicRegionLiftReport {
            components: None,
            work_used: forest.work_used,
            refusal: forest.refusal,
        });
    };
    let mut work = Work {
        used: forest.work_used,
        limit: max_work,
    };
    let mut components = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        if node.depth % 2 != 0 {
            continue;
        }
        let outer = &polygons[index];
        let mut component = LiftedPeriodicComponent {
            outer: LiftedPeriodicContour {
                contour: index,
                translation: [0; 2],
                vertices: outer.points.clone(),
            },
            holes: Vec::new(),
        };
        for (hole, _) in nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent == Some(index))
        {
            match lift_hole_into_component(
                outer,
                &polygons[hole],
                hole,
                contours[hole][0],
                &mut work,
            ) {
                Ok(hole) => component.holes.push(hole),
                Err(reason) => {
                    return Ok(PeriodicRegionLiftReport {
                        components: None,
                        work_used: work.used,
                        refusal: Some(Failure::Arithmetic(reason)),
                    });
                }
            }
        }
        components.push(component);
    }
    Ok(PeriodicRegionLiftReport {
        components: Some(components),
        work_used: work.used,
        refusal: None,
    })
}

fn lift_hole_into_component(
    outer: &LiftedPolygon,
    hole: &LiftedPolygon,
    contour: usize,
    witness: [f64; 2],
    work: &mut Work,
) -> std::result::Result<LiftedPeriodicContour, ExactRefusal> {
    let (location, translation) = classify_lifted_polygon_with_shift(outer, witness, work)?;
    if location != PeriodicPathLocation::Inside {
        return Err(ExactRefusal::InvalidOutput);
    }
    let mut shift = [BigRational::default(), BigRational::default()];
    for i in 0..2 {
        if let Some(period) = &outer.periods[i] {
            shift[i] = work.op(
                period,
                &BigRational::from_integer(translation[i].into()),
                |a, b| a * b,
            )?;
        }
    }
    let vertices = hole
        .points
        .iter()
        .map(|p| translate_polygon_vertex(p, &shift, work))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(LiftedPeriodicContour {
        contour,
        translation,
        vertices,
    })
}
