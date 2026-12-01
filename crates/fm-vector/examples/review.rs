//! `cargo run -p fm-vector --example review -- SCORE.pdf [--count]`: read a PDF for review and
//! print its questions as JSON (`fm_vector::Review::to_json`, the `.fmn` and MusicXML left out),
//! or with `--count` one line: the PDF's questions, by kind, its latent bars and the time taken.
//! `--svg PAGE X0 Y0 X1 Y1` prints that region of a page (from 0) as SVG instead.

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("usage: review SCORE.pdf [--count | --svg PAGE X0 Y0 X1 Y1]");
        std::process::exit(2);
    }
    let bytes = std::fs::read(&a[1]).expect("reading the PDF");
    if a.get(2).map(String::as_str) == Some("--svg") {
        let n: Vec<f64> = a[3..]
            .iter()
            .map(|x| x.parse().expect("a number"))
            .collect();
        match fm_vector::page_svg(&bytes, n[0] as usize, [n[1], n[2], n[3], n[4]]) {
            Ok(svg) => print!("{svg}"),
            Err(e) => {
                println!("refused: {}", e.why);
                std::process::exit(1);
            }
        }
        return;
    }
    let t = std::time::Instant::now();
    let review = match fm_vector::read_pdf_review(&bytes) {
        Ok(r) => r,
        Err(e) => {
            println!("refused: {}", e.why);
            std::process::exit(1);
        }
    };
    if a.get(2).map(String::as_str) == Some("--count") {
        let mut kinds = std::collections::BTreeMap::new();
        for q in &review.questions {
            *kinds.entry(q.kind.as_str()).or_insert(0) += 1;
        }
        let kinds: Vec<String> = kinds.iter().map(|(k, n)| format!("{k}={n}")).collect();
        let choices: usize = review.questions.iter().map(|q| q.choices.len()).sum();
        let latent: usize = review.latent.iter().map(|q| q.choices.len()).sum();
        println!(
            "questions {}\tunread {}\tlatent {}\tchoices {}\tms {}\t{}\tlatent choices {}",
            review.questions.len(),
            review.reading.unread.len(),
            review.latent.len(),
            choices,
            t.elapsed().as_millis(),
            kinds.join(" "),
            latent
        );
        return;
    }
    let qs: Vec<String> = review.questions.iter().map(|q| q.to_json()).collect();
    let latent: Vec<String> = review.latent.iter().map(|q| q.to_json()).collect();
    println!(
        "{{\"questions\":[\n{}\n],\n\"latent\":[\n{}\n]}}",
        qs.join(",\n"),
        latent.join(",\n")
    );
}
