use std::fmt::Write;

fn main() {
    // The version shown in the file's properties. Release builds are numbered by GitHub.
    println!("cargo:rerun-if-env-changed=KYYBOARD_VERSION");
    let version = std::env::var("KYYBOARD_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    let mut header = String::new();
    let _ = writeln!(header, "#define VERSION_NUMBERS {},0", version.replace('.', ","));
    let _ = writeln!(header, "#define VERSION_TEXT \"{version}\"");
    std::fs::write(format!("{out}/version.h"), header).expect("write version.h");

    // Windows' own DLLs are only taken from System32, never from the folder the program is in.
    // That is often Downloads, where anything could have been put next to it.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    println!("cargo:rerun-if-changed=assets/kyyboard.rc");
    println!("cargo:rerun-if-changed=assets/kyyboard.manifest");
    println!("cargo:rerun-if-changed=assets/kyyboard.ico");
    println!("cargo:rerun-if-changed=assets/kyyboard-off.ico");
    embed_resource::compile("assets/kyyboard.rc", embed_resource::ParamsIncludeDirs([out]))
        .manifest_required()
        .expect("failed to compile Windows resources");
}
