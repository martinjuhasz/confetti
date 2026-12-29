// rust-embed braucht den Ordner beim Kompilieren; ohne gebautes Frontend bleibt er leer.
fn main() {
    std::fs::create_dir_all("frontend/build").expect("frontend/build anlegen");
    println!("cargo:rerun-if-changed=frontend/build");
    println!("cargo:rerun-if-changed=migrations");
}
