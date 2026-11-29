//! The page's text as words and lines.

use crate::page::Page;

/// A word: its letters, left and right edges, baseline and font size.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub x0: f64,
    pub x1: f64,
    pub base: f64,
    pub size: f64,
}

/// The page's words: letters cut at spaces, at a change of baseline or size, and at gaps between
/// letters (some programs set two words in one string with no space, only a gap). A new
/// text-showing operation cuts only where the letters do not run on: some programs show every
/// letter on its own.
pub fn words_of(pg: &Page) -> Vec<Word> {
    let mut out = Vec::new();
    let mut piece: Vec<&crate::page::Letter> = Vec::new();
    let flush = |piece: &mut Vec<&crate::page::Letter>, out: &mut Vec<Word>| {
        if !piece.is_empty() {
            out.push(Word {
                text: piece.iter().map(|l| l.ch).collect(),
                x0: piece.iter().map(|l| l.x0).fold(f64::MAX, f64::min),
                x1: piece.iter().map(|l| l.x1).fold(f64::MIN, f64::max),
                base: piece[0].base,
                size: piece[0].size,
            });
            piece.clear();
        }
    };
    for l in &pg.letters {
        let breaks = piece.last().is_some_and(|p| {
            let gap = l.x0 - p.x1;
            let size = l.size.max(p.size);
            (p.run != l.run && ((l.size - p.size).abs() > 0.01 * size || gap.abs() > 0.02 * size))
                || (l.base - p.base).abs() > 0.2 * p.size
                || gap > 0.05 * size
                || gap < -0.25 * size // a jump back: the next syllable, placed on its own
        });
        if breaks {
            flush(&mut piece, &mut out);
        }
        if l.ch.is_whitespace() {
            flush(&mut piece, &mut out);
        } else {
            piece.push(l);
        }
    }
    flush(&mut piece, &mut out);
    out
}

/// A line of text: its words joined, its extent, baseline and largest size.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub x0: f64,
    pub x1: f64,
    pub base: f64,
    pub size: f64,
}

/// Words on one baseline (within `tol`) as lines, top to bottom.
pub fn lines_of(words: &[Word], tol: f64) -> Vec<Line> {
    let mut ws: Vec<&Word> = words.iter().collect();
    ws.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut groups: Vec<Vec<&Word>> = Vec::new();
    for w in ws {
        match groups.last_mut() {
            Some(g) if (w.base - g[0].base).abs() < tol => g.push(w),
            _ => groups.push(vec![w]),
        }
    }
    groups
        .into_iter()
        .map(|mut g| {
            g.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            Line {
                text: g
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                x0: g[0].x0,
                x1: g.iter().map(|w| w.x1).fold(f64::MIN, f64::max),
                base: g[0].base,
                size: g.iter().map(|w| w.size).fold(0.0, f64::max),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Letter;

    fn letters(s: &str, x: f64, run: usize) -> Vec<Letter> {
        s.chars()
            .enumerate()
            .map(|(i, ch)| Letter {
                ch,
                x0: x + i as f64 * 5.0,
                x1: x + i as f64 * 5.0 + 5.0,
                base: 100.0,
                size: 10.0,
                run,
            })
            .collect()
    }

    #[test]
    fn words_part_at_spaces_runs_and_gaps() {
        let mut pg = Page {
            letters: letters("lo ra", 0.0, 1),
            ..Page::default()
        };
        pg.letters.extend(letters("mi", 25.0, 2)); // another run, running on: one word
        pg.letters.extend(letters("su", 40.0, 2)); // same run, a gap of 5
        pg.letters.extend(letters("do", 50.4, 3)); // another run after a small gap
        pg.letters.extend(letters("fa", 0.0, 3)); // same run, jumping back
        let w: Vec<String> = words_of(&pg).into_iter().map(|w| w.text).collect();
        assert_eq!(w, ["lo", "rami", "su", "do", "fa"]);
    }
}
