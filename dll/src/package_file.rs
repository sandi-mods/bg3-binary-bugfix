//! Reads the names and sizes of the files in a `.pak`, from the file itself. This runs after a crash, so a damaged one
//! must give nothing, and never panic.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SIGNATURE: &[u8] = b"LSPK";
/// The only one that the current game writes.
const VERSION: u32 = 18;
const ENTRY_SIZE: usize = 272;
/// The name is at the start of the entry, and filled up with zeros.
const NAME_SIZE: usize = 256;
/// Where the size of the file in the package is.
const STORED_SIZE: usize = 264;
/// Where the size without compression is. It is 0 for a file that is not compressed.
const FULL_SIZE: usize = 268;
const MOST_FILES: usize = 1_000_000;

pub struct PackedFile {
    pub name: String,
    /// Without compression.
    pub size: u32,
}

pub fn files(path: &Path) -> Option<Vec<PackedFile>> {
    let mut file = File::open(path).ok()?;
    let header = read(&mut file, 16)?;
    if !header.starts_with(SIGNATURE) || number(&header, 4)? != VERSION {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from_le_bytes(header[8..].try_into().ok()?))).ok()?;
    let sizes = read(&mut file, 8)?;
    let file_count = usize::try_from(number(&sizes, 0)?).ok().filter(|&count| count <= MOST_FILES)?;
    let compressed = read(&mut file, number(&sizes, 4)?.into())?;
    let entries = decompress(&compressed, file_count * ENTRY_SIZE)?;
    entries.chunks_exact(ENTRY_SIZE).map(packed_file).collect()
}

fn packed_file(entry: &[u8]) -> Option<PackedFile> {
    let size = match number(entry, FULL_SIZE)? {
        0 => number(entry, STORED_SIZE)?,
        full_size => full_size,
    };
    Some(PackedFile { name: name(entry), size })
}

fn read(file: &mut File, length: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == length).then_some(bytes)
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn name(entry: &[u8]) -> String {
    let name = entry[..NAME_SIZE].split(|&byte| byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(name).into_owned()
}

/// Decodes an LZ4 block: runs of new bytes, each followed by a copy of earlier output.
fn decompress(mut input: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    while let Some(lengths) = take_byte(&mut input) {
        let new_bytes = take_length(&mut input, lengths >> 4)?;
        output.extend(input.get(..new_bytes)?);
        input = &input[new_bytes..];
        if input.is_empty() {
            break; // the last run has no copy
        }
        let distance = usize::from(take_byte(&mut input)?) | usize::from(take_byte(&mut input)?) << 8;
        let copied = take_length(&mut input, lengths & 15)? + 4;
        let start = output.len().checked_sub(distance).filter(|_| distance > 0)?;
        if output.len() + copied > size {
            return None;
        }
        // One at a time, because a copy can include bytes that it has just written.
        for position in start..start + copied {
            output.push(output[position]);
        }
    }
    (output.len() == size).then_some(output)
}

fn take_byte(input: &mut &[u8]) -> Option<u8> {
    let (&first, rest) = input.split_first()?;
    *input = rest;
    Some(first)
}

/// 15 means that more bytes follow, up to and including the first that is not 255.
fn take_length(input: &mut &[u8], start: u8) -> Option<usize> {
    let mut length = usize::from(start);
    if start == 15 {
        loop {
            let more = take_byte(input)?;
            length += usize::from(more);
            if more != 255 {
                break;
            }
        }
    }
    Some(length)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn package_with(names: &[&str]) -> Vec<u8> {
        package_with_sizes(&names.iter().map(|&name| (name, 0, 0)).collect::<Vec<_>>())
    }

    /// A package with only a list of files, stored as one run of new bytes. The sizes are the stored and the full one.
    pub fn package_with_sizes(files: &[(&str, u32, u32)]) -> Vec<u8> {
        let mut entries = vec![0; files.len() * ENTRY_SIZE];
        for (entry, (name, stored, full)) in entries.chunks_exact_mut(ENTRY_SIZE).zip(files) {
            entry[..name.len()].copy_from_slice(name.as_bytes());
            entry[STORED_SIZE..FULL_SIZE].copy_from_slice(&stored.to_le_bytes());
            entry[FULL_SIZE..].copy_from_slice(&full.to_le_bytes());
        }
        let mut compressed = vec![0xF0];
        compressed.extend(std::iter::repeat_n(255, (entries.len() - 15) / 255));
        compressed.push(((entries.len() - 15) % 255) as u8);
        compressed.extend(&entries);

        let mut package = SIGNATURE.to_vec();
        package.extend(VERSION.to_le_bytes());
        package.extend(16u64.to_le_bytes());
        package.extend((files.len() as u32).to_le_bytes());
        package.extend((compressed.len() as u32).to_le_bytes());
        package.extend(compressed);
        package
    }

    fn files_in(package: &[u8], file: &str) -> Option<Vec<(String, u32)>> {
        let path = std::env::temp_dir().join(format!("binary-bugfix-{}-{file}.pak", std::process::id()));
        std::fs::write(&path, package).unwrap();
        let files = files(&path);
        std::fs::remove_file(path).unwrap();
        files.map(|files| files.into_iter().map(|file| (file.name, file.size)).collect())
    }

    #[test]
    fn the_names_and_sizes_of_the_files_are_read() {
        let package = package_with_sizes(&[("Mods/A/meta.lsx", 40, 90), ("Public/Shared/stored_as_is.lsx", 70, 0)]);
        let expected = [("Mods/A/meta.lsx".to_owned(), 90), ("Public/Shared/stored_as_is.lsx".to_owned(), 70)];
        assert_eq!(files_in(&package, "names").unwrap(), expected);
    }

    #[test]
    #[ignore = "needs the installed game; run with BG3_EXE set"]
    fn a_package_of_the_game_can_be_read() {
        let exe = std::path::PathBuf::from(std::env::var_os("BG3_EXE").expect("BG3_EXE"));
        let files = files(&exe.with_file_name("..").join("Data/Shared.pak")).unwrap();
        assert!(files.iter().any(|file| file.name == "Mods/Shared/meta.lsx" && file.size > 0));
    }

    #[test]
    fn a_copy_can_repeat_what_it_writes() {
        let ab_then_eight_more_then_c = [0x24, b'a', b'b', 2, 0, 0x10, b'c'];
        assert_eq!(decompress(&ab_then_eight_more_then_c, 11).unwrap(), b"ababababab".iter().chain(b"c").copied().collect::<Vec<_>>());
    }

    #[test]
    fn a_damaged_package_gives_nothing() {
        let package = package_with(&["Mods/A/meta.lsx", "Public/Shared/x.lsx"]);
        for length in (0..30).chain([200, package.len() - 1]) {
            assert!(files_in(&package[..length], "cut").is_none(), "{length}");
        }
        for (block, size) in [(&[0x14, b'a', 2, 0][..], 9), (&[0x14, b'a', 0, 0], 9), (&[0x1F, b'a', 1, 0, 255], 9), (&[0x14, b'a', 1, 0], 5)] {
            assert!(decompress(block, size).is_none(), "{block:?}");
        }
    }
}
