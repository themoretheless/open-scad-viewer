use super::*;
use polygon_core::scene_flatten::{bounds, selection_matrix};
use std::collections::HashSet;

impl Model {
    pub(super) fn transform_group(&mut self, input: &Value) -> Result<(), String> {
        if self.active_group == 0 || self.dirty {
            return Err("Выберите группу в актуальной сборке".into());
        }
        let delta: [f64; 3] =
            serde_json::from_value(input["delta"].clone()).map_err(|e| e.to_string())?;
        let angle = input["angle"].as_f64().ok_or("Введите угол")?;
        let scale = input["scale"]
            .as_f64()
            .filter(|s| *s >= 0.001)
            .ok_or("Масштаб должен быть не меньше 0,001")?;
        let group = self.active_group;
        let mut branch: HashSet<_> = crate::group_edit::tree(&self.groups.parents, group)
            .into_iter()
            .map(|[id, _]| id)
            .collect();
        branch.insert(group);
        if self.groups.nurbs.iter().any(|(id, _)| branch.contains(id)) {
            return Err("Преобразование группы с NURBS недоступно".into());
        }
        let members = |ids: &[u32]| {
            ids.iter()
                .enumerate()
                .filter_map(|(i, id)| branch.contains(id).then_some(i))
                .collect::<Vec<_>>()
        };
        let bodies = members(&self.groups.bodies);
        let sketches = members(&self.groups.sketches);
        let mut extrema = Vec::new();
        for &i in &bodies {
            let (min, max) = bounds(std::slice::from_ref(&self.scene_meshes[i].positions))
                .map_err(|e| e.message)?;
            extrema.extend(min);
            extrema.extend(max);
        }
        for &i in &sketches {
            let sketch = &self.sketches[i];
            for &[x, y] in &sketch.points {
                extrema.extend([x, y, sketch.elevation]);
            }
        }
        let points = std::slice::from_ref(&extrema);
        let (min, max) = bounds(points).map_err(|_| "В группе нет тел или эскизов")?;
        let matrix =
            selection_matrix(points, delta, [0., 0., 1.], angle, scale).map_err(|e| e.message)?;
        let frame = self.groups.local_frame(
            self.groups.parents[group as usize - 1],
            math_core::affine::multiply(matrix, self.groups.world_frame(group)),
        )?;
        let pivot = [min[0] * 0.5 + max[0] * 0.5, min[1] * 0.5 + max[1] * 0.5];
        let options =
            json!({"delta":[delta[0],delta[1]],"angle":angle,"scale":scale,"pivot":pivot});
        let mut edits = Vec::new();
        for i in sketches {
            let mut next = self.sketches[i].transform(&options)?;
            next.elevation = matrix[2][3] + matrix[2][2] * next.elevation;
            next.validate()?;
            edits.push((i, next));
        }
        let mut entry = self.history_entry(if bodies.is_empty() {
            Change::Groups
        } else {
            Change::Source(self.source_revision())
        });
        if !bodies.is_empty() {
            let units: Vec<_> = self.source.encode_utf16().collect();
            let mut next = Vec::with_capacity(units.len());
            let mut start = 0;
            let prefix: Vec<_> = format!("multmatrix({}) {{\n", json!(matrix))
                .encode_utf16()
                .collect();
            for i in bodies {
                let span = self
                    .body_sources
                    .get(i)
                    .ok_or("Нет редактируемого вызова для тела")?;
                if span.start < start || span.end > units.len() {
                    return Err("Перекрывающиеся вызовы сцены".into());
                }
                next.extend_from_slice(&units[start..span.start]);
                next.extend_from_slice(&prefix);
                next.extend_from_slice(&units[span.clone()]);
                next.extend("\n}".encode_utf16());
                start = span.end;
            }
            next.extend_from_slice(&units[start..]);
            let source = String::from_utf16(&next).map_err(|e| e.to_string())?;
            let old = std::mem::replace(&mut self.source, source);
            if let Err(e) = self.build() {
                self.source = old;
                return Err(e);
            }
        }
        for (i, next) in edits {
            entry
                .moved_sketches
                .push((i, std::mem::replace(&mut self.sketches[i], next)));
        }
        Arc::make_mut(&mut self.groups).frames[group as usize - 1] = frame;
        if let Some(i) = entry.sketch {
            self.select_sketch(i)?
        } else {
            self.select(entry.body)
        }
        self.record(entry);
        Ok(())
    }
}
