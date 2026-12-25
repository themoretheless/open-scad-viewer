//! Guided subtraction of independently editable OpenSCAD scene parts.
use super::*;
use std::collections::BTreeSet;

impl Model {
    pub(crate) fn can_subtract(&self) -> bool {
        !self.dirty && (self.scene_meshes.len() >= 2 || self.brep_bodies().take(2).count() == 2)
    }

    pub(crate) fn subtract_group_id(&self, index: usize) -> Option<u32> {
        if let Some(&group) = self.groups.bodies.get(index) {
            return Some(group);
        }
        let (group, object) = self
            .groups
            .nurbs
            .get(index.checked_sub(self.scene_meshes.len())?)?;
        object.definition.get("brep").map(|_| *group)
    }

    pub(crate) fn subtract_operand_name(&self, index: usize) -> String {
        index
            .checked_sub(self.scene_meshes.len())
            .and_then(|i| self.groups.nurbs.get(i))
            .and_then(|(_, o)| o.definition["name"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Тело {}", index + 1))
    }

    pub(crate) fn nurbs_highlighted(&self, index: usize) -> bool {
        if self.dialog == "subtract" {
            self.subtract_highlighted(self.scene_meshes.len() + index)
        } else {
            self.selected_nurbs == Some(index)
        }
    }

    pub(crate) fn body_highlighted(&self, index: usize) -> bool {
        if self.dialog == "subtract" {
            self.subtract_highlighted(index)
        } else {
            self.selected == Some(index)
        }
    }

    fn subtract_highlighted(&self, index: usize) -> bool {
        self.state["subtractGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
            .any(|id| id.as_u64() == Some(index as u64))
    }

    pub(super) fn begin_subtract(&mut self) -> Result<(), String> {
        if !self.can_subtract() {
            return Err("Соберите минимум два тела".into());
        }
        self.dialog = "subtract".into();
        let selected = self
            .selected
            .or_else(|| self.selected_nurbs.map(|i| i + self.scene_meshes.len()))
            .filter(|&i| self.subtract_group_id(i).is_some());
        self.state["subtractGroups"] = json!([selected.into_iter().collect::<Vec<_>>(), []]);
        self.state["subtractField"] = json!(if selected.is_some() { "b" } else { "a" });
        Ok(())
    }

    pub(crate) fn pick_subtract(&mut self, index: usize, extend: bool) -> Result<(), String> {
        if self.dirty || self.subtract_group_id(index).is_none() {
            return Err("Выбранное тело недоступно".into());
        }
        let mut groups: [Vec<usize>; 2] =
            serde_json::from_value(self.state["subtractGroups"].clone())
                .map_err(|e| e.to_string())?;
        crate::subtract_selection::pick(
            &mut groups,
            usize::from(self.state["subtractField"] == "b"),
            index,
            extend,
        );
        self.state["subtractGroups"] = json!(groups);
        Ok(())
    }

    pub(super) fn apply_subtract(&mut self) -> Result<(), String> {
        let [a, b]: [Vec<usize>; 2] = serde_json::from_value(self.state["subtractGroups"].clone())
            .map_err(|e| e.to_string())?;
        let (&base, _) = a.split_first().ok_or("Заполните поле A")?;
        if b.is_empty() {
            return Err("Заполните поле B".into());
        }
        let ids: BTreeSet<_> = a.iter().chain(&b).copied().collect();
        if self.dirty
            || ids.len() != a.len() + b.len()
            || ids.iter().any(|&i| self.subtract_group_id(i).is_none())
        {
            return Err("Проверьте выбранные тела".into());
        }
        let mesh_count = self.scene_meshes.len();
        let retained = base >= mesh_count;
        if ids.iter().any(|&i| (i >= mesh_count) != retained) {
            return Err("Смешанное вычитание сетки и B-rep пока недоступно".into());
        }
        let frame = self
            .groups
            .world_frame(self.subtract_group_id(base).unwrap());
        if ids
            .iter()
            .any(|&i| self.groups.world_frame(self.subtract_group_id(i).unwrap()) != frame)
        {
            return Err("Тела находятся в разных системах координат".into());
        }
        let fold = |indices: &[usize]| -> Result<Value, String> {
            let bodies: Vec<_> = indices
                .iter()
                .map(|&i| {
                    if retained {
                        return self.groups.nurbs[i - mesh_count].1.definition.clone();
                    }
                    let mesh = &self.scene_meshes[i];
                    json!({"mesh":{"positions":mesh.positions,"indices":mesh.indices}})
                })
                .collect();
            if bodies.len() == 1 {
                return Ok(bodies.into_iter().next().unwrap());
            }
            let union = crate::sweep_body::geometry(
                json!({"op":"cad_boolean_bodies","operation":"union","bodies":bodies}),
            )?;
            union
                .get(0)
                .cloned()
                .ok_or_else(|| "Пустая группа тел".into())
        };
        let result = crate::sweep_body::geometry(
            json!({"op":"cad_boolean_bodies","operation":"difference","bodies":[fold(&a)?,fold(&b)?]}),
        )?;
        if retained {
            let first = base - mesh_count;
            let replacement = result
                .get(0)
                .map(|body| {
                    let mut definition = self.groups.nurbs[first].1.definition.clone();
                    definition["brep"] = body["brep"].clone();
                    crate::nurbs::Object::from_definition("brep", definition)
                })
                .transpose()?;
            let selected = replacement
                .as_ref()
                .map(|_| first - ids.range(..base).count());
            self.record(self.history_entry(Change::Groups));
            let groups = Arc::make_mut(&mut self.groups);
            let mut remove = ids;
            if let Some(object) = replacement {
                groups.nurbs[first].1 = Arc::new(object);
                remove.remove(&base);
            }
            for i in remove.into_iter().rev() {
                groups.nurbs.remove(i - mesh_count);
            }
            self.select(None);
            if let Some(i) = selected {
                self.select_nurbs(i)?;
            }
            self.dialog.clear();
            return Ok(());
        }
        let replacement = result.get(0).map(super::face_edit::mesh_call).transpose()?;
        let mut units: Vec<_> = self.source.encode_utf16().collect();
        let mut spans: Vec<_> = ids
            .iter()
            .map(|&i| (self.body_sources[i].clone(), i))
            .collect();
        spans.sort_by_key(|(range, _)| range.start);
        let mut boundary = units.len();
        for (range, i) in spans.into_iter().rev() {
            if range.end > boundary {
                return Err("Исходные диапазоны тел пересекаются".into());
            }
            boundary = range.start;
            let text = if i == base {
                replacement.as_deref().unwrap_or("")
            } else {
                ""
            };
            units.splice(range, text.encode_utf16());
        }
        let mut groups = self.groups.clone();
        let scene = Arc::make_mut(&mut groups);
        let mut removed = ids;
        if replacement.is_some() {
            removed.remove(&base);
        }
        for &i in removed.iter().rev() {
            scene.materials.remove(i);
            scene.bodies.remove(i);
        }
        let next = String::from_utf16(&units).map_err(|e| e.to_string())?;
        self.replace_and_build_count(next, Some(scene.bodies.len()))?;
        self.groups = groups;
        self.select(replacement.map(|_| base - removed.range(..base).count()));
        self.dialog.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtracting_exact_parts_keeps_identity_and_restores_the_cutter_on_undo() {
        let mut model = Model::new();
        for (name, x) in [("stock", 0), ("cutter", 5)] {
            let brep = crate::sweep_body::geometry(
                json!({"op":"brep_nurbs_box","min":[x,0,0],"max":[x+10,10,10]}),
            )
            .unwrap();
            let object = crate::nurbs::Object::from_definition(
                "brep",
                json!({"id":name,"name":name,"brep":brep}),
            )
            .unwrap();
            Arc::make_mut(&mut model.groups)
                .nurbs
                .push((0, Arc::new(object)));
        }
        model.select_nurbs(0).unwrap();
        model
            .dispatch("executeCommand", &[json!("brep-difference")])
            .unwrap();
        model.dispatch("pickSubtractBody", &[json!(1)]).unwrap();
        model.dispatch("applySubtract", &[]).unwrap();
        assert_eq!(model.groups.nurbs.len(), 1);
        assert_eq!(model.groups.nurbs[0].1.definition["id"], "stock");
        assert!((model.brep_bodies().next().unwrap().1.volume() - 500.).abs() < 1e-6);
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.groups.nurbs[1].1.definition["id"], "cutter");
        model.dispatch("redo", &[]).unwrap();
        assert_eq!(model.groups.nurbs.len(), 1);
    }
}
