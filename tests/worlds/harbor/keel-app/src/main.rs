use keel_kit::rigging::Line;  // => import keel-kit:src/lib.rs::rigging.Line
use keel_kit::timing::{timed, timed_ok};  // => import keel-kit:src/timing.rs::timed; import keel-kit:src/timing.rs::timed_ok
use keel_kit::{Hull, Knot};  // => import keel-kit:src/hull.rs::Hull; import keel-kit:src/knot.rs::Knot

mod fleet;  // => import src/fleet.rs
mod tide;  // => import src/tide.rs

#[derive(Default)]
struct Config {
    depth: u32,
    name: String,
}

fn main() -> Result<(), String> {
    let config = Config::default();  // => ref ::Config
    let (hull, _) = timed(|| keel_kit::hull(config.depth));  // => call keel-kit:src/hull.rs::hull; call keel-kit:src/timing.rs::timed; field ::Config.depth
    hull.seal();  // => call keel-kit:src/hull.rs::Hull.seal
    let (spare, _) = timed_ok(|| Hull::launch(config.depth + 2))?;  // => call keel-kit:src/hull.rs::Hull.launch; call keel-kit:src/timing.rs::timed_ok; field ::Config.depth
    spare.seal();  // => call keel-kit:src/hull.rs::Hull.seal
    let bow = "bow".tie();  // => call keel-kit:src/knot.rs::Knot.tie
    let sealed = |h: &Hull| h.seal();  // => call keel-kit:src/hull.rs::Hull.seal; ref keel-kit:src/hull.rs::Hull
    sealed(&spare);
    let depth = Some(spare).map(|h| h.depth).unwrap_or(0);  // => field keel-kit:src/hull.rs::Hull.depth
    let flag = hull.tie();  // => call keel-kit:src/knot.rs::Hull.tie
    let line = Line::Tow(hull, depth);  // => call keel-kit:src/lib.rs::rigging.Line.Tow; ref keel-kit:src/lib.rs::rigging.Line
    println!("{bow} {flag} {} {} {}", line.depth(), keel_kit::log_path(), config.name);  // => call keel-kit:src/lib.rs::log_path; call keel-kit:src/lib.rs::rigging.Line.depth; field ::Config.name
    Ok(())
}
