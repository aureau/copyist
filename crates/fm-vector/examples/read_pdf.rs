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
            // the bars in the order they play, runs written as from-to
            let score = fm_musicxml::parse_str(&r.musicxml).expect("its own MusicXML reads");
            let labels: Vec<String> = score.bars.iter().map(|b| b.label.clone()).collect();
            match score.playback_order() {
                Ok(order) => {
                    let mut runs: Vec<(usize, usize)> = Vec::new();
                    for &i in order.as_slice() {
                        match runs.last_mut() {
                            Some(run) if run.1 + 1 == i => run.1 = i,
                            _ => runs.push((i, i)),
                        }
                    }
                    let text: Vec<String> = runs
                        .iter()
                        .map(|&(a, b)| {
                            if a == b {
                                labels[a].clone()
                            } else {
                                format!("{}-{}", labels[a], labels[b])
                            }
                        })
                        .collect();
                    println!("plays: {} ({} bars)", text.join(", "), order.len());
                }
                Err(e) => println!("plays: no order ({e:?})"),
            }
        }
        Err(e) => {
            println!("refused after {:?}: {e}", t.elapsed());
            std::process::exit(1);
        }
    }
}
