//! Pauses inside long operations.
//!
//! An operation written as an `async fn` hands control back at each [`pause`]; a host that
//! wants to stay responsive polls it step by step and may drop it to cancel. Everyone else
//! calls [`complete`], which runs the same code to the end.
use std::future::Future;
use std::task::{Context, Poll, Waker};

/// Hands control back to whoever polls the operation, once.
pub async fn pause() {
    let mut paused = false;
    std::future::poll_fn(|_| {
        if std::mem::replace(&mut paused, true) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Runs an operation whose only reason to wait is [`pause`].
pub fn complete<T>(operation: impl Future<Output = T>) -> T {
    let mut operation = std::pin::pin!(operation);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(result) = operation.as_mut().poll(&mut context) {
            return result;
        }
    }
}
