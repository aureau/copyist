use piano_reader_core::{dto::Binding, import_pdf};
use std::path::PathBuf;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().ok_or("usage: import PDF [--json]")?);
    let json = args.next().is_some_and(|a| a == "--json");
    let bytes = std::fs::read(&path)?;
    let start = Instant::now();
    let (doc, _) = import_pdf(
        &bytes,
        &path.file_name().unwrap_or_default().to_string_lossy(),
        None,
    )?;
    let count = |binding| doc.marks.iter().filter(|m| m.binding == binding).count();
    eprintln!(
        "{} bytes, {} pages, {} measures, {} notes, {} spans, {} steps, {} issues",
        bytes.len(),
        doc.pages.len(),
        doc.measures.len(),
        doc.notes.len(),
        doc.spans.len(),
        doc.steps.len(),
        doc.issues.len()
    );
    eprintln!(
        "exact {}, ambiguous {}, unmatched {}, {:.2?}",
        count(Binding::Exact),
        count(Binding::Ambiguous),
        count(Binding::Unmatched),
        start.elapsed()
    );
    for issue in &doc.issues {
        eprintln!("{:?}: {}", issue.code, issue.message);
    }
    if json {
        serde_json::to_writer(std::io::stdout().lock(), &doc)?;
    }
    Ok(())
}
