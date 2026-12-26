//! The invented repositories of `tests/worlds/harbor`, kept inside the program, so that a
//! computer that has only the program can try it: `codemozo demo`.

use anyhow::{Context, Result, bail};
use std::path::Path;

// `FILES`: the path of each file from the folder of the repositories, and its bytes. `build.rs`
// writes the list.
include!(concat!(env!("OUT_DIR"), "/demo.rs"));

/// The file that says that `codemozo demo` wrote a folder
const MARK: &str = ".codemozo-demo";

/// How many repositories the demo has
pub fn repositories() -> usize {
    let mut names: Vec<&str> = FILES.iter().filter_map(|(path, _)| path.split('/').next()).collect();
    names.sort();
    names.dedup();
    names.len()
}

/// Writes the invented repositories into the folder. A folder that holds something else is left
/// as it is.
pub fn write(folder: &Path) -> Result<()> {
    if FILES.is_empty() {
        bail!("this program was built without the invented repositories");
    }
    let holds_something = std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some());
    if holds_something && !folder.join(MARK).is_file() {
        bail!("{} is not empty, and `codemozo demo` did not write it. Name another folder, as `codemozo demo my-demo`", folder.display());
    }
    for (path, bytes) in FILES {
        let file = folder.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("cannot make {}", parent.display()))?;
        }
        std::fs::write(&file, bytes).with_context(|| format!("cannot write {}", file.display()))?;
    }
    std::fs::write(folder.join(MARK), "`codemozo demo` wrote this folder. It is safe to delete.\n")?;
    Ok(())
}
