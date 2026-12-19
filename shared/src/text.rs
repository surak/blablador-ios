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

/// The text of `bytes` and how it was stored; None when they look like a binary file (NUL bytes that aren't UTF-16,
/// or UTF-32, which isn't read).
pub fn decode(bytes: &[u8]) -> Option<(String, Encoding)> {
    if bytes.starts_with(&[0xFF, 0xFE, 0, 0]) || bytes.starts_with(&[0, 0, 0xFE, 0xFF]) {
        return None;
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if rest.iter().take(8000).any(|&b| b == 0) {
            return None;
        }
        return Some((String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8 { bom: true }));
    }
    for (mark, big) in [([0xFF, 0xFE], false), ([0xFE, 0xFF], true)] {
        if let Some(rest) = bytes.strip_prefix(&mark) {
            // A mark in front of NULs or control bytes is a binary file that happens to start that way.
            if !is_text(rest, big) {
                return None;
            }
            let encoding = if big { Encoding::Utf16Be { bom: true } } else { Encoding::Utf16Le { bom: true } };
            return Some((utf16(rest, big), encoding));
        }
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

fn units(bytes: &[u8], big: bool) -> impl Iterator<Item = u16> + '_ {
    bytes.chunks_exact(2).map(move |p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) })
}

/// A last odd byte, half a code unit, is shown as a replacement character rather than dropped.
fn utf16(bytes: &[u8], big: bool) -> String {
    let mut text: String = char::decode_utf16(units(bytes, big)).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    if bytes.len() % 2 == 1 {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

/// Whether the first 8000 bytes, read as UTF-16, are text: no NUL or other stray control character, no noncharacter and
/// no broken surrogate pair (one cut by the limit is fine).
fn is_text(bytes: &[u8], big: bool) -> bool {
    let head = &bytes[..bytes.len().min(8000) & !1];
    let mut decoded = char::decode_utf16(units(head, big)).peekable();
    while let Some(c) = decoded.next() {
        let bad = match c {
            Ok(c) => (c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0c')) || matches!(c, '\u{FFFE}' | '\u{FFFF}'),
            Err(_) => decoded.peek().is_some(),
        };
        if bad {
            return false;
        }
    }
    true
}

/// UTF-16 without a mark: NUL bytes, at least two of them, mostly on one side of their pairs, and the whole decodes
/// to text that way (see [is_text]). Text in Latin script has a NUL in nearly every pair; Cyrillic, Greek or CJK text
/// has them at least in its spaces and line breaks, and a CJK character such as U+4E00 puts one on the other side, so
/// both byte orders are tried and the one that reads as text wins, little-endian if both do. Some(true) for
/// big-endian. A file with no space, line break or other ASCII at all has too few NULs to go by and isn't recognised.
fn unmarked_utf16(bytes: &[u8]) -> Option<bool> {
    let head = &bytes[..bytes.len().min(8000) & !1];
    if head.len() < 4 {
        return None;
    }
    let even = head.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd = head.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    // Text read in the wrong order or a binary file almost always fails [is_text]: a NUL code unit or a control
    // character, so that check rather than the split of NULs decides.
    if even + odd == 0 {
        return None;
    }
    if even + odd == 1 {
        return lone_nul(bytes);
    }
    // The side with most NULs gives the likely order; the other is tried too.
    let likely = even > odd;
    match (is_text(head, false), is_text(head, true)) {
        // Both read as text: real spaces and line breaks decide, as the wrong order turns them into other letters.
        (true, true) => match spaces(head, false).cmp(&spaces(head, true)) {
            std::cmp::Ordering::Greater => Some(false),
            std::cmp::Ordering::Less => Some(true),
            std::cmp::Ordering::Equal => Some(odd > 0 && likely),
        },
        (true, false) => Some(false),
        (false, true) => Some(true),
        (false, false) => None,
    }
}

/// How many code units read in that order are ASCII whitespace.
fn spaces(bytes: &[u8], big: bool) -> usize {
    units(bytes, big).filter(|u| matches!(u, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)).count()
}

/// One NUL: a short line of Cyrillic or CJK ending in a line break. Accepted only when the NUL is the high byte of a
/// line break or space, the whole reads as text in that order, and it has letters beyond ASCII, so ASCII with a
/// stray NUL stays binary.
fn lone_nul(bytes: &[u8]) -> Option<bool> {
    if bytes.len() % 2 == 1 || bytes.len() > 8000 {
        return None;
    }
    let at = bytes.iter().position(|&b| b == 0)?;
    let big = at % 2 == 0;
    let low = if big { bytes.get(at + 1)? } else { &bytes[at - 1] };
    if !matches!(low, b'\n' | b'\r' | b' ') || !is_text(bytes, big) {
        return None;
    }
    // A letter made of two printable ASCII bytes is as likely to be ASCII read in pairs, so one at least must not be.
    let plain = |b: u8| (0x20..0x7F).contains(&b);
    units(bytes, big)
        .filter_map(|u| Some((u, char::from_u32(u as u32)?)))
        .any(|(u, c)| c.is_alphabetic() && !c.is_ascii() && !u.to_le_bytes().iter().all(|&b| plain(b)))
        .then_some(big)
}

/// Long output cut to at most `max_lines` lines and about `max_bytes` bytes, keeping a third from the start (the
/// first errors) and the rest from the end (the outcome), with a note in between saying how many lines were left
/// out. The flag says whether anything was cut.
pub fn head_and_tail(text: &str, max_lines: usize, max_bytes: usize) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max_lines && text.len() <= max_bytes {
        return (text.to_string(), false);
    }
    let take = |budget_lines: usize, budget_bytes: usize, it: &mut dyn Iterator<Item = &str>| -> usize {
        let (mut n, mut bytes) = (0, 0);
        for l in it {
            if n == budget_lines || bytes + l.len() + 1 > budget_bytes {
                break;
            }
            bytes += l.len() + 1;
            n += 1;
        }
        n
    };
    let head = take(max_lines / 3, max_bytes / 3, &mut lines.iter().copied());
    let rest = &lines[head..];
    let tail = take(max_lines - head, max_bytes.saturating_sub(lines[..head].iter().map(|l| l.len() + 1).sum()), &mut rest.iter().rev().copied());
    let gone = lines.len() - head - tail;
    let mut out: Vec<&str> = lines[..head].to_vec();
    let note = format!("[… {gone} line{} cut …]", if gone == 1 { "" } else { "s" });
    out.push(&note);
    out.extend_from_slice(&lines[lines.len() - tail..]);
    (out.join("\n"), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_output_keeps_head_and_tail() {
        let text = (1..=100).map(|n| n.to_string()).collect::<Vec<_>>().join("\n");
        let (kept, cut) = head_and_tail(&text, 9, 10_000);
        assert!(cut);
        assert_eq!(kept, "1\n2\n3\n[… 91 lines cut …]\n95\n96\n97\n98\n99\n100");
        assert_eq!(head_and_tail("a\nb", 9, 100), ("a\nb".to_string(), false));
        // The byte budget holds too.
        let wide = format!("{}\n{}", "x".repeat(50), vec!["y".repeat(50); 40].join("\n"));
        let (kept, _) = head_and_tail(&wide, 1000, 600);
        assert!(kept.len() <= 700 && kept.starts_with('x') && kept.ends_with('y'), "{kept}");
    }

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

#[cfg(test)]
mod review {
    use super::*;

    #[test]
    fn one_line_break_is_enough_but_a_stray_nul_is_not() {
        for text in ["Привет\n", "你好世界\n"] {
            assert_eq!(decode(&encode(text, Encoding::Utf16Le { bom: false })), Some((text.into(), Encoding::Utf16Le { bom: false })), "{text}");
            assert_eq!(decode(&encode(text, Encoding::Utf16Be { bom: false })), Some((text.into(), Encoding::Utf16Be { bom: false })), "{text}");
        }
        assert_eq!(decode(b"ab\0cdef\n"), None);
        assert_eq!(decode(b"abc\n\0d"), None);
    }

    #[test]
    fn the_side_with_most_nuls_wins_and_little_endian_a_tie() {
        for text in ["Hello 一\n", "一 A"] {
            assert_eq!(decode(&encode(text, Encoding::Utf16Be { bom: false })), Some((text.into(), Encoding::Utf16Be { bom: false })), "{text}");
        }
        for text in ["가가", "一一"] {
            assert_eq!(decode(&encode(text, Encoding::Utf16Le { bom: false })), Some((text.into(), Encoding::Utf16Le { bom: false })), "{text}");
        }
    }

    #[test]
    fn cjk_whose_code_units_hold_a_nul_keeps_its_byte_order() {
        let text = "一二三\n四五\n";
        let bytes = encode(text, Encoding::Utf16Le { bom: false });
        assert_eq!(decode(&bytes), Some((text.into(), Encoding::Utf16Le { bom: false })));
    }

    #[test]
    fn a_lone_nul_is_binary_not_utf16() {
        assert_eq!(decode(b"ab\0cdef\n"), None);
        for ascii in [&b"ab \0"[..], b"ab\0 ", b"hi\n\0"] {
            assert_eq!(decode(ascii), None, "{ascii:?}");
        }
    }

    #[test]
    fn real_spaces_and_line_breaks_decide_the_byte_order() {
        for text in ["Hello world\n", "Hello\n", "Café\n", "Grüne\r\n"] {
            assert_eq!(decode(&encode(text, Encoding::Utf16Be { bom: false })), Some((text.into(), Encoding::Utf16Be { bom: false })), "{text}");
        }
        for text in ["一一\n", "一二\n"] {
            assert_eq!(decode(&encode(text, Encoding::Utf16Le { bom: false })), Some((text.into(), Encoding::Utf16Le { bom: false })), "{text}");
        }
    }

    #[test]
    fn utf32_and_a_marked_binary_are_not_text() {
        assert_eq!(decode(&[0xFF, 0xFE, 0, 0, 0, 0xF6, 1, 0]), None);
        assert_eq!(decode(&[0, 0, 0xFE, 0xFF, 0, 1, 0xF6, 0]), None);
        assert_eq!(decode(&[0xFF, 0xFE, 1, 0, 2, 0, 0, 0]), None);
    }

    #[test]
    fn an_odd_last_byte_is_a_replacement_and_does_not_round_trip() {
        let bytes = [0xFF, 0xFE, b'A', 0, b'B'];
        let (text, encoding) = decode(&bytes).unwrap();
        assert_eq!(text, "A\u{FFFD}");
        assert_ne!(encode(&text, encoding), bytes);
    }

    #[test]
    fn a_marked_utf8_binary_is_binary_and_le_wins_a_tie() {
        assert_eq!(decode(b"\xEF\xBB\xBFa\0b"), None);
        let text = "\u{4E00}\u{4E8C} a\n";
        assert_eq!(decode(&encode(text, Encoding::Utf16Le { bom: false })).unwrap().0, text);
    }
}
