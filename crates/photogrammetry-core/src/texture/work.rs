//! One place that counts elementary steps, reports progress and stops a run.
use crate::Result;

/// Upper bound on elementary steps (depth-buffer pixels, texel samples, chart
/// overlap tests) of one bake. Ordinary jobs stay hundreds of times below it;
/// it stops pathological meshes, such as a million triangles that each cover
/// every photo.
pub(super) const MAX_STEPS: u64 = 60_000_000_000;
/// Steps between two progress calls, a few milliseconds of work.
const REPORT_EVERY: u64 = 1 << 20;

pub(super) struct Work<'a> {
    progress: &'a mut dyn FnMut(&str, usize, usize) -> bool,
    stage: &'static str,
    done: usize,
    total: usize,
    steps: u64,
    pending: u64,
}

impl<'a> Work<'a> {
    pub fn new(progress: &'a mut dyn FnMut(&str, usize, usize) -> bool) -> Self {
        Self {
            progress,
            stage: "texture",
            done: 0,
            total: 1,
            steps: 0,
            pending: 0,
        }
    }
    fn report(&mut self) -> Result<()> {
        self.pending = 0;
        if (self.progress)(self.stage, self.done, self.total) {
            Ok(())
        } else {
            Err(crate::error("Cancelled"))
        }
    }
    pub fn stage(&mut self, stage: &'static str, total: usize) -> Result<()> {
        self.stage = stage;
        self.total = total;
        self.done = 0;
        self.report()
    }
    pub fn at(&mut self, done: usize) -> Result<()> {
        self.done = done;
        self.report()
    }
    #[inline]
    pub fn spend(&mut self, steps: u64) -> Result<()> {
        self.pending += steps;
        if self.pending < REPORT_EVERY {
            return Ok(());
        }
        self.steps = self.steps.saturating_add(self.pending);
        if self.steps > MAX_STEPS {
            return Err(crate::error(format!(
                "Texture work exceeds the limit of {MAX_STEPS} steps; simplify the surface"
            )));
        }
        self.report()
    }
}
