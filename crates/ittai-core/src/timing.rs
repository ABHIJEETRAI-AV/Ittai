//! Monotonic process start time used by the feel gates.

use std::sync::OnceLock;
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();

/// Record the process start time. Call this once, at the top of `main`.
pub fn mark_start() {
    let _ = START.get_or_init(Instant::now);
}

/// Milliseconds since [`mark_start`], or 0 when it was not called.
pub fn elapsed_ms() -> u128 {
    START
        .get()
        .map(|start| start.elapsed().as_millis())
        .unwrap_or(0)
}
