//! Embeds the Windows manifest: no administrator rights, sharp drawing on scaled displays.

fn main() {
    println!("cargo::rerun-if-changed=tabnest.manifest");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bins=/MANIFESTINPUT:{folder}/tabnest.manifest");
    }
}
