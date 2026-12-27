use std::fs;
use std::path::Path;

/// Describes WinGet to the program and must lie beside it. A copy, so that there is one original.
const DESCRIPTION: &str = "Microsoft.Management.Deployment.winmd";

fn main() {
    let original = Path::new("../windows/winget").join(DESCRIPTION);
    println!("cargo::rerun-if-changed={}", original.display());
    let is_same = fs::read(&original).ok() == fs::read(DESCRIPTION).ok();
    if !is_same && let Err(error) = fs::copy(&original, DESCRIPTION) {
        println!("cargo::error=copying {DESCRIPTION}: {error}");
    }
    tauri_build::build();
}
