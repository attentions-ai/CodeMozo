//! Says where the time goes. Set `CODEMOZO_TIMES` to see how long each step of `codemozo index` took.

use std::sync::Mutex;
use std::time::Instant;

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub fn wanted() -> bool {
    std::env::var_os("CODEMOZO_TIMES").is_some_and(|v| !v.is_empty())
}

/// Starts the clock
pub fn start() {
    if wanted() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// Prints how long the step that just ended took, and starts the clock for the next one
pub fn step(name: &str) {
    if !wanted() {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if let Some(then) = *last {
        eprintln!("time {:>9.3} s  {name}", (now - then).as_secs_f64());
    }
    *last = Some(now);
}
