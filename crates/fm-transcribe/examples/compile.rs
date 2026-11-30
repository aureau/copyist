//! `cargo run -p fm-transcribe --example compile -- SCORE.fmn [OUT.musicxml]`: compile a `.fmn`
//! score, or say why it does not compile (and exit 1).

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("usage: compile SCORE.fmn [OUT.musicxml]");
        std::process::exit(2);
    }
    let text = std::fs::read_to_string(&a[1]).expect("reading the .fmn");
    match fm_transcribe::compile(&text) {
        Ok(c) => {
            if let Some(out) = a.get(2) {
                std::fs::write(out, &c.musicxml).expect("writing the MusicXML");
            }
            println!("compiled: {} bars, {} notes", c.bars, c.notes);
        }
        Err(e) => {
            println!("does not compile: {e:#}");
            std::process::exit(1);
        }
    }
}
