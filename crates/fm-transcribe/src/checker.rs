//! Whether text that grows compiles, without compiling what was compiled before again.
//!
//! A reader that gives a score one system at a time asks, after each system, whether all it has
//! so far compiles. [`compile`](crate::compile) answers each time from the first line, so the
//! asking costs the square of the score's length. A [`Checker`] keeps where the last asking
//! stopped (the document parsed and its bars placed up to the last whole bar, with the state
//! `check_and_place` carries from one bar to the next) and goes on from a copy of it with the
//! text that has come since. The answer is the one `compile` gives for the same text, error
//! message and all (it is `compile`'s own parse and its own bar placing, run from where they
//! stood), except that no MusicXML is written: this says whether the text compiles, and gives
//! nothing else. Where the text changes something the checkpoint was taken under (an earlier
//! line altered, a line that is not a bar's), it compiles the whole.

use crate::compile;
use anyhow::{Context, Result};
use fm_score::fmn::{
    finish_place, parse_line, place_bars, strip_comment, OpenBar, PlaceState, Words,
};
use fm_score::model::{Part, Score};

/// What the document says outside its bars, as text: if it is the same after more lines, the
/// bars placed under it were placed as the whole text would have placed them. (A part's
/// measures are its share of the bars: not outside them.)
fn outside_bars(doc: &Score) -> String {
    let parts: Vec<_> = doc
        .parts
        .iter()
        .map(|p| {
            let Part {
                id,
                name,
                staves,
                program,
                sound,
                lang,
                drums,
                transpose,
                measures: _,
            } = p;
            (id, name, staves, program, sound, lang, drums, transpose)
        })
        .collect();
    format!(
        "{:?}",
        (
            &doc.meta,
            &parts,
            &doc.key,
            &doc.time,
            &doc.own_keys,
            &doc.own_times,
            &doc.clefs,
            &doc.staff_details,
            &doc.drums,
            &doc.tempo
        )
    )
}

/// `parse`'s lines, from line `base` + 1, into a document whose last bar is not yet taken in.
fn parse_lines(
    text: &str,
    base: usize,
    doc: &mut Score,
    words: &mut Words,
    bar: &mut Option<OpenBar>,
) -> Result<()> {
    for (i, raw) in text.lines().enumerate() {
        let ln = base + i + 1;
        let line = strip_comment(raw);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let r = parse_line(line, ln, doc, words, bar);
        r.with_context(|| format!("line {ln}: {}", raw.trim()))?;
    }
    Ok(())
}

struct Checkpoint {
    doc: Score,
    /// What the document's lines of words say, bar by bar.
    words: Words,
    /// The last bar, still open to the lines that follow.
    pending: Option<OpenBar>,
    /// How many of the document's bars are placed (all but the pending one).
    placed: usize,
    state: Option<PlaceState>,
    /// [`outside_bars`] when the state was made.
    outside: String,
}

/// See the module.
#[derive(Default)]
pub struct Checker {
    /// The text the checkpoint stands on: whole lines.
    text: String,
    lines: usize,
    at: Option<Checkpoint>,
}

impl Checker {
    pub fn new() -> Checker {
        Checker::default()
    }

    /// Whether `done`, a line break, and `text` compile, or why not (as `compile` says it).
    pub fn check(&mut self, done: &str, text: &str) -> Result<(), String> {
        let answer = match self.go_on(done, text) {
            Some(a) => a,
            None => {
                self.forget();
                full(done, text)
            }
        };
        if std::env::var("FMT_VERIFY").is_ok() {
            let whole = full(done, text);
            if whole != answer {
                panic!("checker: {answer:?} where compile says {whole:?}");
            }
        }
        #[cfg(feature = "keep")]
        crate::keep::checked(done, text, &answer);
        answer
    }

    fn forget(&mut self) {
        *self = Checker::default();
    }

    /// The answer from the checkpoint, or `None` where only the whole text answers.
    fn go_on(&mut self, done: &str, text: &str) -> Option<Result<(), String>> {
        let cut = done.rfind('\n').map_or(0, |i| i + 1);
        let (prefix, rest) = done.split_at(cut);
        if self.at.is_some() && !prefix.starts_with(&self.text) {
            self.forget();
        }
        // bring the checkpoint up to the whole lines of `done`
        let new = &prefix[self.text.len()..];
        if !new.is_empty() || self.at.is_none() {
            let mut at = self.at.take().unwrap_or_else(|| Checkpoint {
                doc: Score::new(),
                words: Words::default(),
                pending: None,
                placed: 0,
                state: None,
                outside: String::new(),
            });
            parse_lines(new, self.lines, &mut at.doc, &mut at.words, &mut at.pending).ok()?;
            let outside = outside_bars(&at.doc);
            match &at.state {
                Some(_) if outside != at.outside => return None,
                Some(_) => {}
                None => {
                    // (a document with no bar yet has nothing to place)
                    if at.doc.bars.is_empty() && at.pending.is_none() {
                        at.outside = outside;
                        self.text.push_str(new);
                        self.lines += new.lines().count();
                        self.at = Some(at);
                        return self.after(rest, text);
                    }
                    at.state = Some(PlaceState::new(&at.doc).ok()?);
                    at.outside = outside;
                }
            }
            let n = at.doc.bars.len();
            let state = at.state.as_mut()?;
            place_bars(&mut at.doc, &at.words, state, at.placed..n, usize::MAX).ok()?;
            at.placed = n;
            self.text.push_str(new);
            self.lines += new.lines().count();
            self.at = Some(at);
        }
        self.after(rest, text)
    }

    /// The checkpoint's document with `rest`, a line break and `text` after it.
    fn after(&self, rest: &str, text: &str) -> Option<Result<(), String>> {
        let at = self.at.as_ref()?;
        let state = at.state.as_ref()?;
        let mut doc = at.doc.clone();
        let mut words = at.words.clone();
        let mut pending = at.pending.clone();
        let mut state = state.clone();
        let chunk = format!("{rest}\n{text}");
        if let Err(e) = parse_lines(&chunk, self.lines, &mut doc, &mut words, &mut pending) {
            return Some(Err(format!("{e:#}")));
        }
        if let Some(b) = pending.take() {
            b.close(&mut doc, &mut words);
        }
        if doc.bars.is_empty() {
            return Some(Err("no bars".to_string()));
        }
        if outside_bars(&doc) != at.outside {
            return None;
        }
        let last = doc.bars.len() - 1;
        let n = doc.bars.len();
        let mut warnings = Vec::new();
        let placed = place_bars(&mut doc, &words, &mut state, at.placed..n, last)
            .and_then(|()| finish_place(&mut doc, state, &mut warnings));
        Some(placed.map_err(|e| format!("{e:#}")))
    }
}

fn full(done: &str, text: &str) -> Result<(), String> {
    match compile(&format!("{done}\n{text}")) {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "part V \"Voice\" voice\npart P \"Piano\" piano\n\nkey 0 major\ntime 4/4\nclef V treble\nclef P.1 treble\nclef P.2 bass\n";

    fn say(r: Result<(), String>) -> String {
        match r {
            Ok(()) => "ok".to_string(),
            Err(e) => e,
        }
    }

    /// The checker and `compile` agree on `done` and `text`, and on the answer's being `want`.
    fn agree(c: &mut Checker, done: &str, text: &str, want: &str) {
        let whole = say(full(done, text));
        let got = say(c.check(done, text));
        assert_eq!(got, whole, "{done:?} then {text:?}");
        assert!(
            got.contains(want),
            "{got:?} lacks {want:?} after {done:?} with {text:?}"
        );
    }

    #[test]
    fn a_score_given_a_system_at_a_time_is_answered_as_compile_answers_it() {
        let systems = [
            "bar 1 system\nV: c5/2 d5/2\nP.1: r/1\nP.2: c3/1~\n",
            "bar 2\nV: e5/1\nP.1: g4/4( a4/4 b4/4 c5/4)\nP.2: c3/1\n",
            "bar 3 system\nV: R\nP.1: R\nP.2: R\n",
        ];
        let mut c = Checker::new();
        let mut done = HEAD.to_string();
        for (n, s) in systems.iter().enumerate() {
            agree(&mut c, &done, s, if n == 0 { "never lands" } else { "ok" });
            if n == 0 {
                // a tie that lands where nothing is, a bar that does not add up, a slur that
                // never ends: the same words as compile's, at the same lines
                agree(&mut c, &done, "bar 2\nV: e5/1\nP.1: R\nP.2: d3/1\n", "");
            }
            agree(&mut c, &done, "bar 9\nV: c5/2\nP.1: R\nP.2: R\n", "");
            agree(&mut c, &done, "bar 2\nV: c5/1( d5/1\nP.1: R\nP.2: R\n", "");
            done.push('\n');
            done.push_str(s);
        }
        agree(&mut c, &done, "bar 4\nV: R\nP.1: R\nP.2: R\n", "ok");
        // text that changes what an earlier line was set under (a part added) is compiled whole
        agree(
            &mut c,
            &done,
            "part X \"Extra\"\nbar 4\nV: R\nP.1: R\nP.2: R\n",
            "",
        );
        // an earlier line altered: the checkpoint is left and the whole is compiled
        let altered = done.replace("c5/2 d5/2", "c5/2 e5/2");
        agree(&mut c, &altered, "bar 4\nV: R\nP.1: R\nP.2: R\n", "ok");
        // and the checker goes on from there
        agree(
            &mut c,
            &altered,
            "bar 4\nV: R\nP.1: R\nP.2: R\nbar 5\nV: R\n",
            "",
        );
    }
}
