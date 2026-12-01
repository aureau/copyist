//! How far a voice is from filling its bar, in words (`docs/design/score-model.md`, section 5).

use crate::model::VoiceKey;
use crate::Q;

/// Whose voice it is, in the plain data the words need: where it sits among its staff's voices in
/// this bar, and what the staff is called when the bar has more than one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names {
    /// How many voices the voice's staff has in this bar (the voice itself counts).
    pub voices: usize,
    /// The voice's place among them, counting from 0 in the order of their voice numbers.
    pub place: usize,
    /// What the staff is called, said only when the bar has more than one staff: `"bass"` for
    /// "the bass staff". See [`clef_name`].
    pub staff: Option<String>,
}

impl Names {
    /// Who the voice is, in words: "the lower voice", "the bar" (its only voice), "the upper
    /// voice of the bass staff".
    pub fn who(&self) -> String {
        let voice = match (self.voices, self.place) {
            (0 | 1, _) => None,
            (2, 0) => Some("upper voice".to_string()),
            (2, _) => Some("lower voice".to_string()),
            (_, k) => Some(format!("voice {}", k + 1)),
        };
        let staff = self.staff.as_ref().map(|s| format!("{s} staff"));
        match (voice, staff) {
            (None, None) => "the bar".to_string(),
            (None, Some(s)) => format!("the {s}"),
            (Some(v), None) => format!("the {v}"),
            (Some(v), Some(s)) => format!("the {v} of the {s}"),
        }
    }
}

/// What a clef's name calls its staff: "bass", "alto", "tenor", else "treble".
pub fn clef_name(clef: &str) -> &'static str {
    match clef.trim_end_matches(char::is_numeric) {
        "bass" | "bass8" | "bass15" | "bass8va" => "bass",
        "alto" => "alto",
        "tenor" => "tenor",
        _ => "treble",
    }
}

/// How long a voice is in its bar against how long the bar wants it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceFill {
    pub voice: VoiceKey,
    pub has: Q,
    pub wants: Q,
}

/// `a - b`, exactly.
fn minus(a: Q, b: Q) -> Q {
    Q::new(a.n() * b.d() - b.n() * a.d(), a.d() * b.d())
}

impl VoiceFill {
    /// "The lower voice runs a quarter past the barline." Empty when the voice fills its bar.
    pub fn sentence(&self, names: &Names) -> String {
        let who = names.who();
        let who = format!("{}{}", who[..1].to_uppercase(), &who[1..]);
        if self.wants.lt(self.has) {
            format!(
                "{who} runs {} past the barline.",
                length_words(minus(self.has, self.wants))
            )
        } else if self.has.lt(self.wants) {
            format!(
                "{who} is {} short.",
                length_words(minus(self.wants, self.has))
            )
        } else {
            String::new()
        }
    }

    /// "a quarter over", "a half short"; empty when the voice fills its bar.
    pub fn short(&self) -> String {
        if self.wants.lt(self.has) {
            format!("{} over", length_words(minus(self.has, self.wants)))
        } else if self.has.lt(self.wants) {
            format!("{} short", length_words(minus(self.wants, self.has)))
        } else {
            String::new()
        }
    }
}

/// A length in words, as a musician says it: "a quarter", "three eighths", "a triplet eighth".
/// A length no count of one value spells is said as a fraction: "5/4 of a whole note".
pub fn length_words(q: Q) -> String {
    const UNITS: [(i64, &str, &str); 10] = [
        (1, "whole note", "whole notes"),
        (2, "half", "halves"),
        (4, "quarter", "quarters"),
        (8, "eighth", "eighths"),
        (16, "16th", "16ths"),
        (32, "32nd", "32nds"),
        (3, "triplet half", "triplet halves"),
        (6, "triplet quarter", "triplet quarters"),
        (12, "triplet eighth", "triplet eighths"),
        (24, "triplet 16th", "triplet 16ths"),
    ];
    const COUNT: [&str; 8] = ["", "", "two", "three", "four", "five", "six", "seven"];
    // In whole notes, as the words count: a quarter note is 1/4 of one.
    let whole = Q::new(q.n(), q.d() * 4);
    for (d, one, many) in UNITS {
        // whole = k / d
        let k = whole * Q::new(d, 1);
        if k.d() == 1 && (1..=7).contains(&k.n()) {
            return if k.n() == 1 {
                let a = if one.starts_with(['a', 'e', 'i', 'o', 'u']) {
                    "an"
                } else {
                    "a"
                };
                format!("{a} {one}")
            } else {
                format!("{} {many}", COUNT[k.n() as usize])
            };
        }
    }
    format!("{}/{} of a whole note", whole.n(), whole.d())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(has: Q, wants: Q) -> VoiceFill {
        VoiceFill {
            voice: ("P.1".to_string(), 1, 2),
            has,
            wants,
        }
    }
    fn two(place: usize) -> Names {
        Names {
            voices: 2,
            place,
            staff: None,
        }
    }
    fn alone() -> Names {
        Names {
            voices: 1,
            place: 0,
            staff: None,
        }
    }

    #[test]
    fn a_length_is_said_in_words() {
        assert_eq!(length_words(Q::new(1, 1)), "a quarter");
        assert_eq!(length_words(Q::new(2, 1)), "a half");
        assert_eq!(length_words(Q::new(3, 1)), "three quarters");
        assert_eq!(length_words(Q::new(1, 2)), "an eighth");
        assert_eq!(length_words(Q::new(1, 3)), "a triplet eighth");
        assert_eq!(length_words(Q::new(2, 3)), "a triplet quarter");
        assert_eq!(length_words(Q::new(4, 1)), "a whole note");
        assert_eq!(length_words(Q::new(1, 4)), "a 16th");
        assert_eq!(length_words(Q::new(1, 8)), "a 32nd");
        assert_eq!(length_words(Q::new(8, 1)), "two whole notes");
        assert_eq!(length_words(Q::new(3, 4)), "three 16ths");
    }

    #[test]
    fn a_length_no_single_value_spells_is_a_fraction() {
        // nine quarters (more than seven of a kind), a quintuplet 16th's worth, a length finer
        // than a 32nd, and nothing at all
        assert_eq!(length_words(Q::new(9, 1)), "9/4 of a whole note");
        assert_eq!(length_words(Q::new(1, 5)), "1/20 of a whole note");
        assert_eq!(length_words(Q::new(1, 16)), "1/64 of a whole note");
        assert_eq!(length_words(Q::ZERO), "0/1 of a whole note");
    }

    #[test]
    fn a_voice_over_the_bar() {
        let f = fill(Q::new(5, 1), Q::new(4, 1));
        assert_eq!(
            f.sentence(&two(1)),
            "The lower voice runs a quarter past the barline."
        );
        assert_eq!(f.short(), "a quarter over");
    }

    #[test]
    fn a_voice_short_of_the_bar() {
        let f = fill(Q::new(2, 1), Q::new(4, 1));
        assert_eq!(f.sentence(&two(0)), "The upper voice is a half short.");
        assert_eq!(f.short(), "a half short");
    }

    #[test]
    fn a_triplet_eighth_over_in_a_voice_alone() {
        // a dotted half and three triplet eighths: 3 + 1 + 1/3 quarters in a bar of 4
        let f = fill(Q::new(13, 3), Q::new(4, 1));
        assert_eq!(
            f.sentence(&alone()),
            "The bar runs a triplet eighth past the barline."
        );
        assert_eq!(f.short(), "a triplet eighth over");
        let f = fill(Q::new(11, 3), Q::new(4, 1));
        assert_eq!(f.sentence(&alone()), "The bar is a triplet eighth short.");
    }

    #[test]
    fn a_voice_that_fills_says_nothing() {
        let f = fill(Q::new(4, 1), Q::new(4, 1));
        assert_eq!(f.sentence(&alone()), "");
        assert_eq!(f.short(), "");
        // the same length by another fraction
        let f = fill(Q::new(8, 2), Q::new(4, 1));
        assert_eq!(f.short(), "");
        assert_eq!(f.sentence(&two(0)), "");
    }

    #[test]
    fn who_a_voice_is() {
        assert_eq!(alone().who(), "the bar");
        assert_eq!(two(0).who(), "the upper voice");
        assert_eq!(two(1).who(), "the lower voice");
        let three = Names {
            voices: 3,
            place: 2,
            staff: None,
        };
        assert_eq!(three.who(), "the voice 3");
        let bass = Names {
            voices: 2,
            place: 0,
            staff: Some(clef_name("bass8").to_string()),
        };
        assert_eq!(bass.who(), "the upper voice of the bass staff");
        let staff_only = Names {
            voices: 1,
            place: 0,
            staff: Some("treble".to_string()),
        };
        assert_eq!(staff_only.who(), "the treble staff");
        assert_eq!(
            fill(Q::new(3, 1), Q::new(4, 1)).sentence(&staff_only),
            "The treble staff is a quarter short."
        );
    }

    #[test]
    fn a_clef_names_its_staff() {
        assert_eq!(clef_name("bass"), "bass");
        assert_eq!(clef_name("bass15"), "bass");
        assert_eq!(clef_name("alto"), "alto");
        assert_eq!(clef_name("tenor"), "tenor");
        assert_eq!(clef_name("treble8"), "treble");
        assert_eq!(clef_name("perc"), "treble");
    }
}
