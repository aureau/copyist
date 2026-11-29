//! `cargo run -p fm-vector --example dump -- SCORE.pdf SYSTEM`: everything drawn over a system.

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1]).expect("reading the PDF");
    let s: usize = a[2].parse().expect("a system number");
    print!(
        "{}",
        fm_vector::dump_system(&bytes, s).unwrap_or_else(|e| e)
    );
}
