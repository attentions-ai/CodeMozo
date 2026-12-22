/// What a rope can be tied into.
pub trait Knot {
    fn tie(&self) -> String;

    fn retie(&self) -> String {
        self.tie()  // => call ::Knot.tie
    }
}

impl Knot for str {  // => inherits ::Knot
    fn tie(&self) -> String {  // => overrides ::Knot.tie
        format!("[{self}]")
    }
}

impl Knot for crate::Hull {  // => inherits ::Knot
    fn tie(&self) -> String {  // => overrides ::Knot.tie
        self.name.clone()  // => field src/hull.rs::Hull.name
    }
}

// Tests in a file of their own, as Rust also keeps them.
#[cfg(test)]
mod tests;  // => import src/knot/tests.rs
