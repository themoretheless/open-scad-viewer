//! Sizes and distances of a retained document. The nominal value is that of
//! the body: a dimension cannot contradict the geometry that it describes.
use super::*;
use crate::step_pmi::Dimension;
use brep_core::analysis::surface_classify::{SurfaceClass, classify_surface};
use nurbs_core::foundation::guards::Budget;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepDimensionKind {
    Diameter,
    Radius,
    /// Between parallel planes or axes, or from a plane to an axis.
    Distance,
    /// The acute angle between two planes, in degrees.
    Angle,
}

#[derive(Debug, Clone)]
pub struct StepDimensionInput {
    pub kind: StepDimensionKind,
    pub face_id: TopoId,
    /// The other end of a distance or an angle.
    pub to_face_id: Option<TopoId>,
    /// The lowest and the highest deviation, millimetres or degrees.
    pub deviations: Option<[f64; 2]>,
}

type Vec3 = [f64; 3];

/// A flat face or an axis: a point with the unit normal or direction.
struct Place {
    flat: bool,
    point: Vec3,
    along: Vec3,
    radius: Option<f64>,
}

fn minus(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        a[j] * b[k] - a[k] * b[j]
    })
}
fn length(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

/// Directions closer than this are parallel.
const PARALLEL: f64 = 1e-7;

fn place(model: &Model, face: TopoId) -> Result<Place> {
    let index = model.1.faces.iter().position(|id| *id == face);
    let index = index.ok_or_else(|| refuse("Unknown or stale STEP face identity"))?;
    let surface = &model.0.faces[index].surface;
    let budget = Budget::new(100_000, 8, u64::MAX)?;
    let class = classify_surface(surface, model.0.tolerance_mm.max(1e-7), &budget)?;
    match (class.class, class.axis, class.center) {
        (SurfaceClass::Plane, ..) => {
            let poles: Vec<Vec3> = (surface.control_points.iter().flatten())
                .map(|p| [p[0], p[1], p[2]])
                .collect();
            let first = poles[0];
            let far = |score: &dyn Fn(Vec3) -> f64| {
                let better = |a: &Vec3, b: &Vec3| score(*a).total_cmp(&score(*b));
                poles.iter().copied().max_by(better).unwrap_or(first)
            };
            let side = minus(far(&|p| length(minus(p, first))), first);
            let normal = cross(
                side,
                minus(far(&|p| length(cross(side, minus(p, first)))), first),
            );
            let size = length(normal);
            if size <= 0. {
                return Err(refuse("The plane of a STEP dimension is not clear"));
            }
            Ok(Place {
                flat: true,
                point: first,
                along: normal.map(|x| x / size),
                radius: None,
            })
        }
        (SurfaceClass::Cylinder, Some(axis), _) => Ok(Place {
            flat: false,
            point: axis.point,
            along: axis.direction,
            radius: class.radius,
        }),
        _ => Err(refuse(
            "A STEP dimension needs a flat or a cylindrical face",
        )),
    }
}

/// The value that the body has.
fn nominal(model: &Model, change: &StepDimensionInput) -> Result<f64> {
    let from = place(model, change.face_id)?;
    let value = match (change.kind, change.to_face_id) {
        (StepDimensionKind::Diameter | StepDimensionKind::Radius, None) => {
            let twice = if change.kind == StepDimensionKind::Diameter {
                2.
            } else {
                1.
            };
            let radius = from
                .radius
                .ok_or_else(|| refuse("A STEP diameter needs a cylindrical face"))?;
            twice * radius
        }
        (StepDimensionKind::Distance, Some(to)) => {
            let to = place(model, to)?;
            let between = minus(to.point, from.point);
            let parallel = length(cross(from.along, to.along)) < PARALLEL;
            let level = dot(from.along, to.along).abs() < PARALLEL;
            match (from.flat, to.flat) {
                (true, true) if parallel => dot(between, from.along).abs(),
                (true, false) if level => dot(between, from.along).abs(),
                (false, true) if level => dot(between, to.along).abs(),
                (false, false) if parallel => length(cross(between, from.along)),
                _ => return Err(refuse("The faces of a STEP distance are not parallel")),
            }
        }
        (StepDimensionKind::Angle, Some(to)) => {
            let to = place(model, to)?;
            if !(from.flat && to.flat) {
                return Err(refuse("A STEP angle needs two flat faces"));
            }
            let sine = length(cross(from.along, to.along));
            sine.atan2(dot(from.along, to.along).abs()).to_degrees()
        }
        _ => {
            return Err(refuse(
                "A STEP size needs one face, a distance or an angle two",
            ));
        }
    };
    // Twelve digits: a fitted radius carries noise that no author has meant.
    let value: f64 = format!("{value:.11E}")
        .parse()
        .map_err(|_| refuse("Invalid STEP dimension"))?;
    if value <= model.0.tolerance_mm {
        return Err(refuse("A STEP dimension must not be zero"));
    }
    Ok(value)
}

impl Author<'_> {
    pub(super) fn dimension(&mut self, model: &Model, change: &StepDimensionInput) -> Result<()> {
        let value = nominal(model, change)?;
        if change.deviations.is_some_and(|[low, high]| {
            !(low.is_finite()
                && high.is_finite()
                && (low < high || low == 0. && high == 0.)
                && low.abs().max(high.abs()) <= 1e9)
        }) {
            return Err(refuse(
                "The lower deviation of a STEP dimension must be below the upper one",
            ));
        }
        let target = self.products.of(change.face_id)?;
        let part = self.products.parts[target.part];
        let shape = part.shape;
        let first = self.out.emit(format!("SHAPE_ASPECT('','',#{shape},.T.)"));
        self.out.bind(part, first, target);
        let second = match change.to_face_id {
            Some(face) => {
                let target = self.products.of(face)?;
                if self.products.parts[target.part].shape != shape {
                    return Err(refuse(
                        "Both faces of a STEP dimension must lie on one part",
                    ));
                }
                let aspect = self.out.emit(format!("SHAPE_ASPECT('','',#{shape},.T.)"));
                self.out
                    .bind(self.products.parts[target.part], aspect, target);
                Some(aspect)
            }
            None => None,
        };
        let on = second.map_or(format!("#{first}"), |second| format!("#{first},#{second}"));
        let dimension = self.out.emit(match change.kind {
            StepDimensionKind::Diameter => format!("DIMENSIONAL_SIZE({on},'diameter')"),
            StepDimensionKind::Radius => format!("DIMENSIONAL_SIZE({on},'radius')"),
            StepDimensionKind::Distance => {
                format!("DIMENSIONAL_LOCATION('linear distance',$,{on})")
            }
            StepDimensionKind::Angle => format!("ANGULAR_LOCATION('angle',$,{on},.SMALL.)"),
        });
        let angular = change.kind == StepDimensionKind::Angle;
        let nominal = self.measure(angular, value, "nominal value");
        let context = self.context(part.rep)?;
        let row = format!("SHAPE_DIMENSION_REPRESENTATION('',(#{nominal}),#{context})");
        let row = self.out.emit(row);
        (self.out).emit(format!(
            "DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#{dimension},#{row})"
        ));
        if let Some([low, high]) = change.deviations {
            let low = self.measure(angular, low, "");
            let high = self.measure(angular, high, "");
            let range = self.out.emit(format!("TOLERANCE_VALUE(#{low},#{high})"));
            self.out
                .emit(format!("PLUS_MINUS_TOLERANCE(#{range},#{dimension})"));
        }
        Ok(())
    }

    fn measure(&mut self, angular: bool, value: f64, name: &str) -> usize {
        let (unit, with_unit, ty) = if angular {
            (
                self.degree(),
                "PLANE_ANGLE_MEASURE_WITH_UNIT()",
                "PLANE_ANGLE_MEASURE",
            )
        } else {
            (self.unit, "LENGTH_MEASURE_WITH_UNIT()", "LENGTH_MEASURE")
        };
        let mut parts = [
            with_unit.to_string(),
            "MEASURE_REPRESENTATION_ITEM()".into(),
            format!("MEASURE_WITH_UNIT({ty}({value:.17E}),#{unit})"),
            format!("REPRESENTATION_ITEM('{name}')"),
        ];
        parts.sort();
        self.out.emit(format!("({})", parts.join(" ")))
    }

    fn degree(&mut self) -> usize {
        if let Some(unit) = self.degree {
            return unit;
        }
        let radian = self
            .out
            .emit("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))".into());
        let size = self.out.emit(format!(
            "PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE({:.17E}),#{radian})",
            1_f64.to_radians()
        ));
        let powers = self
            .out
            .emit("DIMENSIONAL_EXPONENTS(0.,0.,0.,0.,0.,0.,0.)".into());
        let unit = self.out.emit(format!(
            "(CONVERSION_BASED_UNIT('DEGREE',#{size}) NAMED_UNIT(#{powers}) PLANE_ANGLE_UNIT())"
        ));
        self.degree = Some(unit);
        unit
    }
}

/// Whether the document reads back as what was asked for.
pub(super) fn kept(row: &Dimension, change: &StepDimensionInput, model: &Model) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.);
    let (Ok(value), Some(read)) = (nominal(model, change), row.nominal) else {
        return false;
    };
    let ends = change.deviations.map(|ends| ends.map(|d| value + d));
    near(value, read)
        && row.angular == (change.kind == StepDimensionKind::Angle)
        && row.face_ids == [change.face_id]
        && row.to_face_ids == change.to_face_id.map(|id| vec![id])
        && match (row.limits, ends) {
            (None, None) => true,
            (Some(a), Some(b)) => near(a[0], b[0]) && near(a[1], b[1]),
            _ => false,
        }
}
