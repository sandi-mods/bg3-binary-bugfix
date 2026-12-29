//! Finds code in the game by byte pattern.
//!
//! The game has two exes, built separately, and addresses differ between them and between game
//! versions. A pattern leaves out the bytes that move.

/// One byte of a pattern: an exact match, or a wildcard.
#[derive(Clone, Copy)]
pub enum B {
    X(u8),
    Any,
}

/// Parses an IDA-style pattern such as `"48 8B ?? E8 ?? ?? ?? ??"` into `out`, and returns its length.
pub fn parse(src: &str, out: &mut [B]) -> Option<usize> {
    let mut n = 0;
    for tok in src.split_ascii_whitespace() {
        if n >= out.len() {
            return None;
        }
        out[n] = if tok == "??" || tok == "?" {
            B::Any
        } else {
            B::X(u8::from_str_radix(tok, 16).ok()?)
        };
        n += 1;
    }
    if n == 0 {
        None
    } else {
        Some(n)
    }
}

/// The offsets of every match, for code that occurs more than once.
#[cfg(test)]
pub fn offsets(hay: &[u8], site: &str) -> Vec<usize> {
    let mut parsed = [B::Any; 64];
    let Some(length) = parse(site, &mut parsed) else { return Vec::new() };
    matches(hay, &parsed[..length]).collect()
}

/// The number of matches in `hay`, counted no further than two, and the offset of the first.
///
/// Use the offset only when the count is 1: a second match means it may be the wrong code.
pub fn find_all(hay: &[u8], pat: &[B]) -> (usize, Option<usize>) {
    let mut matches = matches(hay, pat);
    let first = matches.next();
    let count = first.iter().count() + matches.next().iter().count();
    (count, first)
}

/// The most common bytes in the game's code, which are poor ones to search for.
const COMMON_BYTES: [u8; 19] = [
    0x00, 0x01, 0x05, 0x0F, 0x20, 0x24, 0x40, 0x44, 0x48, 0x4C, 0x83, 0x85, 0x89, 0x8B, 0x8D, 0xC3, 0xCC, 0xE8, 0xFF,
];

/// The offsets that match, in order. A pattern of only wildcards has none.
///
/// Fast, because the game waits for us as it starts. It looks for two uncommon bytes of the pattern, a
/// block at a time, and compares the rest only where both are.
fn matches<'a>(hay: &'a [u8], pat: &'a [B]) -> impl Iterator<Item = usize> + 'a {
    const BLOCK: usize = 64;
    let mut exact: Vec<(usize, u8)> = Vec::new();
    exact.extend(pat.iter().enumerate().filter_map(|(i, b)| if let B::X(value) = b { Some((i, *value)) } else { None }));
    exact.sort_by_key(|(_, value)| COMMON_BYTES.contains(value));
    let starts = if exact.is_empty() { 0 } else { (hay.len() + 1).saturating_sub(pat.len()) };
    let (first, first_byte) = exact.first().copied().unwrap_or_default();
    let (second, second_byte) = exact.get(1).copied().unwrap_or((first, first_byte));

    let bytes_at = |position: usize| hay.get(position..position + starts).unwrap_or_default();
    let has_both = move |(one, other): (&u8, &u8)| (*one == first_byte) & (*other == second_byte);
    let blocks = bytes_at(first).chunks(BLOCK).zip(bytes_at(second).chunks(BLOCK));
    blocks
        .enumerate()
        // No early exit, so that it compiles to vector instructions.
        .filter(move |(_, (ones, others))| ones.iter().zip(*others).fold(false, |found, pair| found | has_both(pair)))
        .flat_map(move |(index, (ones, others))| {
            let here = ones.iter().zip(others).enumerate().filter(move |(_, pair)| has_both(*pair));
            here.map(move |(offset, _)| index * BLOCK + offset)
        })
        .filter(move |&start| {
            hay[start..].iter().zip(pat).all(|(byte, b)| if let B::X(value) = b { byte == value } else { true })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_is_found_wherever_it_starts() {
        for site in ["48 8B ?? E8", "?? 48 8B", "48 8B C7 ??", "C7"] {
            let length = site.split_whitespace().count();
            for start in 0..=200 - length {
                let mut hay = [0x90; 200];
                for (offset, byte) in site.split_whitespace().enumerate() {
                    hay[start + offset] = u8::from_str_radix(byte, 16).unwrap_or(0xAA);
                }
                assert_eq!(offsets(&hay, site), [start], "{site}");
            }
        }
    }

    #[test]
    fn several_matches_are_found_in_order() {
        assert_eq!(offsets(&[0xC7; 130], "C7 C7 C7"), Vec::from_iter(0..128));
        let two = [B::X(0xC7); 2];
        assert_eq!(find_all(&[0xC7; 130], &two), (2, Some(0)));
        assert_eq!(find_all(&[0xC7; 2], &two), (1, Some(0)));
    }

    #[test]
    fn nothing_matches_what_cannot() {
        assert_eq!(find_all(&[0xC7; 1], &[B::X(0xC7); 2]), (0, None), "too short");
        assert_eq!(find_all(&[], &[B::Any, B::X(0xC7)]), (0, None), "empty");
        assert_eq!(find_all(&[0xC7; 9], &[B::Any; 2]), (0, None), "only wildcards");
        assert_eq!(find_all(&[0xC7, 0x48, 0x90], &[B::X(0xC7), B::X(0x48), B::X(0x8B)]), (0, None));
    }
}
