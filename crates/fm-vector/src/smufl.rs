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
        // Bravura's own alternates, which Dorico sets: the whole, half and black heads
        0xF4BC => Some(Q::int(4)),
        0xF4BD => Some(Q::int(2)),
        0xF4BE => Some(Q::ONE),
        // x heads (spoken or unpitched notes): whole, half and black
        0xE0A7 => Some(Q::int(4)),
        0xE0A8 => Some(Q::int(2)),
        0xE0A9 => Some(Q::ONE),
        _ => None,
    }
}

/// A notehead's shape when it is not the usual one, by the format's name (`-head:x`).
pub fn head_shape(c: u32) -> Option<&'static str> {
    match c {
        0xE0A7..=0xE0A9 => Some("x"),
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

/// A further flag set on a stem beside its flag (SMuFL's internal flags): the older fonts draw a
/// 32nd note's flag as a 16th's and one of these, a 64th's with two.
pub fn is_added_flag(c: u32) -> bool {
    c == 0xE250 || c == 0xE251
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
        0xE050 | 0xE07A => Some("treble"),
        // (an octave lower: plain, the old way, with a C clef, or in parentheses, optional)
        0xE052 | 0xE055 | 0xE056 | 0xE057 => Some("treble8"),
        0xE062 | 0xE07C => Some("bass"),
        0xE05C | 0xE07B => Some("alto"),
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

/// A dynamic drawn as one glyph (SMuFL's ligatures), as its letters.
pub fn dynamic_word(c: u32) -> Option<&'static str> {
    Some(match c {
        0xE529 => "pppp",
        0xE52A => "ppp",
        0xE52B => "pp",
        0xE52C => "mp",
        0xE52D => "mf",
        0xE52E => "pf",
        0xE52F => "ff",
        0xE530 => "fff",
        0xE531 => "ffff",
        0xE534 => "fp",
        0xE535 => "fz",
        0xE536 => "sf",
        0xE537 => "sfp",
        0xE538 => "sfpp",
        0xE539 => "sfz",
        0xE53B => "sffz",
        0xE53C => "rf",
        0xE53D => "rfz",
        _ => return None,
    })
}

/// A dynamic's letters, from a letter glyph or a ligature.
pub fn dynamic_text(c: u32) -> Option<String> {
    dynamic_letter(c)
        .map(String::from)
        .or_else(|| dynamic_word(c).map(String::from))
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

/// An ornament, a breath, an arpeggio or a tremolo's strokes, as the format writes it.
pub fn ornament(c: u32) -> Option<&'static str> {
    match c {
        0xE566 => Some("-tr"),
        0xE567 | 0xE568 => Some("-turn"),
        0xE56C => Some("-prall"),
        0xE56D => Some("-mordent"),
        0xE4CE | 0xE4CF => Some("-breath"),
        0xE63C | 0xE63D | 0xE634 | 0xE635 => Some("-arp"),
        0xE220 => Some("-trem1"),
        0xE221 => Some("-trem2"),
        0xE222 => Some("-trem3"),
        0xE223 => Some("-trem4"),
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

pub const STEPS: [char; 7] = ['c', 'd', 'e', 'f', 'g', 'a', 'b'];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bravura_s_own_heads_are_heads() {
        // Dorico sets these alternates in place of the standard noteheads
        assert_eq!(head(0xF4BC), Some(Q::int(4)));
        assert_eq!(head(0xF4BD), Some(Q::int(2)));
        assert_eq!(head(0xF4BE), Some(Q::ONE));
    }

    #[test]
    fn a_treble_clef_with_an_eight_under_it_is_an_octave_down() {
        // the 8 in parentheses (optional) too
        assert_eq!(clef(0xE052), Some("treble8"));
        assert_eq!(clef(0xE057), Some("treble8"));
    }

    #[test]
    fn x_heads_are_heads() {
        assert_eq!(head_shape(0xE0A9), Some("x"));
        assert_eq!(head_shape(0xE0A4), None);
        assert_eq!(head(0xE0A7), Some(Q::int(4)));
        assert_eq!(head(0xE0A8), Some(Q::int(2)));
        assert_eq!(head(0xE0A9), Some(Q::ONE));
    }
}
