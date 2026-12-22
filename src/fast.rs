//! Hash maps and sets for the linker, which looks names up millions of times. Their hash is quick,
//! and the same in every run, so the order of what they hold never changes between two runs.

pub type HashMap<K, V> = std::collections::HashMap<K, V, rustc_hash::FxBuildHasher>;
pub type HashSet<K> = std::collections::HashSet<K, rustc_hash::FxBuildHasher>;
