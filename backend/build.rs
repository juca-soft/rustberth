// Garante que `frontend/dist` exista para o rust-embed compilar mesmo
// antes do primeiro `npm run build` do painel.
use std::path::Path;

fn main() {
    let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frontend/dist");
    if !dist.join("index.html").exists() {
        std::fs::create_dir_all(&dist).expect("criar frontend/dist");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><meta charset=utf-8><title>RustBerth</title>\
             <p>Painel ainda não compilado. Rode <code>npm run build</code> em <code>frontend/</code>.</p>",
        )
        .expect("escrever placeholder");
    }
    println!("cargo:rerun-if-changed=../frontend/dist");
    println!("cargo:rerun-if-changed=migrations");
}
