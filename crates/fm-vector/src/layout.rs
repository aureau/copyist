//! The score's layout from the vectors alone: its systems (staves a line joins at the left), its
//! parts (staves the barlines join are one piano; a staff with words under it is a voice), and the
//! title and composer printed over the first system.

use crate::page::{Page, Staff};
use crate::words::{lines_of, words_of, Word};

/// A system: its page and its staves, top to bottom.
#[derive(Clone, Debug)]
pub struct System {
    pub page: usize,
    pub staves: Vec<Staff>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Voice,
    Piano,
    Other,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

impl Part {
    /// The staff names the format writes, top to bottom: `V`, or `P.1 P.2`.
    pub fn staff_names(&self) -> Vec<String> {
        match self.kind {
            Kind::Piano => vec![format!("{}.1", self.id), format!("{}.2", self.id)],
            _ => vec![self.id.clone()],
        }
    }
}

/// Whether a vertical line joins staff `a` to staff `b` below it; `from_x`: only lines right of
/// it (a bar's barline, not the system's opening line).
fn joined(pg: &Page, a: &Staff, b: &Staff, from_x: f64) -> bool {
    let sp = a.sp();
    pg.vlines
        .iter()
        .any(|v| v.x > from_x && v.y0 <= a.top() + 0.5 * sp && v.y1 >= b.bottom() - 0.5 * sp)
}

pub fn systems(pages: &[Page]) -> Vec<System> {
    let mut out = Vec::new();
    for (pi, pg) in pages.iter().enumerate() {
        let staves = pg.staves();
        let mut cur: Vec<Staff> = Vec::new();
        for st in staves {
            let join = cur.last().is_some_and(|a| joined(pg, a, &st, f64::MIN));
            if !join && !cur.is_empty() {
                out.push(System {
                    page: pi,
                    staves: std::mem::take(&mut cur),
                });
            }
            cur.push(st);
        }
        if !cur.is_empty() {
            out.push(System {
                page: pi,
                staves: cur,
            });
        }
    }
    out
}

/// Words under a staff, in the band where a voice's words stand.
fn words_under(pg: &Page, st: &Staff, below: Option<&Staff>) -> usize {
    let sp = st.sp();
    let lo = st.bottom() + 0.6 * sp;
    let hi = below
        .map(|b| b.top() - 0.3 * sp)
        .unwrap_or(st.bottom() + 10.0 * sp);
    words_of(pg)
        .iter()
        .filter(|w| {
            lo <= w.base
                && w.base <= hi
                && st.left < w.x0
                && w.x1 < st.right
                && w.text.chars().any(char::is_alphabetic)
        })
        .count()
}

/// The parts, from the fullest system: staves joined by their bars' barlines are a piano's (two at
/// a time); a staff alone is a voice when words stand under it, else a part of its own.
pub fn parts(pages: &[Page], systems: &[System]) -> Vec<Part> {
    let Some(full) = systems.iter().max_by_key(|s| s.staves.len()) else {
        return Vec::new();
    };
    let n = full.staves.len();
    let pg = &pages[full.page];
    let sp = full.staves[0].sp();
    let left = full.staves.iter().map(|s| s.left).fold(f64::MAX, f64::min);
    // groups of staves the barlines join
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        let join = i > 0 && joined(pg, &full.staves[i - 1], &full.staves[i], left + 3.0 * sp);
        match groups.last_mut() {
            Some(g) if join => g.push(i),
            _ => groups.push(vec![i]),
        }
    }
    // a group of more than two: its last two the piano, the staves above parts of their own
    let mut shapes: Vec<Vec<usize>> = Vec::new();
    for g in groups {
        if g.len() > 2 {
            for &i in &g[..g.len() - 2] {
                shapes.push(vec![i]);
            }
            shapes.push(g[g.len() - 2..].to_vec());
        } else {
            shapes.push(g);
        }
    }
    // words under a staff anywhere in the score make it a voice
    let mut sung = vec![0usize; n];
    for s in systems.iter().filter(|s| s.staves.len() == n) {
        for i in 0..n {
            sung[i] += words_under(&pages[s.page], &s.staves[i], s.staves.get(i + 1));
        }
    }
    let names = printed_names(pg, &full.staves, &shapes);
    let (mut voices, mut pianos, mut others) = (0, 0, 0);
    let mut out = Vec::new();
    for (k, g) in shapes.iter().enumerate() {
        let (kind, base, count) = if g.len() == 2 {
            pianos += 1;
            (Kind::Piano, "P", pianos)
        } else if sung[g[0]] >= 4 {
            voices += 1;
            (Kind::Voice, "V", voices)
        } else {
            others += 1;
            (Kind::Other, "I", others)
        };
        let id = if count == 1 {
            base.to_string()
        } else {
            format!("{base}{count}")
        };
        let name = names[k].clone().unwrap_or_else(|| {
            match kind {
                Kind::Voice => "Voice",
                Kind::Piano => "Piano",
                Kind::Other => "Part",
            }
            .to_string()
        });
        out.push(Part { id, name, kind });
    }
    out
}

/// A part's name as printed left of its staves, if it is.
fn printed_names(pg: &Page, staves: &[Staff], shapes: &[Vec<usize>]) -> Vec<Option<String>> {
    let words = words_of(pg);
    shapes
        .iter()
        .map(|g| {
            let (a, b) = (&staves[g[0]], &staves[*g.last().unwrap()]);
            let sp = a.sp();
            let mine: Vec<&Word> = words
                .iter()
                .filter(|w| {
                    w.x1 < a.left - 0.5 * sp
                        && a.top() - sp <= w.base
                        && w.base <= b.bottom() + 2.0 * sp
                })
                .collect();
            let text: Vec<&str> = mine.iter().map(|w| w.text.as_str()).collect();
            let t = text.join(" ");
            (!t.is_empty() && t.chars().any(char::is_alphabetic) && !t.contains('"')).then_some(t)
        })
        .collect()
}

/// The title (the largest words over the first system) and the composer (a line set to the right
/// under the title), as printed.
pub fn title_and_composer(pg: &Page, first: &Staff) -> (Option<String>, Option<String>) {
    let words: Vec<Word> = words_of(pg)
        .into_iter()
        .filter(|w| w.base < first.top() - 2.0 * first.sp())
        .collect();
    let lines = lines_of(&words, first.sp());
    let Some(ti) = (0..lines.len()).max_by(|&a, &b| lines[a].size.total_cmp(&lines[b].size)) else {
        return (None, None);
    };
    let title = lines[ti].text.clone();
    let composer = lines
        .iter()
        .filter(|l| l.base > lines[ti].base && l.x1 > 0.7 * pg.width && l.x0 > 0.4 * pg.width)
        .min_by(|a, b| a.base.total_cmp(&b.base))
        .map(|l| {
            let t = l.text.as_str();
            let lower = t.to_lowercase();
            [
                "words and music by ",
                "music and words by ",
                "composed by ",
                "music by ",
                "music: ",
                "by ",
            ]
            .iter()
            .find(|p| lower.starts_with(*p))
            .map(|p| t[p.len()..].to_string())
            .unwrap_or_else(|| t.to_string())
        });
    (Some(title), composer)
}
