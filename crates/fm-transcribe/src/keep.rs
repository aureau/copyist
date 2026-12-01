//! With the feature `keep` and `FMN_SAME` naming a folder, what the compiler is asked and what
//! it answers is recorded there (`tools/same`): every text given to [`compile`](crate::compile)
//! with its MusicXML, counts and warnings or its refusal, and every question put to a
//! [`Checker`](crate::Checker) with its answer. Two builds of the compiler that leave the same
//! records after the same tests compile the same.
//!
//! A text is kept under its own hash (`c-HASH.fmn`), so a test that runs on another thread or
//! in another order leaves the same folder. What came of each is a line of `keep-PID.tsv`:
//! `c` or `k`, the text's hash, the outcome's hash. A checker's questions are many and long
//! (a score again for each of its systems), so only their hashes are kept.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::Compiled;

/// 128 bits of FNV-1a, as hex: two runs from different starts.
pub fn hash(parts: &[&str]) -> String {
    let mut a: u64 = 0xcbf2_9ce4_8422_2325;
    let mut b: u64 = 0x8422_2325_cbf2_9ce4;
    for p in parts {
        for &byte in p.as_bytes().iter().chain(&[0xff]) {
            a = (a ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            b = (b ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            b = b.rotate_left(29);
        }
    }
    format!("{a:016x}{b:016x}")
}

/// What `compile` answered, as one text: the counts, the warnings and the MusicXML, or the
/// refusal's words.
pub fn outcome(made: &anyhow::Result<Compiled>) -> String {
    match made {
        Ok(c) => {
            let mut s = format!("ok {} {} {}\n", c.bars, c.notes, c.syllables);
            for w in &c.warnings {
                s.push_str("warning: ");
                s.push_str(w);
                s.push('\n');
            }
            s.push('\n');
            s.push_str(&c.musicxml);
            s
        }
        Err(e) => format!("refused: {e:#}"),
    }
}

fn dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("FMN_SAME").map(PathBuf::from))
        .as_ref()
}

fn line(kind: &str, text: &str, out: &str) {
    static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
    let Some(dir) = dir() else { return };
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if log.is_none() {
        let name = dir.join(format!("keep-{}.tsv", std::process::id()));
        *log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(name)
            .ok();
    }
    if let Some(f) = log.as_mut() {
        let _ = writeln!(f, "{kind}\t{text}\t{out}");
    }
}

pub(crate) fn compiled(text: &str, made: &anyhow::Result<Compiled>) {
    let Some(dir) = dir() else { return };
    let h = hash(&[text]);
    let name = dir.join(format!("c-{h}.fmn"));
    if !name.exists() {
        let _ = std::fs::write(name, text);
    }
    line("c", &h, &hash(&[&outcome(made)]));
}

pub(crate) fn checked(done: &str, text: &str, answer: &Result<(), String>) {
    if dir().is_none() {
        return;
    }
    let out = match answer {
        Ok(()) => "ok".to_string(),
        Err(e) => format!("refused: {e}"),
    };
    line("k", &hash(&[done, text]), &hash(&[&out]));
}
