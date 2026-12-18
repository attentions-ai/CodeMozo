//! Hulls, knots and the tools that time the work on them.

pub mod hull;  // => import src/hull.rs
pub mod knot;  // => import src/knot.rs
pub mod timing;  // => import src/timing.rs

pub use crate::hull::{hull, Hull};  // => import src/hull.rs::Hull; import src/hull.rs::hull
pub use crate::knot::Knot;  // => import src/knot.rs::Knot

/// Where the harbor keeps its logs.
#[cfg(unix)]
pub fn log_path() -> &'static str {
    "/var/log/harbor"
}

#[cfg(windows)]
pub fn log_path() -> &'static str {
    "C:\\harbor\\log"
}

pub mod rigging {
    use super::Hull;  // => import src/hull.rs::Hull

    /// A line from one hull to another.
    pub enum Line {
        Tow(Hull, u32),  // => inherits ::rigging.Line; ref src/hull.rs::Hull
        Moor(Box<Hull>),  // => inherits ::rigging.Line; ref src/hull.rs::Hull
        Slack,
    }

    impl Line {
        pub fn depth(&self) -> u32 {
            match self {
                Line::Tow(ref hull, extra) => hull.depth + extra,  // => field ::rigging.Line.Tow.0; field ::rigging.Line.Tow.1; field src/hull.rs::Hull.depth; ref ::rigging.Line.Tow
                Line::Moor(hull) => hull.depth,  // => field ::rigging.Line.Moor.0; field src/hull.rs::Hull.depth; ref ::rigging.Line.Moor
                Line::Slack => 0,  // => field ::rigging.Line.Slack; ref ::rigging.Line
            }
        }
    }
}
