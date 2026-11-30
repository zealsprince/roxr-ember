//! The zip archive a `.roxr` is, written with the rules rox's own packer
//! keeps (`rox_package::pack` in rox): entries sorted by the bytes of their
//! names, each deflated, stamped 1980-01-01 00:00, carrying its Unix mode,
//! and no directory entries. Names rox would refuse are refused here first.
//!
//! The mode is the caller's, not the file's on disk: a build downloaded from
//! another CI job has lost its executable bit, and a checkout's umask would
//! otherwise change the bytes.
//!
//! The reader is only for checking archives this tool wrote, or one made
//! by hand to test that check. It takes stored and deflated entries and no
//! zip64.

use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Forward slashes, relative.
    pub name: String,
    pub data: Vec<u8>,
    /// The permission bits, `0o755` or `0o644`.
    pub mode: u32,
}

// 1980-01-01 00:00:00 in DOS form, the time rox stamps on every entry.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (1 << 5) | 1;

// Made by Unix (3), so a reader takes the high half of the external
// attributes as the file's mode.
const MADE_BY: u16 = (3 << 8) | 20;
const NEEDED: u16 = 20;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const UTF8_NAME: u16 = 1 << 11;
const REGULAR: u32 = 0o100000;

const LOCAL: u32 = 0x04034b50;
const CENTRAL: u32 = 0x02014b50;
const END: u32 = 0x06054b50;

/// The archive's bytes. Sorts the entries and refuses any name rox would.
pub fn write(mut entries: Vec<Entry>) -> Result<Vec<u8>, String> {
    entries.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));

    let mut folded = HashSet::new();
    for entry in &entries {
        safe_name(&entry.name)?;

        // Windows and a default macOS volume fold these onto one file.
        if !folded.insert(entry.name.to_lowercase()) {
            return Err(format!(
                "{} differs from another name only by case",
                entry.name
            ));
        }
    }

    if entries.len() > usize::from(u16::MAX) {
        return Err("too many files for one archive".to_string());
    }

    let mut out = Vec::new();
    let mut central = Vec::new();

    for entry in &entries {
        let packed = miniz_oxide::deflate::compress_to_vec(&entry.data, 6);
        let crc = crc32fast::hash(&entry.data);
        let name = entry.name.as_bytes();
        let flags = if entry.name.is_ascii() { 0 } else { UTF8_NAME };

        let offset = small(out.len(), &entry.name)?;
        let size = small(entry.data.len(), &entry.name)?;
        let packed_size = small(packed.len(), &entry.name)?;
        let name_len = name.len() as u16;

        put32(&mut out, LOCAL);
        put16(&mut out, NEEDED);
        put16(&mut out, flags);
        put16(&mut out, DEFLATED);
        put16(&mut out, DOS_TIME);
        put16(&mut out, DOS_DATE);
        put32(&mut out, crc);
        put32(&mut out, packed_size);
        put32(&mut out, size);
        put16(&mut out, name_len);
        put16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&packed);

        put32(&mut central, CENTRAL);
        put16(&mut central, MADE_BY);
        put16(&mut central, NEEDED);
        put16(&mut central, flags);
        put16(&mut central, DEFLATED);
        put16(&mut central, DOS_TIME);
        put16(&mut central, DOS_DATE);
        put32(&mut central, crc);
        put32(&mut central, packed_size);
        put32(&mut central, size);
        put16(&mut central, name_len);
        // Extra field, comment, disk number and internal attributes.
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put16(&mut central, 0);
        put32(&mut central, (REGULAR | entry.mode) << 16);
        put32(&mut central, offset);
        central.extend_from_slice(name);
    }

    let central_at = small(out.len(), "the central directory")?;
    let central_len = small(central.len(), "the central directory")?;
    out.extend_from_slice(&central);

    let count = entries.len() as u16;
    put32(&mut out, END);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, count);
    put16(&mut out, count);
    put32(&mut out, central_len);
    put32(&mut out, central_at);
    put16(&mut out, 0);

    Ok(out)
}

/// Every file entry, in archive order.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let end = (0..=bytes.len().saturating_sub(22))
        .rev()
        .find(|&at| get32(bytes, at) == Some(END))
        .ok_or("not a zip archive")?;

    let count = get16(bytes, end + 10).ok_or("a cut end record")?;
    let mut at = get32(bytes, end + 16).ok_or("a cut end record")? as usize;
    let mut entries = Vec::new();

    for _ in 0..count {
        let cut = || "a cut central directory".to_string();
        if get32(bytes, at) != Some(CENTRAL) {
            return Err(cut());
        }

        let method = get16(bytes, at + 10).ok_or_else(cut)?;
        let packed_size = get32(bytes, at + 20).ok_or_else(cut)? as usize;
        let size = get32(bytes, at + 24).ok_or_else(cut)? as usize;
        let name_len = usize::from(get16(bytes, at + 28).ok_or_else(cut)?);
        let extra_len = usize::from(get16(bytes, at + 30).ok_or_else(cut)?);
        let comment_len = usize::from(get16(bytes, at + 32).ok_or_else(cut)?);
        let attributes = get32(bytes, at + 38).ok_or_else(cut)?;
        let local = get32(bytes, at + 42).ok_or_else(cut)? as usize;
        let name = bytes.get(at + 46..at + 46 + name_len).ok_or_else(cut)?;
        let name = std::str::from_utf8(name)
            .map_err(|_| "a name that isn't UTF-8".to_string())?
            .to_string();
        at += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') {
            continue;
        }

        let data = data_of(bytes, local, method, packed_size, size, &name)?;
        entries.push(Entry {
            mode: (attributes >> 16) & 0o7777,
            name,
            data,
        });
    }

    Ok(entries)
}

fn data_of(
    bytes: &[u8],
    local: usize,
    method: u16,
    packed_size: usize,
    size: usize,
    name: &str,
) -> Result<Vec<u8>, String> {
    let cut = || format!("{name}: a cut local header");
    if get32(bytes, local) != Some(LOCAL) {
        return Err(cut());
    }

    // The local header's own lengths, which can differ from the central
    // directory's extra field.
    let name_len = usize::from(get16(bytes, local + 26).ok_or_else(cut)?);
    let extra_len = usize::from(get16(bytes, local + 28).ok_or_else(cut)?);
    let start = local + 30 + name_len + extra_len;
    let packed = bytes.get(start..start + packed_size).ok_or_else(cut)?;

    let data = match method {
        STORED => packed.to_vec(),
        DEFLATED => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, size)
            .map_err(|e| format!("{name}: {e:?}"))?,
        other => return Err(format!("{name}: compression method {other}")),
    };
    if data.len() != size {
        return Err(format!(
            "{name}: {} bytes where {size} were stated",
            data.len()
        ));
    }

    Ok(data)
}

/// rox's `safe_name` in `rox_package`: the same rules on every platform.
pub fn safe_name(raw: &str) -> Result<(), String> {
    if raw.is_empty() {
        return Err("an empty name".to_string());
    }
    if raw.chars().any(misleads) {
        return Err(format!(
            "{raw:?} holds a control, direction or zero-width character"
        ));
    }
    if raw.contains('\\') {
        return Err(format!("{raw} holds a backslash"));
    }
    if raw.starts_with('/') {
        return Err(format!("{raw} is an absolute path"));
    }
    if raw.contains(':') {
        return Err(format!("{raw} holds a colon"));
    }

    for part in raw.split('/') {
        match part {
            "" => return Err(format!("{raw} holds an empty component")),
            "." | ".." => return Err(format!("{raw} holds a {part} component")),
            _ => {}
        }

        if reserved(part) {
            return Err(format!("{raw} holds {part}, a name Windows reserves"));
        }
    }

    Ok(())
}

/// A control, a bidi mark, a line or paragraph separator, or a zero-width
/// character: the set rox's `text::misleads` refuses in a name.
fn misleads(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{200B}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

fn reserved(part: &str) -> bool {
    if part.ends_with('.') || part.ends_with(' ') {
        return true;
    }

    let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }

    match upper.as_bytes() {
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => (b'1'..=b'9').contains(digit),
        _ => false,
    }
}

fn small(n: usize, what: &str) -> Result<u32, String> {
    u32::try_from(n).map_err(|_| format!("{what}: too large for an archive without zip64"))
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn get16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn get32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, data: &[u8], mode: u32) -> Entry {
        Entry {
            name: name.to_string(),
            data: data.to_vec(),
            mode,
        }
    }

    #[test]
    fn an_archive_reads_back_sorted_with_its_modes() {
        let written = write(vec![
            entry("renderer.json", b"{}", 0o644),
            entry(
                "bin/linux-x86_64/roxr-ember",
                &[0x7f, b'E', b'L', b'F'],
                0o755,
            ),
            entry("previews/a.webp", &[0u8; 4096], 0o644),
        ])
        .unwrap();

        let read = read(&written).unwrap();
        let names: Vec<&str> = read.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "bin/linux-x86_64/roxr-ember",
                "previews/a.webp",
                "renderer.json"
            ]
        );
        assert_eq!(read[0].mode, 0o755);
        assert_eq!(read[0].data, [0x7f, b'E', b'L', b'F']);
        assert_eq!(read[1].data, [0u8; 4096]);
        assert_eq!(read[2].mode, 0o644);
    }

    #[test]
    fn the_order_given_changes_nothing() {
        let a = entry("a.txt", b"alpha", 0o644);
        let b = entry("b/b.txt", b"beta", 0o644);

        assert_eq!(
            write(vec![a.clone(), b.clone()]).unwrap(),
            write(vec![b, a]).unwrap()
        );
    }

    #[test]
    fn a_name_rox_would_refuse_is_refused() {
        for name in [
            "../evil",
            "a/./b",
            "/etc/passwd",
            "bin\\a",
            "C:a",
            "bin/CON",
            "lpt1.txt",
            "dot.",
            "a\u{202e}b",
            "a//b",
        ] {
            assert!(write(vec![entry(name, b"x", 0o644)]).is_err(), "{name}");
        }

        for name in [
            "console.txt",
            "com0.txt",
            "lpt10",
            "bin/linux-x86_64/roxr-ember",
        ] {
            assert!(write(vec![entry(name, b"x", 0o644)]).is_ok(), "{name}");
        }
    }

    #[test]
    fn two_names_differing_by_case_are_refused() {
        let err = write(vec![
            entry("a.webp", b"1", 0o644),
            entry("A.webp", b"2", 0o644),
        ])
        .unwrap_err();
        assert!(err.contains("only by case"), "{err}");
    }
}
