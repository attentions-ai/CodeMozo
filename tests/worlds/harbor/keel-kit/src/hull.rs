/// A hull and how deep it sits.
#[derive(Debug, Default, Clone)]
pub struct Hull {
    pub depth: u32,
    pub name: String,
}

impl Hull {
    pub fn new(depth: u32) -> Hull {  // => ref ::Hull
        Hull { depth, name: String::new() }  // => call ::Hull; field ::Hull.depth; field ::Hull.name
    }

    pub fn seal(&self) -> bool {
        self.depth > 0  // => field ::Hull.depth
    }

    /// A hull that floats, or why not.
    pub fn launch(depth: u32) -> Result<Hull, String> {  // => ref ::Hull
        let hull = Hull::new(depth);  // => call ::Hull.new
        match hull.seal() {  // => call ::Hull.seal
            true => Ok(hull),
            false => Err(hull.name),  // => field ::Hull.name
        }
    }
}

/// A module and a function of one name: `keel_kit::hull` is both.
pub fn hull(depth: u32) -> Hull {  // => ref ::Hull
    Hull::new(depth)  // => call ::Hull.new
}

// Tests inside the file of the code, as Rust keeps them.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hull_with_depth_floats() {
        let hull = Hull::launch(3);  // => call ::Hull.launch
        assert!(hull.is_ok());
    }
}
