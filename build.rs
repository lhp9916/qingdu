//! Build helpers for 清读 QingDu:
//! 1. compile the bundled extra syntaxes (TypeScript/TSX, TOML, Dockerfile, ...)
//!    together with syntect's defaults into OUT_DIR/syntaxes.dump;
//! 2. embed the application icon + version resource into the exe on Windows.

use std::path::Path;

fn main() {
    build_syntax_dump();
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/qingdu.rc");
        println!("cargo:rerun-if-changed=assets/qingdu.ico");
        let _ = embed_resource::compile("assets/qingdu.rc", embed_resource::NONE);
    }
}

/// Base syntaxes from syntect + extra `.sublime-syntax` files in `assets/syntaxes`,
/// serialized once at build time and embedded into qingdu.exe. Files that fail to
/// parse (e.g. regex features the fancy-regex engine lacks) are skipped with a warning.
fn build_syntax_dump() {
    use syntect::parsing::{SyntaxDefinition, SyntaxSet};
    println!("cargo:rerun-if-changed=assets/syntaxes");
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    let dest = Path::new(&out_dir).join("syntaxes.dump");
    let mut builder = SyntaxSet::load_defaults_newlines().into_builder();
    let dir = Path::new("assets/syntaxes");
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        if path.extension().and_then(|e| e.to_str()) != Some("sublime-syntax") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                println!("cargo:warning=cannot read {name}: {e}");
                continue;
            }
        };
        match SyntaxDefinition::load_from_str(&text, true, None) {
            Ok(sd) => builder.add(sd),
            Err(e) => println!("cargo:warning=skipping syntax {name}: {e}"),
        }
    }
    let set = builder.build();
    let dump = syntect::dumps::dump_binary(&set);
    std::fs::write(&dest, dump).expect("write syntaxes.dump");
}
