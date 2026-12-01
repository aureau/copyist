//! A score's bars rewritten: a staff's lines in a bar replaced by others (a person's answer to a
//! reader's question about the bar, or a bar typed in). The text is not compiled here: a rewrite
//! that does not fit (a voice short of its bar, a tie that no longer lands) is for
//! [`crate::compile`] to say.

use anyhow::{bail, Result};

/// One staff's lines for one bar: `staff` as the `.fmn` names it (`P.2`), `bar` the bar's label
/// as its `bar` line has it, `fmn` the lines (`P.2: ...`, `P.2/2: ...`), one a voice.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BarText {
    pub staff: String,
    pub bar: String,
    pub fmn: String,
}

/// Whether `line` is one of `staff`'s voice lines (`staff:` or `staff/2:`), not its words.
fn is_voice_of(line: &str, staff: &str) -> bool {
    let Some(rest) = line.strip_prefix(staff) else {
        return false;
    };
    if let Some(r) = rest.strip_prefix(':') {
        return r.is_empty() || r.starts_with([' ', '\t']);
    }
    match rest.strip_prefix('/') {
        Some(r) => {
            let digits = r.chars().take_while(|c| c.is_ascii_digit()).count();
            digits > 0 && r[digits..].starts_with(':')
        }
        None => false,
    }
}

/// Whether `line` is a staff's voice line at all (`X:`, `P.1/2:`), words and directives aside.
fn is_voice(line: &str) -> bool {
    let Some(colon) = line.find(':') else {
        return false;
    };
    let name = &line[..colon];
    !name.is_empty()
        && !name.contains(char::is_whitespace)
        && is_voice_of(line, name.split('/').next().unwrap_or(name))
}

/// Whether `line` opens bar `bar` (`bar 12`, `bar 12 system`, ...).
fn opens(line: &str, bar: &str) -> bool {
    line.strip_prefix("bar ")
        .and_then(|r| r.strip_prefix(bar))
        .is_some_and(|r| r.is_empty() || r.starts_with([' ', '\t']))
}

/// `fmn` with each of `rewrite`'s staves' lines in its bar replaced by the given lines, in the
/// place the old ones stood (after the bar's other staves' lines where the staff had none). The
/// staff's words and the bar's other lines are kept. Fails where a bar is not in the text or a
/// given line is not one of its staff's.
pub fn replace_bars(fmn: &str, rewrite: &[BarText]) -> Result<String> {
    let crlf = fmn.contains("\r\n");
    let mut lines: Vec<String> = fmn.lines().map(str::to_string).collect();
    for r in rewrite {
        let new: Vec<String> = (r.fmn.lines())
            .map(|l| l.trim_end().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if new.is_empty() {
            bail!("bar {}, {}: no lines to put in", r.bar, r.staff);
        }
        if let Some(bad) = new.iter().find(|l| !is_voice_of(l, &r.staff)) {
            bail!(
                "bar {}, {}: {bad:?} is not a line of {}",
                r.bar,
                r.staff,
                r.staff
            );
        }
        let Some(start) = lines.iter().position(|l| opens(l, &r.bar)) else {
            bail!("the score has no bar {}", r.bar);
        };
        let end = (start + 1..lines.len())
            .find(|&k| lines[k].starts_with("bar "))
            .unwrap_or(lines.len());
        let own: Vec<usize> = (start + 1..end)
            .filter(|&k| is_voice_of(&lines[k], &r.staff))
            .collect();
        let at = match own.first() {
            Some(&k) => k,
            None => (start + 1..end)
                .rev()
                .find(|&k| is_voice(&lines[k]))
                .map_or(start + 1, |k| k + 1),
        };
        for &k in own.iter().rev() {
            lines.remove(k);
        }
        for (n, l) in new.into_iter().enumerate() {
            lines.insert(at + n, l);
        }
    }
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut out = lines.join(nl);
    if fmn.ends_with('\n') {
        out.push_str(nl);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCORE: &str = "title: T\n\npart P \"Piano\" piano\n\nkey 0 major\ntime 4/4\nclef P.1 treble\nclef P.2 bass\n\nbar 1\nP.1: c5/4 d5/4 e5/4 f5/4\nP.1/2: R\nP.2: R\n\nbar 2 system\nP.1: R\nP.2: c3/1\n";

    fn bar(staff: &str, bar: &str, fmn: &str) -> BarText {
        BarText {
            staff: staff.into(),
            bar: bar.into(),
            fmn: fmn.into(),
        }
    }

    #[test]
    fn a_staffs_lines_are_replaced_in_their_place_and_its_other_voices_dropped() {
        let out = replace_bars(SCORE, &[bar("P.1", "1", "P.1: g4/1")]).unwrap();
        assert!(out.contains("bar 1\nP.1: g4/1\nP.2: R\n"), "{out}");
        assert!(!out.contains("P.1/2"));
        // the other bar is untouched
        assert!(out.contains("bar 2 system\nP.1: R\nP.2: c3/1\n"));
        crate::compile(&out).unwrap();
    }

    #[test]
    fn a_bar_with_a_system_mark_takes_two_voices() {
        let out = replace_bars(SCORE, &[bar("P.1", "2", "P.1: c5/2 d5/2\nP.1/2: e4/1")]).unwrap();
        assert!(
            out.contains("bar 2 system\nP.1: c5/2 d5/2\nP.1/2: e4/1\nP.2: c3/1\n"),
            "{out}"
        );
        crate::compile(&out).unwrap();
    }

    #[test]
    fn a_staff_with_no_line_in_the_bar_goes_after_the_others() {
        let text = SCORE.replace("P.2: c3/1\n", "");
        let out = replace_bars(&text, &[bar("P.2", "2", "P.2: c3/2 g2/2")]).unwrap();
        assert!(
            out.ends_with("bar 2 system\nP.1: R\nP.2: c3/2 g2/2\n"),
            "{out}"
        );
    }

    #[test]
    fn words_stay_and_a_staff_named_like_another_is_not_taken_for_it() {
        let text = "part V \"Voice\" voice\npart V2 \"Alto\" voice\n\nbar 1\nV: c5/1\nV lyrics: la\nV2: a4/1\n";
        let out = replace_bars(text, &[bar("V", "1", "V: d5/1")]).unwrap();
        assert_eq!(
            out,
            "part V \"Voice\" voice\npart V2 \"Alto\" voice\n\nbar 1\nV: d5/1\nV lyrics: la\nV2: a4/1\n"
        );
    }

    #[test]
    fn a_missing_bar_or_another_staffs_line_is_refused() {
        assert!(replace_bars(SCORE, &[bar("P.1", "9", "P.1: R")]).is_err());
        assert!(replace_bars(SCORE, &[bar("P.1", "1", "P.2: R")]).is_err());
        assert!(replace_bars(SCORE, &[bar("P.1", "1", "")]).is_err());
        // bar 1 is not bar 10
        assert!(replace_bars(SCORE, &[bar("P.1", "10", "P.1: R")]).is_err());
    }

    #[test]
    fn crlf_text_stays_crlf() {
        let text = SCORE.replace('\n', "\r\n");
        let out = replace_bars(&text, &[bar("P.2", "1", "P.2: c3/1")]).unwrap();
        assert!(out.contains("bar 1\r\nP.1: c5/4 d5/4 e5/4 f5/4\r\nP.1/2: R\r\nP.2: c3/1\r\n"));
        assert!(!out.replace("\r\n", "").contains('\n'));
    }
}
