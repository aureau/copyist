//! The SMuFL code points the reader knows (w3c.github.io/smufl): what a notation program's music
//! font draws, by the character it is set as.

use crate::frac::Q;

/// SMuFL glyphs all stand in Unicode's private-use area; a text font's letters never do.
pub fn is_music(c: u32) -> bool {
    (0xE000..=0xF8FF).contains(&c)
}

/// A notehead's length in quarters: double whole, whole, half, black.
pub fn head(c: u32) -> Option<Q> {
    match c {
        0xE0A0 => Some(Q::int(8)),
        0xE0A2 => Some(Q::int(4)),
        0xE0A3 => Some(Q::int(2)),
        0xE0A4 => Some(Q::ONE),
        _ => None,
    }
}

pub fn rest(c: u32) -> Option<Q> {
    match c {
        0xE4E2 => Some(Q::int(8)),
        0xE4E3 => Some(Q::int(4)),
        0xE4E4 => Some(Q::int(2)),
        0xE4E5 => Some(Q::ONE),
        0xE4E6 => Some(Q::new(1, 2)),
        0xE4E7 => Some(Q::new(1, 4)),
        0xE4E8 => Some(Q::new(1, 8)),
        0xE4E9 => Some(Q::new(1, 16)),
        _ => None,
    }
}

/// A flag's number of beams (up and down flags alike).
pub fn flag(c: u32) -> Option<u32> {
    match c {
        0xE240..=0xE247 => Some((c - 0xE240) / 2 + 1),
        _ => None,
    }
}

/// An accidental's alteration in semitones.
pub fn accidental(c: u32) -> Option<i32> {
    match c {
        0xE260 => Some(-1),
        0xE261 => Some(0),
        0xE262 => Some(1),
        0xE263 => Some(2),
        0xE264 => Some(-2),
        _ => None,
    }
}

pub fn is_paren(c: u32) -> bool {
    c == 0xE26A || c == 0xE26B
}

pub const DOT: u32 = 0xE1E7;

pub fn clef(c: u32) -> Option<&'static str> {
    match c {
        0xE050 => Some("treble"),
        0xE052 => Some("treble8"),
        0xE062 => Some("bass"),
        0xE05C => Some("alto"),
        _ => None,
    }
}

/// The diatonic step (octave × 7 + letter) of a clef's bottom line.
pub fn clef_bottom(clef: &str) -> i32 {
    let (letter, octave) = match clef {
        "treble" => (2, 4), // e4
        "treble8" => (2, 3),
        "bass" => (4, 2), // g2
        "alto" => (3, 3), // f3
        _ => (1, 3),      // tenor: d3
    };
    octave * 7 + letter
}

pub fn time_digit(c: u32) -> Option<u32> {
    (0xE080..=0xE089).contains(&c).then(|| c - 0xE080)
}
pub const COMMON: u32 = 0xE08A;
pub const CUT: u32 = 0xE08B;

pub fn is_time(c: u32) -> bool {
    time_digit(c).is_some() || c == COMMON || c == CUT
}

pub fn dynamic_letter(c: u32) -> Option<char> {
    match c {
        0xE520 => Some('p'),
        0xE521 => Some('m'),
        0xE522 => Some('f'),
        0xE523 => Some('r'),
        0xE524 => Some('s'),
        0xE525 => Some('z'),
        0xE526 => Some('n'),
        _ => None,
    }
}

pub fn is_fermata(c: u32) -> bool {
    c == 0xE4C0 || c == 0xE4C1
}

/// An articulation as the format writes it.
pub fn articulation(c: u32) -> Option<&'static str> {
    match c {
        0xE4A2 | 0xE4A3 => Some("-."),
        0xE4A0 | 0xE4A1 => Some("->"),
        0xE4A4 | 0xE4A5 => Some("-_"),
        0xE4AC | 0xE4AD => Some("-^"),
        0xE4A6..=0xE4A9 => Some("-'"),
        _ => None,
    }
}

/// Repeat dots: two in one glyph, or one each.
pub fn is_repeat_dot(c: u32) -> bool {
    c == 0xE043 || c == 0xE044
}

pub fn is_tuplet_digit(c: u32) -> bool {
    (0xE880..=0xE889).contains(&c)
}

/// Marks the reader does not take, named for the reason it gives.
pub fn untaken(c: u32) -> Option<&'static str> {
    match c {
        0xE566 => Some("a trill"),
        0xE567 => Some("a turn"),
        0xE56C | 0xE56D => Some("a mordent"),
        0xE650 | 0xE655 => Some("a pedal mark"),
        0xE510..=0xE514 => Some("an ottava"),
        _ => None,
    }
}

/// A jump's mark: a segno or a coda (the format writes no jumps; the music reads on straight).
pub fn is_jump(c: u32) -> bool {
    (0xE045..=0xE048).contains(&c)
}

pub const STEPS: [char; 7] = ['c', 'd', 'e', 'f', 'g', 'a', 'b'];
