// Builds the grammars that are not on crates.io, or not in the version CodeMozo needs.
fn main() {
    grammar("powerscript", &["parser.c", "scanner.c"]);
    grammar("groovy", &["parser.c"]);
    source();
}

/// Gives the program a number that changes whenever its code, a grammar or a dependency changes.
/// What `index` keeps of each file is only used again by a program with the same number, because
/// any of these can change what a reader says about the same text.
fn source() {
    fn files(folder: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() { files(&path, out) } else { out.push(path) }
        }
    }
    let mut all = vec![std::path::PathBuf::from("Cargo.lock"), std::path::PathBuf::from("build.rs")];
    for folder in ["src", "grammars"] {
        files(std::path::Path::new(folder), &mut all);
        println!("cargo:rerun-if-changed={folder}");
    }
    println!("cargo:rerun-if-changed=Cargo.lock");
    all.sort();
    // FNV-1a, which gives the same number on every computer
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut add = |bytes: &[u8]| {
        for byte in bytes {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
    };
    for path in &all {
        add(path.to_string_lossy().replace('\\', "/").as_bytes());
        add(&std::fs::read(path).unwrap_or_default());
    }
    println!("cargo:rustc-env=CODEMOZO_BUILD={hash:016x}");
}

fn grammar(name: &str, files: &[&str]) {
    let src = std::path::Path::new("grammars").join(name).join("src");
    let mut c = cc::Build::new();
    c.std("c11").include(&src).warnings(false);
    for file in files {
        c.file(src.join(file));
        println!("cargo:rerun-if-changed={}", src.join(file).display());
    }
    c.compile(&format!("tree-sitter-{name}"));
}
