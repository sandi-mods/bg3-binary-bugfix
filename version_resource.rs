//! Writes the Windows version resource that the build scripts of the DLL and the reporter link in.
//! Format: <https://learn.microsoft.com/windows/win32/menurc/vs-versioninfo>

use std::path::{Path, PathBuf};

#[allow(dead_code)] // each build script uses one of the two
pub enum FileKind {
    Application = 1,
    Dll = 2,
}

const VERSION_TYPE: u16 = 16;
const US_ENGLISH: u16 = 0x0409;
const UNICODE_CODE_PAGE: u16 = 1200;
const BINARY: u16 = 0;
const TEXT: u16 = 1;

/// Writes the resource for one file into Cargo's output folder, and returns its path.
/// The version is that of the DLL, which the reporter is released under.
pub fn write(file_name: &str, description: &str, kind: FileKind) -> PathBuf {
    let package = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo = package.parent().unwrap();
    let version = dll_version(&repo.join("dll/Cargo.toml"));
    let copyright = copyright_line(&repo.join("LICENSE"));
    println!("cargo:rerun-if-changed={}", repo.join("version_resource.rs").display());

    let strings = [
        ("FileDescription", description),
        ("FileVersion", &version),
        ("InternalName", file_name),
        ("LegalCopyright", &copyright),
        ("OriginalFilename", file_name),
        ("ProductName", "Binary Bugfix"),
        ("ProductVersion", &version),
    ];
    let output = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("version.res");
    std::fs::write(&output, resource_file(&version_info(&version, kind, &strings))).unwrap();
    output
}

fn read_and_watch(path: &Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn dll_version(cargo_toml: &Path) -> String {
    let contents = read_and_watch(cargo_toml);
    let version = contents.lines().find_map(|line| line.strip_prefix("version = "));
    version.expect("no version in dll/Cargo.toml").trim_matches('"').to_string()
}

fn copyright_line(license: &Path) -> String {
    let contents = read_and_watch(license);
    let line = contents.lines().find(|line| line.starts_with("Copyright"));
    line.expect("no copyright line in LICENSE").to_string()
}

fn version_info(version: &str, kind: FileKind, strings: &[(&str, &str)]) -> Vec<u8> {
    let entries: Vec<_> = strings
        .iter()
        .map(|(key, value)| {
            let value = utf16(value);
            // The length of a text value is counted in characters, not bytes.
            block(key, value.len() / 2, TEXT, &value, &[])
        })
        .collect();
    let language_and_code_page = format!("{US_ENGLISH:04X}{UNICODE_CODE_PAGE:04X}");
    let table = block(&language_and_code_page, 0, TEXT, &[], &entries);
    let string_info = block("StringFileInfo", 0, TEXT, &[], &[table]);

    let translation = words(&[US_ENGLISH, UNICODE_CODE_PAGE]);
    let translation = block("Translation", translation.len(), BINARY, &translation, &[]);
    let var_info = block("VarFileInfo", 0, TEXT, &[], &[translation]);

    let fixed = fixed_info(version, kind);
    block("VS_VERSION_INFO", fixed.len(), BINARY, &fixed, &[string_info, var_info])
}

/// The numeric form of the version, which installers and Windows compare.
fn fixed_info(version: &str, kind: FileKind) -> Vec<u8> {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().expect("version is not x.y.z"));
    let mut next = || parts.next().expect("version is not x.y.z");
    let (major, minor, patch) = (next(), next(), next());
    let high = major << 16 | minor;
    let low = patch << 16;
    let fields: [u32; 13] = [
        0xFEEF_04BD, // signature
        0x0001_0000, // structure version
        high,        // file version
        low,
        high, // product version
        low,
        0x3F,        // which flags are meaningful
        0,           // flags
        0x0004_0004, // 32-bit and 64-bit Windows
        kind as u32,
        0, // subtype
        0, // date
        0,
    ];
    fields.iter().flat_map(|field| field.to_le_bytes()).collect()
}

/// One node of the tree: total length, value length, type, key, value, then child nodes.
fn block(key: &str, value_length: usize, value_type: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = words(&[0, value_length as u16, value_type]);
    bytes.extend(utf16(key));
    align(&mut bytes);
    bytes.extend_from_slice(value);
    for child in children {
        align(&mut bytes);
        bytes.extend_from_slice(child);
    }
    let length = bytes.len() as u16;
    bytes[..2].copy_from_slice(&length.to_le_bytes());
    bytes
}

/// A compiled resource file, as the linker accepts it: an empty entry, then the version entry.
fn resource_file(version_info: &[u8]) -> Vec<u8> {
    let mut bytes = resource_entry(0, 0, 0, &[]);
    bytes.extend(resource_entry(VERSION_TYPE, 1, US_ENGLISH, version_info));
    bytes
}

fn resource_entry(resource_type: u16, name: u16, language: u16, data: &[u8]) -> Vec<u8> {
    const HEADER_SIZE: u32 = 32;
    const MOVEABLE_AND_PURE: u16 = 0x30;
    let memory_flags = if data.is_empty() { 0 } else { MOVEABLE_AND_PURE };
    let mut bytes = Vec::new();
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(HEADER_SIZE.to_le_bytes());
    // 0xFFFF marks a type or name given as a number.
    bytes.extend(words(&[0xFFFF, resource_type, 0xFFFF, name]));
    bytes.extend(0u32.to_le_bytes()); // data version
    bytes.extend(words(&[memory_flags, language]));
    bytes.extend([0; 8]); // version and characteristics
    bytes.extend_from_slice(data);
    align(&mut bytes);
    bytes
}

fn words(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

/// UTF-16 with its terminating zero.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn align(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}
