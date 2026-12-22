//! Undo records hold the previous source revision or the sketches removed by one edit.
//! Rebuilding a source revision restores its CAD bodies through the ordinary compiler.
use crate::history_timeline::Timeline;
use crate::sketch_document::Sketch;
use std::sync::Arc;

pub struct SourceRevision {
    pub built: Arc<str>,
    pub draft: Option<String>,
    pub status: String,
    pub file: String,
}

pub enum Change {
    Groups,
    Source(SourceRevision),
    Sketches {
        start: usize,
        count: usize,
        previous: Vec<Sketch>,
    },
}

pub struct Entry {
    pub active_edge: Option<u64>,
    pub selected_edges: Vec<usize>,
    pub face_triangle: Option<usize>,
    pub moved_sketches: Vec<(usize, Sketch)>,
    pub groups: Arc<crate::scene_groups::SceneGroups>,
    pub change: Change,
    pub nurbs: Option<usize>,
    pub sketch: Option<usize>,
    pub body: Option<usize>,
}

impl Entry {
    fn size(&self) -> usize {
        self.groups.retained_bytes()
            + self
                .moved_sketches
                .iter()
                .map(|(_, s)| size_of::<Sketch>() + s.kind.len() + s.points.len() * 16)
                .sum::<usize>()
            + match &self.change {
                Change::Groups => 0,
                Change::Source(s) => s.built.len() + s.draft.as_ref().map_or(0, String::len),
                Change::Sketches { previous, .. } => previous
                    .iter()
                    .map(|s| std::mem::size_of::<Sketch>() + s.points.len() * 16 + s.kind.len())
                    .sum(),
            }
    }
}

pub struct History(Timeline<Option<Entry>>);
impl Default for History {
    fn default() -> Self {
        Self(Timeline::new())
    }
}

impl History {
    pub fn record(&mut self, entry: Entry) {
        self.0.record(Some(entry));
        self.trim();
    }
    fn trim(&mut self) {
        while self
            .0
            .retain_budget(self.0.entries().iter().flatten().map(Entry::size).sum())
        {}
    }
    pub fn can_undo(&self) -> bool {
        self.0.target(false).is_some()
    }
    pub fn can_redo(&self) -> bool {
        self.0.target(true).is_some()
    }
    pub fn take(&mut self, redo: bool) -> Option<Entry> {
        self.0.exchange(redo, None).flatten()
    }
    pub fn finish(&mut self, redo: bool, inverse: Entry) {
        self.0.fill_target(!redo, Some(inverse));
    }
    pub fn rollback(&mut self, redo: bool, entry: Entry) {
        self.0.exchange(!redo, Some(entry));
    }
}
