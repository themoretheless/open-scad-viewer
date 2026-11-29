//! Group membership belongs to the editable scene, independently of its tessellation.
use std::{ops::Range, sync::Arc};

#[derive(Clone, Default)]
pub struct SceneGroups {
    pub nurbs: Vec<(u32, Arc<crate::nurbs::Object>)>,
    pub frames: Vec<math_core::affine::AffineMatrix>,
    pub parents: Vec<u32>,
    pub names: Vec<String>,
    // Zero denotes an ungrouped object. Other values index names starting at one.
    pub materials: Vec<Option<crate::material::Material>>,
    pub bodies: Vec<u32>,
    pub sketches: Vec<u32>,
}

impl SceneGroups {
    pub fn world_frame(&self, mut id: u32) -> math_core::affine::AffineMatrix {
        let mut frame = math_core::affine::IDENTITY;
        while id != 0 {
            let i = id as usize - 1;
            frame = math_core::affine::multiply(self.frames[i], frame);
            id = self.parents[i];
        }
        frame
    }
    pub fn local_frame(
        &self,
        parent: u32,
        world: math_core::affine::AffineMatrix,
    ) -> Result<math_core::affine::AffineMatrix, String> {
        use math_core::{affine, viewport};
        let inverse = viewport::inverse(&affine::to_row_major(self.world_frame(parent)))
            .ok_or("Необратимое преобразование группы")?;
        let local = affine::multiply(affine::from_row_major(inverse), world);
        if viewport::inverse(&affine::to_row_major(local)).is_none() {
            return Err("Необратимое преобразование группы".into());
        }
        Ok(local)
    }
    pub fn name(&self, id: u32) -> &str {
        id.checked_sub(1)
            .and_then(|i| self.names.get(i as usize))
            .map(String::as_str)
            .unwrap_or("")
    }
    pub fn id(&self, name: &str) -> Option<u32> {
        if name.is_empty() {
            Some(0)
        } else {
            self.names
                .iter()
                .position(|s| s == name)
                .map(|i| i as u32 + 1)
        }
    }
    pub fn retained_bytes(&self) -> usize {
        (self.parents.len() + self.sketches.len() + self.bodies.len()) * size_of::<u32>()
            + self.materials.len() * size_of::<Option<crate::material::Material>>()
            + self
                .materials
                .iter()
                .flatten()
                .map(|m| m.color.len() + m.name.len())
                .sum::<usize>()
            + self
                .nurbs
                .iter()
                .map(|(_, object)| object.retained_bytes())
                .sum::<usize>()
            + self.frames.len() * size_of::<math_core::affine::AffineMatrix>()
            + self.names.iter().map(String::len).sum::<usize>()
    }
}

/// Preserve parts outside the edited source span, including identical calls on either
/// side of an insertion. In-place replacements inherit the corresponding membership.
pub fn rebuild(
    groups: &mut Arc<SceneGroups>,
    active: u32,
    old_source: &str,
    new_source: &str,
    old: &[Range<usize>],
    new: &[Range<usize>],
) {
    if old_source == new_source && old == new {
        return;
    }
    let before: Vec<_> = old_source.encode_utf16().collect();
    let after: Vec<_> = new_source.encode_utf16().collect();
    let prefix = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut left = 0;
    while left < old.len().min(new.len()) && old[left] == new[left] && old[left].end <= prefix {
        left += 1
    }
    let mut right = 0;
    while right < old.len().min(new.len()) - left {
        let a = &old[old.len() - 1 - right];
        let b = &new[new.len() - 1 - right];
        if a.start < before.len() - suffix
            || b.start < after.len() - suffix
            || before.len() - a.start != after.len() - b.start
            || before.len() - a.end != after.len() - b.end
        {
            break;
        }
        right += 1
    }
    let old_count = old.len() - left - right;
    let new_count = new.len() - left - right;
    if new_count != old_count {
        let scene = Arc::make_mut(groups);
        scene
            .materials
            .splice(left..left + old_count, std::iter::repeat_n(None, new_count));
        scene.bodies.splice(
            left..left + old_count,
            std::iter::repeat_n(active, new_count),
        );
    }
}
