//! `cargo run -p fm-vector --example read_pdf -- SCORE.pdf OUT.fmn [OUT.musicxml]`: read a PDF
//! from its vectors and write the .fmn (and the MusicXML), or say why it cannot be read.

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 3 {
        eprintln!("usage: read_pdf SCORE.pdf OUT.fmn [OUT.musicxml]");
        std::process::exit(2);
    }
    let bytes = std::fs::read(&a[1]).expect("reading the PDF");
    if a[2] == "--layout" {
        print!(
            "{}",
            fm_vector::describe_layout(&bytes).unwrap_or_else(|e| e)
        );
        return;
    }
    let t = std::time::Instant::now();
    match fm_vector::read_pdf(&bytes) {
        Ok(r) => {
            std::fs::write(&a[2], &r.fmn).expect("writing the .fmn");
            if let Some(x) = a.get(3) {
                std::fs::write(x, &r.musicxml).expect("writing the MusicXML");
            }
            println!(
                "read in {:?}: {} systems, {} bars, {} notes, {} syllables",
                t.elapsed(),
                r.systems,
                r.bars,
                r.notes,
                r.syllables
            );
            for n in r.notices {
                println!("notice: {n}");
            }
        }
        Err(e) => {
            println!("refused after {:?}: {e}", t.elapsed());
            std::process::exit(1);
        }
    }
}
