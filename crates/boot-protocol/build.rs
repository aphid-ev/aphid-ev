/// Lets the `memory.x` of every application include `image_header.x`.
fn main() {
    println!(
        "cargo:rustc-link-search={}/link",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")
    );
    println!("cargo:rerun-if-changed=link/image_header.x");
}
