// Builds the grammars that are not on crates.io.
fn main() {
    let src = std::path::Path::new("grammars/powerscript/src");
    let mut c = cc::Build::new();
    c.std("c11").include(src).warnings(false);
    for file in ["parser.c", "scanner.c"] {
        c.file(src.join(file));
        println!("cargo:rerun-if-changed={}", src.join(file).display());
    }
    c.compile("tree-sitter-powerscript");
}
