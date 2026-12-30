//! Adds the manifest and the version details to the exe. The manifest asks Windows for its current
//! style of buttons and sharp text.

#[path = "../version_resource.rs"]
mod version_resource;

use version_resource::FileKind;

fn main() {
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=reporter.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{folder}\\reporter.manifest");

    let version = version_resource::write(
        "BinaryBugfixReporter.exe",
        "Binary Bugfix crash reporter",
        FileKind::Application,
    );
    println!("cargo:rustc-link-arg-bins={}", version.display());
}
