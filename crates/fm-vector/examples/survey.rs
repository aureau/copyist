//! `cargo run -p fm-vector --release --example survey -- LIST.txt`: read every PDF named in the
//! list (one path a line) and print one tab-separated line each: path, outcome, why.
fn main() {
    let list = std::fs::read_to_string(std::env::args().nth(1).expect("a list of PDFs")).unwrap();
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(bytes) = std::fs::read(path) else {
            println!("{path}\tunreadable\t");
            continue;
        };
        let t = std::time::Instant::now();
        let out = std::panic::catch_unwind(|| fm_vector::read_pdf(&bytes));
        let ms = t.elapsed().as_millis();
        match out {
            Ok(Ok(r)) => println!(
                "{path}\tread\t{} systems, {} notes, {} syllables, {ms} ms",
                r.systems, r.notes, r.syllables
            ),
            Ok(Err(e)) => println!("{path}\trefused\t{}", e.to_string().replace('\n', " ")),
            Err(_) => println!("{path}\tpanic\t"),
        }
    }
}
