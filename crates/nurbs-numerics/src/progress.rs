//! Watching long operations: how far they have come, stopping them, and the memory they hold.
//!
//! An operation marks its parts with [`Stage`]s. The stages inside one step of another share
//! its part of the way, so one percentage grows however deep the parts lie. Whoever watches
//! this thread ([`watch`], [`watched`]) is told, and stops the operation by answering `false`.
//! Between the stages the question is asked by the loops that call [`poll`] or run under a
//! [`BudgetGuard`](crate::guards::BudgetGuard), and by every [`check`](crate::check) that
//! holds, so that searches without a stage of their own can be stopped as well. A stopped
//! operation returns a typed [`Cancelled`] error (code [`CANCELLED`]) and never a partial
//! result. Nobody watching costs a counter.

use crate::{Error, Result, resource};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Error code of a cooperative cancellation.
pub const CANCELLED: &str = "NURBS_CANCELLED";

/// Typed payload: the stage that observed the cancellation request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled {
    pub stage: &'static str,
}

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} was cancelled", self.stage)
    }
}

impl From<Cancelled> for Error {
    fn from(c: Cancelled) -> Self {
        Error::new(CANCELLED, c.to_string())
    }
}

/// True when `error` came from a cooperative cancellation.
pub fn is_cancelled(error: &Error) -> bool {
    error.code == CANCELLED
}

/// Cooperative cancellation handle for work that pauses. Clones share one flag.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }
    /// Request cancellation; idempotent.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    /// `Err(Cancelled)` once cancellation was requested.
    pub fn check(&self, stage: &'static str) -> std::result::Result<(), Cancelled> {
        if self.is_cancelled() {
            Err(Cancelled { stage })
        } else {
            Ok(())
        }
    }
}

/// Is told the outermost stage of the operation and the whole percents behind it.
/// The answer `false` stops the operation.
pub type Watcher = Box<dyn FnMut(&'static str, u32) -> bool>;

/// A long operation holding more memory than this is refused, while the 4 GiB of a WebAssembly
/// module still have room for the buffers that grow between two looks.
const MAX_LIVE_BYTES: usize = 2 << 30;
/// Conditions that hold between two questions.
const PATIENCE: u32 = 4096;
/// A turn of a search takes about as long as so many of them.
const TURN: u32 = 16;

/// The part of the way, from 0 to 1, that the current step covers.
#[derive(Clone, Copy)]
struct Place {
    /// The outermost stage; empty outside of all stages.
    stage: &'static str,
    start: f64,
    width: f64,
}

thread_local! {
    static WATCHER: RefCell<Option<Watcher>> = const { RefCell::new(None) };
    static WATCHED: Cell<bool> = const { Cell::new(false) };
    static PLACE: Cell<Place> = const { Cell::new(Place { stage: "", start: 0., width: 1. }) };
    static UNASKED: Cell<u32> = const { Cell::new(0) };
    static LIVE_BYTES: Cell<usize> = const { Cell::new(0) };
}

/// Sets who watches the operations of this thread. Returns who did before.
pub fn watch(watcher: Option<Watcher>) -> Option<Watcher> {
    UNASKED.set(0);
    WATCHED.set(watcher.is_some());
    WATCHER.replace(watcher)
}

/// Runs `work` under `watcher`.
pub fn watched<T>(watcher: Watcher, work: impl FnOnce() -> T) -> T {
    struct Before(Option<Watcher>);
    impl Drop for Before {
        fn drop(&mut self) {
            watch(self.0.take());
        }
    }
    let _before = Before(watch(Some(watcher)));
    work()
}

/// The allocator of a module reports its blocks here; without reports there is no limit.
pub fn allocated(bytes: usize) {
    LIVE_BYTES.set(LIVE_BYTES.get().wrapping_add(bytes));
}
pub fn freed(bytes: usize) {
    LIVE_BYTES.set(LIVE_BYTES.get().wrapping_sub(bytes));
}

/// Refuses buffers of so many bytes before anything of them is allocated.
pub fn admit(bytes: usize, stage: &'static str) -> Result<()> {
    if LIVE_BYTES.get().saturating_add(bytes) <= MAX_LIVE_BYTES {
        return Ok(());
    }
    Err(resource(format!(
        "{stage} needs more than {} GiB of memory",
        MAX_LIVE_BYTES >> 30
    )))
}

fn ask(stage: &'static str) -> Result<()> {
    let place = PLACE.get();
    let stage = if place.stage.is_empty() {
        stage
    } else {
        place.stage
    };
    // Out of its slot while it is told, so that it may use the kernel itself.
    let Some(mut watcher) = WATCHER.take() else {
        return Ok(());
    };
    let goes_on = watcher(stage, (place.start * 100.) as u32);
    WATCHER.with_borrow_mut(|slot| {
        slot.get_or_insert(watcher);
    });
    if goes_on {
        Ok(())
    } else {
        Err(Cancelled { stage }.into())
    }
}

/// Counts the work since the last look at the memory and at the watcher.
fn work(amount: u32, stage: &'static str) -> Result<()> {
    let unasked = UNASKED.get() + amount;
    if unasked < PATIENCE {
        UNASKED.set(unasked);
        return Ok(());
    }
    UNASKED.set(0);
    admit(0, stage)?;
    if WATCHED.get() { ask(stage) } else { Ok(()) }
}

/// One turn of a loop whose length nobody knows, so that it has no share in the percentage.
pub fn poll(stage: &'static str) -> Result<()> {
    work(TURN, stage)
}

/// Step `index` of a dense solver: asks on every sixteenth, small systems stay free of it.
pub fn solver_step(index: usize) -> Result<()> {
    if index % 16 == 15 {
        poll("linear system")?;
    }
    Ok(())
}

/// A condition that holds: the kernel checks them wherever it works for long.
pub fn checked() -> Result<()> {
    work(1, "kernel operation")
}

/// A part of an operation made of steps of about the same length. It ends when dropped, and
/// so must not live across a pause of the operation.
#[must_use]
pub struct Stage {
    name: &'static str,
    outer: Place,
    steps: usize,
    begun: usize,
}

impl Stage {
    pub fn new(name: &'static str, steps: usize) -> Self {
        let outer = PLACE.get();
        let stage = Self {
            name,
            outer,
            steps: steps.max(1),
            begun: 0,
        };
        stage.enter(0, 1);
        stage
    }
    fn enter(&self, done: usize, count: usize) {
        let Place {
            stage,
            start,
            width,
        } = self.outer;
        let step = width / self.steps as f64;
        // A step beyond the promised ones stays at the end.
        let done = done.min(self.steps);
        PLACE.set(Place {
            stage: if stage.is_empty() { self.name } else { stage },
            start: start + step * done as f64,
            width: step * count.min(self.steps - done) as f64,
        });
    }
    /// Begins the next step.
    pub fn step(&mut self) -> Result<()> {
        self.steps(1)
    }
    /// Begins a step as long as `count` usual ones.
    pub fn steps(&mut self, count: usize) -> Result<()> {
        self.after(self.begun, count)
    }
    /// Begins the `count` steps that follow `done` others, for work that counts what is behind it.
    pub fn after(&mut self, done: usize, count: usize) -> Result<()> {
        self.enter(done, count);
        self.begun = done.saturating_add(count);
        admit(0, self.name)?;
        if WATCHED.get() {
            ask(self.name)
        } else {
            Ok(())
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        PLACE.set(self.outer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    type Told = Rc<RefCell<Vec<(&'static str, u32)>>>;
    fn recorder(told: &Told) -> Watcher {
        let told = told.clone();
        Box::new(move |stage, percent| {
            told.borrow_mut().push((stage, percent));
            true
        })
    }

    #[test]
    fn token_clones_share_the_flag() {
        let token = CancellationToken::new();
        let other = token.clone();
        assert!(token.check("s").is_ok());
        other.cancel();
        assert_eq!(token.check("s"), Err(Cancelled { stage: "s" }));
        let error: Error = Cancelled { stage: "loop" }.into();
        assert!(is_cancelled(&error) && error.message.contains("loop"));
    }

    #[test]
    fn stages_inside_a_step_share_its_part_of_the_way() {
        let told = Told::default();
        watched(recorder(&told), || -> Result<()> {
            let mut outer = Stage::new("outer", 4);
            for _ in 0..2 {
                outer.step()?;
                let mut inner = Stage::new("inner", 5);
                for _ in 0..5 {
                    inner.step()?;
                }
            }
            // One step as long as two usual ones, and then one more than was promised.
            outer.steps(2)?;
            Stage::new("inner", 2).step()?;
            outer.step()
        })
        .unwrap();
        let percents: Vec<u32> = told.borrow().iter().map(|&(_, percent)| percent).collect();
        assert_eq!(
            percents,
            [0, 0, 5, 10, 15, 20, 25, 25, 30, 35, 40, 45, 50, 50, 100]
        );
        assert!(told.borrow().iter().all(|&(stage, _)| stage == "outer"));
        // Work that knows how much of it is behind.
        told.borrow_mut().clear();
        watched(recorder(&told), || {
            let mut stage = Stage::new("search", 8);
            [0, 3, 7, 9]
                .into_iter()
                .try_for_each(|done| stage.after(done, 1))
        })
        .unwrap();
        assert_eq!(
            *told.borrow(),
            [
                ("search", 0),
                ("search", 37),
                ("search", 87),
                ("search", 100)
            ]
        );
        // The next operation begins its own way.
        watched(recorder(&told), || Stage::new("next", 3).step()).unwrap();
        assert_eq!(told.borrow().last(), Some(&("next", 0)));
    }

    #[test]
    fn an_answer_stops_the_operation_at_that_step() {
        for allowed in [0, 1, 7] {
            let mut left = allowed;
            let mut done = 0;
            let watcher = Box::new(move |_: &'static str, _| {
                left -= 1;
                left >= 0
            });
            let result = watched(watcher, || {
                let mut stage = Stage::new("work", 100);
                for _ in 0..100 {
                    stage.step()?;
                    done += 1;
                }
                Ok(())
            });
            let error: Error = result.unwrap_err();
            assert!(
                is_cancelled(&error) && error.message.contains("work"),
                "{error:?}"
            );
            assert_eq!(done, allowed);
        }
        // Nobody watches any more, and the place is given back.
        assert!(!WATCHED.get() && PLACE.get().stage.is_empty());
        Stage::new("work", 1).step().unwrap();
    }

    #[test]
    fn work_without_a_known_length_asks_now_and_then() {
        let told = Told::default();
        let turns = PATIENCE / TURN;
        let search = |turns| (0..turns).try_for_each(|_| poll("search"));
        watched(recorder(&told), || search(10 * turns)).unwrap();
        assert_eq!(*told.borrow(), [("search", 0); 10]);
        told.borrow_mut().clear();
        let conditions = || (0..PATIENCE).try_for_each(|_| crate::check(true, "holds"));
        watched(recorder(&told), conditions).unwrap();
        assert_eq!(*told.borrow(), [("kernel operation", 0)]);
        for work in [
            || (0..PATIENCE / TURN).try_for_each(|_| poll("search")),
            conditions,
        ] {
            let stopped = watched(Box::new(|_, _| false), work);
            assert!(is_cancelled(&stopped.unwrap_err()));
            assert!(work().is_ok());
        }
        // A condition that does not hold is told as before.
        let refused = watched(Box::new(|_, _| false), || crate::check(false, "holds"));
        assert_eq!(refused.unwrap_err().code, crate::INVALID_INPUT);
    }

    #[test]
    fn a_watcher_may_use_what_it_watches() {
        let watcher = Box::new(|_: &'static str, _| Stage::new("nested", 2).step().is_ok());
        watched(watcher, || Stage::new("work", 2).step()).unwrap();
        assert!(WATCHER.with_borrow(Option::is_none));
    }

    #[test]
    fn an_operation_that_takes_all_the_memory_is_refused() {
        allocated(MAX_LIVE_BYTES);
        assert!(poll("fit").is_ok());
        allocated(1);
        let search = (0..PATIENCE / TURN).try_for_each(|_| poll("fit"));
        for refused in [search, Stage::new("fit", 1).step(), admit(0, "fit")] {
            let error = refused.unwrap_err();
            assert_eq!(error.code, crate::RESOURCE_LIMIT);
            assert_eq!(error.message, "fit needs more than 2 GiB of memory");
        }
        freed(MAX_LIVE_BYTES + 1);
        assert!(poll("fit").is_ok() && admit(MAX_LIVE_BYTES, "fit").is_ok());
        for bytes in [MAX_LIVE_BYTES + 1, usize::MAX] {
            assert_eq!(admit(bytes, "fit").unwrap_err().code, crate::RESOURCE_LIMIT);
        }
    }
}
