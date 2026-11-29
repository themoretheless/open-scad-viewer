use planar_geometry::{
    sketch_offset,
    sketch_shapes::CurveKind,
    sketch_transform::{self, AnalyticCurve, Transform},
};
use serde_json::{json, Value};

pub struct Sketch {
    pub elevation: f64,
    pub kind: String,
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
    pub slot: Option<crate::slot::Slot>,
    pub analytic: Option<AnalyticCurve>,
}

impl Sketch {
    pub fn from_slot(slot: crate::slot::Slot, elevation: f64) -> Result<Self, String> {
        let points = planar_geometry::sketch_shapes::slot(slot.a, slot.b, slot.width)
            .map_err(|e| e.message)?;
        Ok(Self {
            elevation,
            kind: "slot".into(),
            points,
            closed: true,
            analytic: None,
            slot: Some(slot),
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.elevation.is_finite() {
            return Err("Некорректная плоскость эскиза".into());
        }
        sketch_offset::validate(&self.points, self.closed).map_err(|error| error.message)
    }

    pub fn snapshot(&self) -> Value {
        let mut value = json!({"elevation":self.elevation,"kind":self.kind,"points":self.points,"closed":self.closed});
        if let Some(slot) = self.slot {
            value["slot"] = json!({"a":slot.a,"b":slot.b,"width":slot.width});
        }
        if let Some(curve) = self.analytic {
            let kind = if curve.kind == CurveKind::Circle {
                "circle"
            } else {
                "arc"
            };
            value["analytic"] = json!({"kind":kind,"center":curve.center,"radius":curve.radius,"start":curve.start,"sweep":curve.sweep});
        }
        value
    }

    pub fn transform(&self, input: &Value) -> Result<Self, String> {
        let options = Transform {
            delta: serde_json::from_value(input["delta"].clone()).map_err(|e| e.to_string())?,
            angle: input["angle"].as_f64().ok_or("Expected angle")?,
            scale: input["scale"].as_f64().ok_or("Expected scale")?,
            pivot: serde_json::from_value(input["pivot"].clone()).map_err(|e| e.to_string())?,
        };
        if let Some(slot) = self.slot {
            let centers = sketch_transform::transform(&[slot.a, slot.b], None, options)
                .map_err(|e| e.message)?;
            return Self::from_slot(
                crate::slot::Slot {
                    a: centers.points[0],
                    b: centers.points[1],
                    width: slot.width * options.scale,
                },
                self.elevation,
            );
        }
        let geometry = sketch_transform::transform(&self.points, self.analytic, options)
            .map_err(|e| e.message)?;
        Ok(Self {
            elevation: self.elevation,
            slot: None,
            kind: self.kind.clone(),
            points: geometry.points,
            closed: self.closed,
            analytic: geometry.analytic,
        })
    }

    pub fn offset(&self, distance: f64) -> Result<Self, String> {
        if !distance.is_finite() || distance.abs() < 0.001 {
            return Err("Enter a nonzero offset.".into());
        }
        if let Some(slot) = self.slot {
            return Self::from_slot(
                crate::slot::Slot {
                    width: slot.width + 2. * distance,
                    ..slot
                },
                self.elevation,
            );
        }
        let (points, analytic) = if let Some(mut curve) = self.analytic {
            curve.radius += distance;
            (curve.sample().map_err(|e| e.message)?, Some(curve))
        } else {
            if !self.closed {
                return Err("Offset requires a closed contour or an analytic arc.".into());
            }
            (
                sketch_offset::offset(&self.points, distance).map_err(|e| e.message)?,
                None,
            )
        };
        Ok(Self {
            elevation: self.elevation,
            slot: None,
            kind: self.kind.clone(),
            points,
            closed: self.closed,
            analytic,
        })
    }
}
