//! Prove a common cylinder frame from the retained rational patches. Heights
//! in this file are measured from the first axis midpoint, exactly once.
use super::*;
use crate::imprint_pipeline::{CircularPartition, SectionKind};
use crate::intersections::{CanonicalCylinder, recognize_cylinder};
use crate::sphere_mate::{cross, dot, norm, sub};
use std::f64::consts::{PI, TAU};

const Z: [f64; 3] = [0., 0., 1.];

pub(super) struct Frame {
    matrix: [[f64; 4]; 4],
    sections: [FiniteCylinder; 2],
    round: f64,
    tol: f64,
}

fn fit(model: &Model) -> Result<CanonicalCylinder> {
    recognize_cylinder(model)?
        .ok_or_else(|| refuse("The retained cylinder patches are not canonical"))
}

impl Frame {
    pub(super) fn new(a: &Model, b: &Model) -> Result<Self> {
        let tol = a.tolerance_mm.max(b.tolerance_mm);
        let (a, b) = (fit(a)?, fit(b)?);
        let skew = norm(cross(a.axis, b.axis));
        let [x, y] = a.frame;
        let delta = sub(b.center, a.center);
        let scale = [
            a.radius,
            b.radius,
            a.half_height,
            b.half_height,
            norm(a.center),
            norm(b.center),
        ]
        .into_iter()
        .fold(1., f64::max);
        let round = 64. * f64::EPSILON * scale;
        let error = a.error + b.error + skew * (b.half_height + b.radius);
        if !error.is_finite() || skew > 256. * f64::EPSILON || round + error > tol / 8. {
            return Err(refuse(
                "Cylinder axes or control nets are outside the parallel-frame allowance",
            ));
        }
        let za = [-a.half_height, a.half_height];
        let z = dot(delta, a.axis);
        let mut zb = [z - b.half_height, z + b.half_height];
        for plane in &mut zb {
            for p in za {
                let gap = (*plane - p).abs();
                if gap <= round {
                    *plane = p;
                } else if gap <= tol {
                    return Err(refuse("Distinct cylinder cap planes are below resolution"));
                }
            }
        }
        if za[1] - za[0] <= tol || zb[1] - zb[0] <= tol {
            return Err(refuse("A cylinder layer is below resolution"));
        }
        let mut origin = [dot(delta, x), dot(delta, y), 0.];
        let mut radius = b.radius;
        if norm(origin) <= round && (a.radius - radius).abs() <= round {
            origin = [0.; 3];
            radius = a.radius;
        }
        let matrix = std::array::from_fn(|i| {
            if i == 3 {
                [0., 0., 0., 1.]
            } else {
                [x[i], y[i], a.axis[i], a.center[i]]
            }
        });
        Ok(Self {
            matrix,
            sections: [
                FiniteCylinder {
                    origin: [0.; 3],
                    direction: Z,
                    radius: a.radius,
                    height: za,
                },
                FiniteCylinder {
                    origin,
                    direction: Z,
                    radius,
                    height: zb,
                },
            ],
            round,
            tol,
        })
    }

    pub(super) fn reports(&self) -> Result<Vec<Report<AnalyticSsComponent>>> {
        let [a, b] = self.sections;
        let options = Options::default();
        let mut reports = Vec::with_capacity(5);
        for (caps, wall) in [(a, b), (b, a)] {
            for offset in caps.height {
                reports.push(plane_cylinder(
                    Plane { normal: Z, offset },
                    wall.origin,
                    Z,
                    wall.radius,
                    wall.height,
                    options,
                )?);
            }
        }
        reports.push(cylinder_cylinder(a, b, options)?);
        for report in &reports {
            verify_complete_report(report, true)?;
        }
        Ok(reports)
    }

    fn kind(&self, wall: &Report<AnalyticSsComponent>) -> Result<SectionKind> {
        use AnalyticSsComponent as C;
        let [a, b] = self.sections;
        let d = norm(b.origin);
        if d == 0. && a.radius == b.radius {
            if !matches!(
                wall.components.as_slice(),
                [C::CoincidentBand { .. }] | [C::Circle { .. }]
            ) {
                return Err(refuse("A common cylinder wall was not isolated"));
            }
            return Ok(SectionKind::Same);
        }
        let clearance = (a.radius - b.radius).abs() - d;
        if clearance.abs() <= self.tol || (a.radius + b.radius - d).abs() <= self.tol {
            return Err(refuse(
                "A tangent or unresolved circular rim cannot delimit a regular wall",
            ));
        }
        if clearance > 0. {
            if wall.components.iter().any(|c| !matches!(c, C::Empty)) {
                return Err(refuse(
                    "Nested disks disagree with the complete wall section",
                ));
            }
            return Ok(if a.radius > b.radius {
                SectionKind::InsideA
            } else {
                SectionKind::InsideB
            });
        }
        let lo = a.height[0].max(b.height[0]);
        let hi = a.height[1].min(b.height[1]);
        let point = |c: &C| -> Result<[f64; 2]> {
            let p = match c {
                C::Line { start, end }
                    if hi > lo && start[2] == lo && end[2] == hi && start[..2] == end[..2] =>
                {
                    start
                }
                C::Point { point, .. } if hi == lo && point[2] == lo => point,
                _ => return Err(refuse("Incomplete or unmatched wall generator")),
            };
            for wall in [a, b] {
                let r = (p[0] - wall.origin[0]).hypot(p[1] - wall.origin[1]);
                if (r - wall.radius).abs() > self.round {
                    return Err(refuse("A wall generator fails one of its radial equations"));
                }
            }
            Ok([p[0], p[1]])
        };
        let [one, two] = wall.components.as_slice() else {
            return Err(refuse("Expected two transverse wall generators"));
        };
        Ok(SectionKind::Cross([point(one)?, point(two)?]))
    }

    fn classify(&self, kind: SectionKind) -> Result<ClassificationCertificate> {
        let SectionKind::Cross(points) = kind else {
            return Ok(ClassificationCertificate {
                chart: ChartKind::AnalyticCircle,
                events: vec![],
                cells: vec![(
                    0.,
                    1.,
                    match kind {
                        SectionKind::Same => CellLabel::Boundary,
                        SectionKind::InsideB => CellLabel::Inside,
                        _ => CellLabel::Outside,
                    },
                )],
                complete: true,
            });
        };
        // Cut the periodic chart opposite the second axis. The two complete
        // generators are the only possible sign changes of the radial test.
        let [a, b] = self.sections;
        let seam = b.origin[1].atan2(b.origin[0]) + PI;
        let mut events: Vec<_> = points
            .iter()
            .enumerate()
            .map(|(edge, p)| ChartEvent {
                parameter: (p[1].atan2(p[0]) - seam).rem_euclid(TAU) / TAU,
                edge,
                kind: "wall",
            })
            .collect();
        events.sort_by(|a, b| a.parameter.total_cmp(&b.parameter));
        events[0].kind = "enter";
        events[1].kind = "exit";
        let bounds = [0., events[0].parameter, events[1].parameter, 1.];
        let mut cells = vec![];
        for (i, w) in bounds.windows(2).enumerate() {
            let angle = seam + TAU * 0.5 * (w[0] + w[1]);
            let distance =
                (a.radius * angle.cos() - b.origin[0]).hypot(a.radius * angle.sin() - b.origin[1]);
            let gap = distance - b.radius;
            if w[0] >= w[1] || gap.abs() <= self.round || (gap < 0.) != (i == 1) {
                return Err(refuse("A circular cell failed its radial classification"));
            }
            cells.push((
                w[0],
                w[1],
                if gap < 0. {
                    CellLabel::Inside
                } else {
                    CellLabel::Outside
                },
            ));
        }
        Ok(ClassificationCertificate {
            chart: ChartKind::AnalyticCircle,
            events,
            cells,
            complete: true,
        })
    }
}

pub(super) fn cylinder_pair_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<(Model, BooleanCertificate)> {
    let disjoint = || {
        empty_algebra_pair(
            a,
            b,
            operation,
            SpatialRelation::Disjoint,
            vec![Coverage::Complete],
        )
    };
    if control_boxes_separated(a, b) {
        return disjoint();
    }
    let frame = Frame::new(a, b)?;
    let [first, second] = frame.sections;
    let [lo, hi] = first.height;
    let [l, h] = second.height;
    if h < lo || hi < l || norm(second.origin) > first.radius + second.radius + frame.tol {
        return disjoint();
    }
    let reports = frame.reports()?;
    let coverages = reports.iter().map(|r| r.coverage).collect();
    let wall = reports
        .last()
        .ok_or_else(|| refuse("Finite cylinder section is absent"))?;
    let kind = frame.kind(wall)?;
    // Strict enclosure alone creates a separate cavity shell. If even one
    // cap is shared it must instead be cut into a ring and sewn to the bore.
    let whole = match kind {
        SectionKind::Same if lo == l && hi == h => Some(SpatialRelation::Identical),
        SectionKind::InsideA if lo < l && h < hi => Some(SpatialRelation::AContainsB),
        SectionKind::InsideB if l < lo && hi < h => Some(SpatialRelation::BContainsA),
        _ => None,
    };
    if let Some(relation) = whole {
        return empty_algebra_pair(a, b, operation, relation, coverages);
    }
    let classification = frame.classify(kind)?;
    let net = CircularPartition::new(
        [[0.; 2], [second.origin[0], second.origin[1]]],
        [first.radius, second.radius],
        kind,
        frame.round,
    )?;
    let local = net.assemble([first.height, second.height], operation, frame.tol)?;
    let result = if local.faces.is_empty() {
        local
    } else {
        let mut model = crate::transform::affine(&local, frame.matrix)?;
        model.inherit_topology_ids(&[a, b]);
        model.validate()?;
        model
    };
    let cert = certificate_for(operation, coverages, classification, true, &result)?;
    Ok((result, cert))
}
