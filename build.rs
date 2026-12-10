// Embeds assets/leaf.ico as the .exe icon (Explorer, taskbar pin, Alt+Tab).
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/leaf.ico");
    println!("cargo:rerun-if-changed=assets/leaf.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("leaf_res.o");
    let ok = Command::new("windres")
        .args(["assets/leaf.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=windres not found - exe icon not embedded");
    }
}
