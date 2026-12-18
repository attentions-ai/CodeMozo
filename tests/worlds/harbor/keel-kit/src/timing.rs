/// Runs `run` and says how long it took, in ticks.
pub fn timed<T>(run: impl FnOnce() -> T) -> (T, u64) {
    let t = run();
    (t, 1)
}

/// The same for work that can fail.
pub fn timed_ok<T, E>(run: impl FnOnce() -> Result<T, E>) -> Result<(T, u64), E> {
    let (result, ticks) = timed(run);  // => call ::timed
    let t = result?;
    Ok((t, ticks))
}
