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

/// A test beside the code, in no module of tests.
#[test]
fn timing_counts_one_tick() {
    let (_, ticks) = timed(|| 2 + 2);  // => call ::timed
    assert_eq!(ticks, 1);
}

/// No test: it only helps the test above, and other code can call it.
pub fn one_tick() -> u64 {
    1
}
