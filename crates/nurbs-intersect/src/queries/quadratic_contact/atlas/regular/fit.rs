use super::*;
use bounds::{DEGREE, Exact};

pub(super) struct Span {
    pub lo: Q,
    pub hi: Q,
    pub rim: [Option<usize>; 2],
    pub radius: Q,
}
impl Span {
    fn split(self) -> [Self; 2] {
        let mid = (&self.lo + &self.hi) / int(2);
        [
            Self {
                lo: self.lo,
                hi: mid.clone(),
                rim: [self.rim[0], None],
                radius: self.radius.clone(),
            },
            Self {
                lo: mid,
                hi: self.hi,
                rim: [None, self.rim[1]],
                radius: self.radius,
            },
        ]
    }
}

pub(super) struct Path<'a> {
    strip: &'a Strip,
    f: &'a Exact,
    store: &'a storage::Storage,
    out: &'a mut QuadraticSection,
    work: &'a mut Work,
    options: Options,
    pieces: Vec<storage::Piece>,
    attempts: usize,
}

impl<'a> Path<'a> {
    pub fn new(
        strip: &'a Strip,
        f: &'a Exact,
        store: &'a storage::Storage,
        out: &'a mut QuadraticSection,
        work: &'a mut Work,
        options: Options,
    ) -> Self {
        Self {
            strip,
            f,
            store,
            out,
            work,
            options,
            pieces: Vec::new(),
            attempts: 0,
        }
    }
    fn estimate(&self, span: &Span) -> Option<storage::Piece> {
        let (y, residual) = self.f.propose(span)?;
        // The true clock joins the exact algebraic endpoints. Its distance
        // from the interpolated x clock never exceeds the larger isolator
        // radius, including after any synchronized bisections. Since the
        // entire proposed ordinate stays in [0,1], the mean value theorem
        // with the closed-strip derivative bounds gives a uniform error.
        let dy = (residual + &self.strip.max_x * &span.radius) / &self.strip.min_y;
        let error = dy.max(span.radius.clone());
        let step = (&span.hi - &span.lo) / int(DEGREE);
        let poles = y
            .into_iter()
            .enumerate()
            .map(|(i, v)| [&span.lo + &step * int(i), v, Q::one()])
            .collect::<Vec<_>>();
        self.store
            .materialize(poles.clone(), error.clone(), self.strip.axis, 1)?;
        Some(storage::Piece { poles, error })
    }
    pub fn add(&mut self, span: Span, depth: usize) -> Option<()> {
        self.attempts += 1;
        if self.attempts > 512 || self.out.branches.len() >= 1024 || span.lo >= span.hi {
            return None;
        }
        self.work.charge(DEGREE + 1)?;
        if let Some(piece) = self.estimate(&span) {
            if let Some(last) = self.pieces.last() {
                if last.poles.last() != piece.poles.first() {
                    return None;
                }
                if (self.pieces.len() + 1) * DEGREE >= 256 {
                    self.flush()?;
                }
            }
            self.pieces.push(piece);
            return Some(());
        }
        if depth >= self.options.max_depth.min(16) {
            return None;
        }
        for child in span.split() {
            self.add(child, depth + 1)?;
        }
        Some(())
    }
    pub fn flush(&mut self) -> Option<()> {
        storage::publish(&self.pieces, self.store, self.out)?;
        self.pieces.clear();
        Some(())
    }
}
