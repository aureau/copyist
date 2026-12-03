//! The text of a score file, whatever encoding its exporter wrote (taken from Fermata's
//! `fm-musicxml::encoding`).
//!
//! MusicXML is UTF-8 almost everywhere, but an XML file may be in any encoding it declares:
//! Sibelius 5 with the Dolet plug-in writes UTF-16 with a byte-order mark, and older exporters
//! ISO-8859-1. Every reader of a score's bytes goes through [`decode`] (or [`text`], which also
//! unpacks an `.mxl`, with the feature `mxl`), so the rest sees UTF-8 only.

use std::borrow::Cow;

/// Why a file's bytes give no score text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// The bytes are a zip (an `.mxl`), and this build has no feature `mxl` to unpack one.
    NoMxl,
    /// The `.mxl` could not be unpacked: what the archive's reader said.
    Zip(String),
    /// The `.mxl` holds no MusicXML score.
    NoRootfile,
}

impl std::fmt::Display for TextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TextError::NoMxl => write!(
                f,
                "the file is a compressed .mxl, and this build reads none (feature `mxl`)"
            ),
            TextError::Zip(e) => write!(f, "invalid .mxl archive: {e}"),
            TextError::NoRootfile => write!(f, "the .mxl archive has no MusicXML score in it"),
        }
    }
}

impl std::error::Error for TextError {}

/// A score's bytes as text: UTF-8 (as it is, a byte-order mark kept: the parser skips it, and
/// hashes of the text stay what they were), UTF-16 of either byte order (told by its mark, else
/// by the zero bytes around the first `<`), or ISO-8859-1 (read as Windows-1252, its superset in
/// practice) where the declaration says so and the bytes are not UTF-8. The declaration of text
/// that was re-coded is rewritten to say UTF-8, for an engraver that believes it. Bytes that fit
/// none of these are read as UTF-8 with the bad ones replaced.
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    let utf16 = match bytes {
        [0xFF, 0xFE, rest @ ..] => Some((rest, false)),
        [0xFE, 0xFF, rest @ ..] => Some((rest, true)),
        [b'<', 0, ..] => Some((bytes, false)),
        [0, b'<', ..] => Some((bytes, true)),
        _ => None,
    };
    if let Some((body, big_endian)) = utf16 {
        let units = body.chunks_exact(2).map(|c| {
            if big_endian {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        });
        let text: String = char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        return Cow::Owned(declare_utf8(text));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) if declares_latin1(bytes) => {
            Cow::Owned(declare_utf8(bytes.iter().map(|&b| latin(b)).collect()))
        }
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

/// The MusicXML text of a score file's bytes: a compressed `.mxl` (told by its zip signature)
/// unpacked, a plain file [`decode`]d. Without the feature `mxl` a zip is [`TextError::NoMxl`].
pub fn text(bytes: &[u8]) -> Result<String, TextError> {
    if bytes.starts_with(b"PK\x03\x04") {
        unzip_mxl(bytes)
    } else {
        Ok(decode(bytes).into_owned())
    }
}

/// The most an `.mxl`'s score (or its container) may unpack to: the largest MusicXML files
/// are some tens of megabytes.
#[cfg(feature = "mxl")]
const MXL_LARGEST: u64 = 256 << 20;

/// An `.mxl`'s score: the rootfile its `META-INF/container.xml` names, else its first
/// `.xml` or `.musicxml` outside `META-INF/`, [`decode`]d.
#[cfg(feature = "mxl")]
pub fn unzip_mxl(bytes: &[u8]) -> Result<String, TextError> {
    unzip_within(bytes, MXL_LARGEST)
}

/// [`unzip_mxl`], each file unpacked to at most `largest` bytes.
#[cfg(feature = "mxl")]
fn unzip_within(bytes: &[u8], largest: u64) -> Result<String, TextError> {
    use std::io::{Cursor, Read};
    let zip = |e: zip::result::ZipError| TextError::Zip(e.to_string());
    let io = |e: std::io::Error| TextError::Zip(e.to_string());
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(zip)?;
    let mut rootfile: Option<String> = None;
    // (each file unpacked to at most `largest` bytes: a zip bomb is refused, not unpacked)
    let unpack = |file: &mut dyn Read| -> Result<Vec<u8>, TextError> {
        let mut buf = Vec::new();
        file.take(largest + 1).read_to_end(&mut buf).map_err(io)?;
        if buf.len() as u64 > largest {
            return Err(TextError::Zip(format!(
                "a file in it unpacks to more than {largest} bytes"
            )));
        }
        Ok(buf)
    };
    if let Ok(mut container) = archive.by_name("META-INF/container.xml") {
        let buf = unpack(&mut container)?;
        let text = decode(&buf);
        if let Some(why) = too_deep(&text) {
            return Err(TextError::Zip(format!("META-INF/container.xml: {why}")));
        }
        let doc = roxmltree::Document::parse(&text)
            .map_err(|e| TextError::Zip(format!("META-INF/container.xml: {e}")))?;
        rootfile = doc
            .descendants()
            .find(|n| n.has_tag_name("rootfile"))
            .and_then(|n| n.attribute("full-path"))
            .map(str::to_owned);
    }
    let name = match rootfile {
        Some(name) => name,
        None => archive
            .file_names()
            .find(|n| {
                !n.starts_with("META-INF/") && (n.ends_with(".xml") || n.ends_with(".musicxml"))
            })
            .map(str::to_owned)
            .ok_or(TextError::NoRootfile)?,
    };
    let mut file = archive.by_name(&name).map_err(zip)?;
    let buf = unpack(&mut file)?;
    Ok(decode(&buf).into_owned())
}

/// Without the feature `mxl` no `.mxl` is unpacked.
#[cfg(not(feature = "mxl"))]
pub fn unzip_mxl(_bytes: &[u8]) -> Result<String, TextError> {
    Err(TextError::NoMxl)
}

/// The deepest nesting of elements a text may have to be parsed. The XML parser recurses once
/// a level, and a few thousand levels overflow a thread's stack (an abort no `catch_unwind`
/// takes); MusicXML's own nesting is about ten.
pub const DEEPEST: usize = 256;

/// Why a text is not to be given to the XML parser: elements nested deeper than [`DEEPEST`],
/// or an entity whose value holds markup or a character reference, which may be markup once
/// expanded (either nests elements where this scan cannot see them). The scan passes over comments, CDATA, processing instructions, the DOCTYPE and
/// quoted values, so in well-formed XML it counts the nesting exactly; in text that is not
/// well-formed it may count more, and the parser refuses such text anyway.
pub fn too_deep(text: &str) -> Option<String> {
    let b = text.as_bytes();
    // (the end of the first `pat` from `from`, or the text's end)
    let past = |from: usize, pat: &[u8]| -> usize {
        b.get(from..)
            .and_then(|s| s.windows(pat.len()).position(|w| w == pat))
            .map_or(b.len(), |p| from + p + pat.len())
    };
    // (the closing quote of a value opened at `at`, or the text's end)
    let quote_end = |at: usize| -> usize {
        let q = b[at];
        b.get(at + 1..)
            .and_then(|s| s.iter().position(|&c| c == q))
            .map_or(b.len(), |p| at + 1 + p)
    };
    let mut depth = 0usize;
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            i = past(i + 4, b"-->");
        } else if rest.starts_with(b"<![CDATA[") {
            i = past(i + 9, b"]]>");
        } else if rest.starts_with(b"<?") {
            i = past(i + 2, b"?>");
        } else if rest.starts_with(b"<!") {
            // a DOCTYPE (its internal subset in brackets) or a stray declaration
            let mut j = i + 2;
            let mut subset = false;
            let mut entity = false;
            while j < b.len() {
                match b[j] {
                    b'"' | b'\'' => {
                        let end = quote_end(j);
                        let value = b.get(j + 1..end).unwrap_or_default();
                        if entity && (value.contains(&b'<') || value.windows(2).any(|w| w == b"&#"))
                        {
                            return Some("an entity whose value holds markup".into());
                        }
                        j = end;
                    }
                    b'[' => subset = true,
                    b']' => subset = false,
                    b'<' if b[j..].starts_with(b"<!--") => {
                        j = past(j + 4, b"-->");
                        continue;
                    }
                    b'<' if b[j..].starts_with(b"<!ENTITY") => entity = true,
                    b'>' if entity => entity = false,
                    b'>' if !subset => break,
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i = past(i + 2, b">");
        } else {
            // a start tag: to its `>`, past quoted values
            let mut j = i + 1;
            while j < b.len() && b[j] != b'>' {
                if matches!(b[j], b'"' | b'\'') {
                    j = quote_end(j);
                }
                j += 1;
            }
            if j < b.len() && b[j - 1] != b'/' {
                depth += 1;
                if depth > DEEPEST {
                    return Some(format!("elements nested deeper than {DEEPEST}"));
                }
            }
            i = j + 1;
        }
    }
    None
}

/// A byte of ISO-8859-1, whose bytes are the first 256 code points, but with 0x80..0x9F as
/// Windows-1252 has them (curly quotes, dashes), which is what a file calling itself either
/// holds there.
fn latin(b: u8) -> char {
    const C1: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}',
        '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}',
        '\u{178}',
    ];
    match b {
        0x80..=0x9F => C1[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// The XML declaration at the head of the text, if it has one.
fn declaration(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("<?xml")?;
    let end = rest.find("?>")?;
    Some(&text[..5 + end])
}

/// The value of the declaration's `encoding`, with its place in the text.
fn declared(text: &str) -> Option<(usize, usize)> {
    let decl = declaration(text)?;
    let at = decl.find("encoding")? + "encoding".len();
    let rest = &decl[at..];
    let open = rest.find(['"', '\''])?;
    let quote = rest[open..].chars().next()?;
    let from = at + open + 1;
    let len = decl[from..].find(quote)?;
    Some((from, from + len))
}

fn declares_latin1(bytes: &[u8]) -> bool {
    // (the declaration is ASCII in every encoding this branch can meet)
    let head = &bytes[..bytes.len().min(200)];
    let head: String = head.iter().map(|&b| b as char).collect();
    declared(&head).is_some_and(|(from, to)| {
        let name = head[from..to].to_ascii_lowercase();
        matches!(
            name.as_str(),
            "iso-8859-1" | "iso8859-1" | "latin1" | "latin-1" | "windows-1252" | "cp1252"
        )
    })
}

fn declare_utf8(mut text: String) -> String {
    if let Some((from, to)) = declared(&text) {
        text.replace_range(from..to, "UTF-8");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCORE: &str = "<?xml version='1.0' encoding='UTF-16' standalone='no'?>\r\n\
        <score-partwise version='3.0'><work><work-title>Vocalise \u{2013} \u{1D11E}</work-title></work>\
        <part-list><score-part id='P1'><part-name>Soprano</part-name></score-part></part-list>\
        <part id='P1'><measure number='1'><attributes><divisions>1</divisions></attributes>\
        <note><pitch><step>B</step><octave>4</octave></pitch><duration>4</duration></note>\
        </measure></part></score-partwise>";

    fn utf16(text: &str, big_endian: bool, mark: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let unit = |u: u16| {
            if big_endian {
                u.to_be_bytes()
            } else {
                u.to_le_bytes()
            }
        };
        if mark {
            out.extend(unit(0xFEFF));
        }
        for u in text.encode_utf16() {
            out.extend(unit(u));
        }
        out
    }

    #[test]
    fn a_sibelius_utf16_export_reads_as_its_text() {
        let plain = SCORE.replace("UTF-16", "UTF-8");
        for (big_endian, mark) in [(false, true), (true, true), (false, false), (true, false)] {
            let bytes = utf16(SCORE, big_endian, mark);
            assert_eq!(decode(&bytes), plain);
            assert_eq!(text(&bytes).unwrap(), plain);
        }
    }

    #[test]
    fn utf8_is_borrowed_as_it_is_and_keeps_its_mark() {
        let plain = SCORE.replace("UTF-16", "UTF-8");
        assert!(matches!(decode(plain.as_bytes()), Cow::Borrowed(t) if t == plain));
        let mut marked = vec![0xEF, 0xBB, 0xBF];
        marked.extend(plain.as_bytes());
        assert!(matches!(decode(&marked), Cow::Borrowed(t) if t.as_bytes() == marked));
    }

    #[test]
    fn declared_latin1_keeps_its_letters() {
        let bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><t>M\xE4dchen\x92s</t>";
        assert_eq!(
            decode(bytes),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><t>M\u{e4}dchen\u{2019}s</t>"
        );
        // not declared: the bad byte is replaced
        assert_eq!(decode(b"<t>M\xE4d</t>"), "<t>M\u{fffd}d</t>");
    }

    #[test]
    fn odd_and_cut_input_does_not_panic() {
        for bytes in [
            &[][..],
            &[0xFF],
            &[0xFF, 0xFE],
            &[0xFF, 0xFE, b'<'],
            &[b'<', 0, 0xD8],
        ] {
            let _ = decode(bytes);
        }
        let _ = decode(b"<?xml encoding='");
        let _ = decode(b"\xFF<?xml encoding=\"latin1");
    }

    #[cfg(not(feature = "mxl"))]
    #[test]
    fn a_zip_is_refused_without_the_feature() {
        assert_eq!(text(b"PK\x03\x04rest"), Err(TextError::NoMxl));
    }

    #[cfg(feature = "mxl")]
    mod mxl {
        use super::super::*;
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;

        fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
            let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for (name, body) in files {
                w.start_file(*name, SimpleFileOptions::default()).unwrap();
                w.write_all(body).unwrap();
            }
            w.finish().unwrap().into_inner()
        }

        #[test]
        fn an_mxl_gives_the_score_its_container_names() {
            let container = br#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="score.musicxml"/></rootfiles></container>"#;
            let bytes = archive(&[
                ("META-INF/container.xml", container),
                ("other.xml", b"<other/>"),
                ("score.musicxml", b"<score-partwise/>"),
            ]);
            assert_eq!(text(&bytes).unwrap(), "<score-partwise/>");
        }

        #[test]
        fn with_no_container_the_first_xml_outside_meta_inf() {
            let bytes = archive(&[
                ("META-INF/x.xml", b"<no/>"),
                ("readme.txt", b"no"),
                ("a.xml", b"<score-partwise/>"),
            ]);
            assert_eq!(text(&bytes).unwrap(), "<score-partwise/>");
            let none = archive(&[("readme.txt", b"no")]);
            assert_eq!(text(&none), Err(TextError::NoRootfile));
            assert!(matches!(text(b"PK\x03\x04cut"), Err(TextError::Zip(_))));
        }

        #[test]
        fn a_file_unpacking_past_the_bound_is_refused_unpacked() {
            // (a zip bomb: a few kilobytes that unpack to gigabytes)
            let big = vec![b' '; 5000];
            let bytes = archive(&[("a.xml", &big)]);
            assert!(unzip_within(&bytes, 5000).is_ok());
            let Err(TextError::Zip(why)) = unzip_within(&bytes, 4999) else {
                panic!("unpacked")
            };
            assert!(why.contains("more than 4999 bytes"), "{why}");
            // (the container too, and one nested too deep for the parser)
            let deep = format!("{}{}", "<a>".repeat(1000), "</a>".repeat(1000));
            let bytes = archive(&[("META-INF/container.xml", deep.as_bytes())]);
            let Err(TextError::Zip(why)) = unzip_within(&bytes, 1 << 20) else {
                panic!("parsed")
            };
            assert!(why.contains("nested"), "{why}");
        }
    }
}
