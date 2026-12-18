// Builds the grammars that are not on crates.io, or not in the version CodeZen needs.
fn main() {
    grammar("powerscript", &["parser.c", "scanner.c"]);
    grammar("groovy", &["parser.c"]);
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
