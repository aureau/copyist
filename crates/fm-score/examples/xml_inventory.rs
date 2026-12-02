//! What the lenient MusicXML reading (`xml::read_lenient`) leaves as gaps in other programs'
//! files: a measure of the typed XML layer.
//!
//!   xml_inventory [--strict-also] DIR_OR_FILE...
//!
//! Reads every `.musicxml` and `.xml` file under the paths (UTF-8, or UTF-16 with its byte
//! order mark) and prints: the files read and refused (with the reasons) and any that panicked;
//! the part-measures in all, with a gap, with a fatal gap; a table of the measures' gaps by what
//! they are (quoted texts and numbers left out), with their instances, part-measures, files and
//! one example (`file part measure-index`), most part-measures first; then the header's gaps the
//! same way. With `--strict-also` it also says how many files the strict `xml::read` accepts.

use fm_score::musicxml::xml::{self, Gap};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn files_under(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        let Ok(rd) = std::fs::read_dir(p) else {
            return;
        };
        let mut es: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        es.sort();
        for e in es {
            files_under(&e, out);
        }
    } else if matches!(
        p.extension().and_then(|e| e.to_str()),
        Some("musicxml" | "xml")
    ) {
        out.push(p.to_path_buf());
    }
}

/// The text of a file: UTF-8 (a byte order mark dropped), or UTF-16 by its mark.
fn text_of(bytes: &[u8]) -> Result<String, String> {
    let utf16 = |be: bool| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| {
                if be {
                    u16::from_be_bytes([c[0], c[1]])
                } else {
                    u16::from_le_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16(&units).map_err(|e| format!("not UTF-16: {e}"))
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => {
            String::from_utf8(rest.to_vec()).map_err(|e| format!("not UTF-8: {e}"))
        }
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8(bytes.to_vec()).map_err(|e| format!("not UTF-8: {e}")),
    }
}

/// A path's element names, their places left out.
fn names(path: &str) -> Vec<&str> {
    path.split('/')
        .map(|s| s.split('[').next().unwrap_or(s))
        .collect()
}

/// A gap's kind, for counting: its what with texts and numbers left out, and where it is.
fn kind_of(g: &Gap) -> String {
    let n = names(&g.path);
    let last = n.last().copied().unwrap_or("");
    let what = g.what.as_str();
    if let Some(e) = what.strip_prefix("element ") {
        let parent = if n.len() >= 2 { n[n.len() - 2] } else { "" };
        return format!("element {e} in {parent}");
    }
    if let Some(t) = what.strip_prefix("text ") {
        let _ = t;
        return format!("text in {last}");
    }
    if let Some(rest) = what.strip_prefix("value ") {
        // (a word is told apart; a number or a long text is not)
        let (v, of) = rest.rsplit_once(" of ").unwrap_or((rest, ""));
        let v = v.trim_matches('"');
        let word = v.len() <= 24 && v.chars().any(|c| c.is_alphabetic());
        let v = if word { format!("{v:?}") } else { "…".into() };
        return format!("value {v} of {of} on {last}");
    }
    if what.starts_with("attribute ") {
        return what.to_owned();
    }
    format!("{what} in {last}")
}

#[derive(Default)]
struct Row {
    instances: usize,
    measures: BTreeSet<(usize, usize, usize)>,
    files: BTreeSet<usize>,
    example: String,
    fatal: usize,
}

fn table(title: &str, rows: &BTreeMap<String, Row>, with_measures: bool) {
    println!("\n#### {title}\n");
    if rows.is_empty() {
        println!("(none)");
        return;
    }
    let mut v: Vec<(&String, &Row)> = rows.iter().collect();
    v.sort_by(|a, b| {
        (b.1.measures.len(), b.1.files.len(), b.1.instances)
            .cmp(&(a.1.measures.len(), a.1.files.len(), a.1.instances))
            .then(a.0.cmp(b.0))
    });
    if with_measures {
        println!("| gap | instances | part-measures | files | fatal | example |");
        println!("|---|---:|---:|---:|---:|---|");
        for (k, r) in v {
            println!(
                "| {} | {} | {} | {} | {} | {} |",
                k.replace('|', "\\|"),
                r.instances,
                r.measures.len(),
                r.files.len(),
                r.fatal,
                r.example
            );
        }
    } else {
        println!("| gap | instances | files | example |");
        println!("|---|---:|---:|---|");
        for (k, r) in v {
            println!(
                "| {} | {} | {} | {} |",
                k.replace('|', "\\|"),
                r.instances,
                r.files.len(),
                r.example
            );
        }
    }
}

fn main() {
    let mut strict_also = false;
    let mut files = Vec::new();
    for a in std::env::args().skip(1) {
        if a == "--strict-also" {
            strict_also = true;
        } else {
            files_under(Path::new(&a), &mut files);
        }
    }
    if files.is_empty() {
        eprintln!("usage: xml_inventory [--strict-also] DIR_OR_FILE...");
        std::process::exit(2);
    }
    let (mut read, mut refused, mut panicked) = (0, Vec::new(), Vec::new());
    let mut differ = Vec::new();
    let (mut total, mut gapped, mut fatal, mut strict_ok) = (0usize, 0usize, 0usize, 0usize);
    let mut fatal_files: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    let mut head_rows: BTreeMap<String, Row> = BTreeMap::new();
    let (mut lenient_time, mut strict_time) = (Duration::ZERO, Duration::ZERO);
    for (fi, f) in files.iter().enumerate() {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = match std::fs::read(f)
            .map_err(|e| e.to_string())
            .and_then(|b| text_of(&b))
        {
            Ok(t) => t,
            Err(e) => {
                refused.push(format!("{name}: {e}"));
                continue;
            }
        };
        let t0 = Instant::now();
        let r = std::panic::catch_unwind(|| xml::read_lenient(&text));
        lenient_time += t0.elapsed();
        if strict_also {
            let t0 = Instant::now();
            let s = xml::read(&text);
            strict_time += t0.elapsed();
            if let Ok(s) = s {
                strict_ok += 1;
                // (what the strict reading reads, the lenient reads the same, with no gap)
                match &r {
                    Ok(Ok(l)) if *l == s => {}
                    Ok(Ok(l)) => {
                        // (where: the first line of the two readings that differs)
                        let (a, b) = (format!("{s:#?}"), format!("{l:#?}"));
                        let at = a
                            .lines()
                            .zip(b.lines())
                            .find(|(x, y)| x != y)
                            .map(|(x, y)| format!("{} / {}", x.trim(), y.trim()))
                            .unwrap_or_default();
                        differ.push(format!("{name}: {at}"));
                    }
                    _ => differ.push(name.clone()),
                }
            }
        }
        let x = match r {
            Err(_) => {
                panicked.push(name);
                continue;
            }
            Ok(Err(u)) => {
                refused.push(format!("{name}: {u}"));
                continue;
            }
            Ok(Ok(x)) => x,
        };
        read += 1;
        for g in &x.header.gaps {
            let r = head_rows.entry(kind_of(g)).or_default();
            r.instances += 1;
            r.files.insert(fi);
            if r.example.is_empty() {
                r.example = name.clone();
            }
        }
        for (pi, p) in x.parts.iter().enumerate() {
            for (bi, m) in p.measures.iter().enumerate() {
                total += 1;
                if !m.gaps.is_empty() {
                    gapped += 1;
                }
                if m.gaps.iter().any(|g| g.fatal) {
                    fatal += 1;
                    *fatal_files.entry(name.clone()).or_default() += 1;
                }
                for g in &m.gaps {
                    let r = rows.entry(kind_of(g)).or_default();
                    r.instances += 1;
                    r.measures.insert((fi, pi, bi));
                    r.files.insert(fi);
                    if g.fatal {
                        r.fatal += 1;
                    }
                    if r.example.is_empty() {
                        r.example = format!("{name} {} {bi}", p.id);
                    }
                }
            }
        }
    }
    let pct = |n: usize| 100.0 * n as f64 / total.max(1) as f64;
    println!(
        "files: {} ({} read, {} refused, {} panicked)",
        files.len(),
        read,
        refused.len(),
        panicked.len()
    );
    for r in &refused {
        println!("  refused: {r}");
    }
    for p in &panicked {
        println!("  panicked: {p}");
    }
    if strict_also {
        println!("strict xml::read accepts: {strict_ok} of {}", files.len());
        println!(
            "  of those, the lenient reading differs on: {}",
            differ.len()
        );
        for d in &differ {
            println!("    {d}");
        }
    }
    println!("part-measures: {total}");
    println!("  with a gap: {gapped} ({:.3}%)", pct(gapped));
    println!("  with a fatal gap: {fatal} ({:.3}%)", pct(fatal));
    for (f, n) in &fatal_files {
        println!("    {f}: {n}");
    }
    println!(
        "time: lenient {:.2}s{}",
        lenient_time.as_secs_f64(),
        if strict_also {
            format!(", strict {:.2}s", strict_time.as_secs_f64())
        } else {
            String::new()
        }
    );
    table("Gaps in measures", &rows, true);
    table("Gaps in the header", &head_rows, false);
}
