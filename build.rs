fn main() {
    println!("cargo:rerun-if-changed=assets/kyyboard.rc");
    println!("cargo:rerun-if-changed=assets/kyyboard.manifest");
    println!("cargo:rerun-if-changed=assets/kyyboard.ico");
    println!("cargo:rerun-if-changed=assets/kyyboard-off.ico");
    embed_resource::compile("assets/kyyboard.rc", embed_resource::NONE).manifest_required().expect("failed to compile Windows resources");
}
