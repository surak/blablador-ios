//! Text from bytes in the encodings files and programs use on Windows as well as elsewhere: UTF-8 with or without a
//! byte order mark, and UTF-16 (what PowerShell's `>` and Notepad's "Unicode" write) with or without one. Anything
//! else is read as UTF-8, with the replacement character for what isn't.

/// How a text was stored, so an edit can write it back the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8 { bom: bool },
    Utf16Le { bom: bool },
    Utf16Be { bom: bool },
}

/// The text of `bytes` and how it was stored; None when they look like a binary file (NUL bytes that aren't UTF-16).
pub fn decode(bytes: &[u8]) -> Option<(String, Encoding)> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Some((String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8 { bom: true }));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Some((utf16(rest, false), Encoding::Utf16Le { bom: true }));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Some((utf16(rest, true), Encoding::Utf16Be { bom: true }));
    }
    match unmarked_utf16(bytes) {
        Some(false) => return Some((utf16(bytes, false), Encoding::Utf16Le { bom: false })),
        Some(true) => return Some((utf16(bytes, true), Encoding::Utf16Be { bom: false })),
        None => {}
    }
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return None;
    }
    Some((String::from_utf8_lossy(bytes).into_owned(), Encoding::Utf8 { bom: false }))
}

/// Text for showing or for a model: what [decode] gives, and binary bytes as UTF-8 with replacement characters.
pub fn lossy(bytes: &[u8]) -> String {
    decode(bytes).map(|(t, _)| t).unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

/// `text` stored as `encoding`.
pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 { bom } => [if bom { &[0xEF, 0xBB, 0xBF][..] } else { &[] }, text.as_bytes()].concat(),
        Encoding::Utf16Le { bom } => {
            let mut out = if bom { vec![0xFF, 0xFE] } else { Vec::new() };
            text.encode_utf16().for_each(|u| out.extend(u.to_le_bytes()));
            out
        }
        Encoding::Utf16Be { bom } => {
            let mut out = if bom { vec![0xFE, 0xFF] } else { Vec::new() };
            text.encode_utf16().for_each(|u| out.extend(u.to_be_bytes()));
            out
        }
    }
}

fn utf16(bytes: &[u8], big: bool) -> String {
    let units = bytes.chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) });
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// UTF-16 without a mark: every NUL byte on one side of its pair, almost none on the other, and the whole decodes to
/// text (no stray control characters or broken surrogate pairs). Text in Latin script has a NUL in nearly every pair;
/// Cyrillic, Greek or CJK text has them at least in its spaces and line breaks. Some(true) for big-endian. A file with
/// no space, line break or other ASCII at all has no NUL to go by and isn't recognised.
fn unmarked_utf16(bytes: &[u8]) -> Option<bool> {
    let head = &bytes[..bytes.len().min(8000) & !1];
    if head.len() < 4 {
        return None;
    }
    let even = head.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd = head.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    let big = if odd > 0 && even * 20 <= odd {
        false
    } else if even > 0 && odd * 20 <= even {
        true
    } else {
        return None;
    };
    let units: Vec<u16> = head.chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) }).collect();
    let mut decoded = char::decode_utf16(units.iter().copied()).peekable();
    let mut text = true;
    while let Some(c) = decoded.next() {
        match c {
            Ok(c) if c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0c') => text = false,
            Ok('\u{FFFE}' | '\u{FFFF}') => text = false,
            // A pair cut by the 8000-byte limit is fine; one broken in the middle is not text.
            Err(_) if decoded.peek().is_some() => text = false,
            _ => {}
        }
        if !text {
            return None;
        }
    }
    Some(big)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(text: &str, bom: bool) -> Vec<u8> {
        encode(text, Encoding::Utf16Le { bom })
    }

    #[test]
    fn utf16_with_and_without_a_mark_is_text() {
        let text = "Grüße aus Jülich\r\nzweite Zeile\r\n";
        assert_eq!(decode(&le(text, true)), Some((text.into(), Encoding::Utf16Le { bom: true })));
        assert_eq!(decode(&le(text, false)), Some((text.into(), Encoding::Utf16Le { bom: false })));
        let big = encode(text, Encoding::Utf16Be { bom: true });
        assert_eq!(decode(&big), Some((text.into(), Encoding::Utf16Be { bom: true })));
        assert_eq!(decode(&encode(text, Encoding::Utf16Be { bom: false })).unwrap().1, Encoding::Utf16Be { bom: false });
        for other in ["Привет мир\n", "你好，世界\r\n", "Γειά σου κόσμε\n"] {
            assert_eq!(decode(&le(other, false)), Some((other.into(), Encoding::Utf16Le { bom: false })), "{other}");
        }
    }

    #[test]
    fn utf8_keeps_its_mark_and_binary_stays_binary() {
        assert_eq!(decode(b"\xEF\xBB\xBFhello"), Some(("hello".into(), Encoding::Utf8 { bom: true })));
        assert_eq!(decode("plain é".as_bytes()), Some(("plain é".into(), Encoding::Utf8 { bom: false })));
        assert_eq!(decode(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\0"), None);
        assert_eq!(decode(b""), Some((String::new(), Encoding::Utf8 { bom: false })));
    }

    #[test]
    fn a_round_trip_writes_the_same_bytes() {
        for encoding in [Encoding::Utf8 { bom: true }, Encoding::Utf16Le { bom: true }, Encoding::Utf16Le { bom: false }, Encoding::Utf16Be { bom: true }] {
            let bytes = encode("a = 1\r\nb = ü\r\n", encoding);
            let (text, found) = decode(&bytes).unwrap();
            assert_eq!(found, encoding);
            assert_eq!(encode(&text, found), bytes);
        }
    }
}
