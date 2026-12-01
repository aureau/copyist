//! `cargo run --release -p fm-transcribe --features keep --example same -- LIST`: compile every
//! `.fmn` named in LIST (a path a line) and print, for each, its path and the hash of what came
//! of it (the MusicXML with the counts and warnings, or the refusal's words). `tools/same`
//! compares the lines with those of the compiler before a change.

fn main() {
    let list = std::env::args().nth(1).expect("usage: same LIST");
    let list = std::fs::read_to_string(list).expect("reading the list");
    let mut out = String::new();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let text = std::fs::read_to_string(path).expect("reading a .fmn");
        let made = fm_transcribe::compile(&text);
        let what = fm_transcribe::keep::outcome(&made);
        out.push_str(&format!(
            "{path}\t{}\n",
            fm_transcribe::keep::hash(&[&what])
        ));
    }
    print!("{out}");
}
