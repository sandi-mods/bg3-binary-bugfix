//! Adds the version details to the DLL.

#[path = "../version_resource.rs"]
mod version_resource;

use version_resource::FileKind;

fn main() {
    let version = version_resource::write("BinaryBugfix.dll", "Binary Bugfix engine fixes", FileKind::Dll);
    println!("cargo:rustc-link-arg-cdylib={}", version.display());
}
