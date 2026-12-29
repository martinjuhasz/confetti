// rust-embed needs the directory at compile time; without a built frontend it stays empty.
fn main() {
    std::fs::create_dir_all("frontend/build").expect("create frontend/build");
    println!("cargo:rerun-if-changed=frontend/build");
    println!("cargo:rerun-if-changed=migrations");
}
