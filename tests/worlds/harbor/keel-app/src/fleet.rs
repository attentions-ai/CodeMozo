use keel_kit::rigging;  // => import keel-kit:src/lib.rs
use keel_kit::Knot;  // => import keel-kit:src/knot.rs::Knot

/// A parameter may share its name with a module: `rigging::Line` is still the module's.
pub fn tow_depth(rigging: &rigging::Line) -> u32 {  // => ref keel-kit:src/lib.rs::rigging.Line
    match rigging {
        rigging::Line::Tow(hull, _) => hull.depth,  // => field keel-kit:src/hull.rs::Hull.depth; field keel-kit:src/lib.rs::rigging.Line.Tow.0; ref keel-kit:src/lib.rs::rigging.Line.Tow
        _ => 0,
    }
}

pub struct Fleet<K> {
    pub flag: K,
}

impl<K: Knot> Fleet<K> {  // => ref keel-kit:src/knot.rs::Knot
    pub fn call_out(&self) -> String {
        self.flag.tie()  // => call keel-kit:src/knot.rs::Knot.tie; field ::Fleet.flag
    }
}

/// Ties each in turn.
pub fn tie_all<T: Knot + Clone>(knots: &[T]) -> Vec<String> {  // => ref keel-kit:src/knot.rs::Knot
    knots.iter().map(|k| k.retie()).collect()  // => call keel-kit:src/knot.rs::Knot.retie
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slack_has_no_depth() {
        assert_eq!(tow_depth(&rigging::Line::Slack), 0);  // => call ::tow_depth; field keel-kit:src/lib.rs::rigging.Line.Slack; ref keel-kit:src/lib.rs::rigging.Line
    }
}
