use crate::slot::Slot;
use geometry_ops::cad_quantity;
use serde_json::{json, Value};

const IDS: [&str; 6] = ["ax", "ay", "bx", "by", "width", "length"];

pub struct SlotDraft {
    text: [String; 6],
    // Recreate only fields recomputed from another input, preserving the caret in the active field.
    revisions: [u64; 6],
}

impl SlotDraft {
    pub fn new(width: f64) -> Self {
        Self {
            text: [0., 0., 20., 0., width, 20. + width].map(|v| v.to_string()),
            revisions: [0; 6],
        }
    }

    fn quantity(&self, i: usize) -> Result<f64, String> {
        cad_quantity::parse(&self.text[i], "length")
            .map_err(|_| "Проверьте координаты и размеры паза".into())
    }

    fn definition(&self) -> Result<Slot, String> {
        Ok(Slot {
            a: [self.quantity(0)?, self.quantity(1)?],
            b: [self.quantity(2)?, self.quantity(3)?],
            width: self.quantity(4)?,
        })
    }

    pub fn slot(&self) -> Result<Slot, String> {
        let slot = self.definition()?;
        let distance = slot
            .center_distance()
            .ok_or("Проверьте центры и ширину паза")?;
        let length = self.quantity(5)?;
        if (length - distance - slot.width).abs() > 1e-8 {
            return Err("Длина паза должна быть больше ширины".into());
        }
        planar_geometry::sketch_shapes::slot_caps(slot.a, slot.b, slot.width)
            .ok_or("Контур выходит за пределы координат")?;
        Ok(slot)
    }

    fn set_computed(&mut self, index: usize, value: f64) {
        self.text[index] = value.to_string();
        self.revisions[index] += 1;
    }

    pub fn edit(&mut self, id: &str, text: &str) -> Result<(), String> {
        let i = IDS
            .iter()
            .position(|key| *key == id)
            .ok_or("Неизвестное поле паза")?;
        self.text[i] = text.into();
        if let Ok(slot) = self.definition() {
            if i == 5 {
                if let Ok(length) = self.quantity(5) {
                    if let Some(updated) = slot.resize(Some(length), None) {
                        self.set_computed(2, updated.b[0]);
                        self.set_computed(3, updated.b[1]);
                    }
                }
            } else if let Some(distance) = slot.center_distance() {
                self.set_computed(5, distance + slot.width);
            }
        }
        Ok(())
    }

    pub fn fields(&self) -> Vec<Value> {
        let mut fields: Vec<Value> =
            serde_json::from_str(include_str!("../project/slot-fields.json")).unwrap();
        for field in &mut fields {
            let id = field["id"].as_str().unwrap();
            let i = IDS.iter().position(|key| *key == id).unwrap();
            field["inputKey"] = json!(format!("slot-draft-{id}-{}", self.revisions[i]));
            field["initial"] = json!(self.text[i]);
            field["label"] = field["ru"].clone();
        }
        fields
    }
}
