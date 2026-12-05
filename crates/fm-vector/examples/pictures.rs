//! `cargo run -p fm-vector --example pictures -- SCORE.pdf [N]`: the images a PDF draws, told
//! apart by their ink: how often each is drawn, its size in pixels and in points, and the N most
//! drawn as text art (`#` inked). For finding out what a program that prints its music font's
//! glyphs as pictures draws.

use std::collections::BTreeMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("usage: pictures SCORE.pdf [N]");
    let n: usize = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(20);
    let pages = fm_vector::pictures_of(&std::fs::read(path).unwrap()).unwrap();
    // by pixels: how often, and the size in points of the first
    type Pixels = (usize, usize, Vec<bool>);
    let mut seen: BTreeMap<Pixels, (usize, f64, f64)> = BTreeMap::new();
    let mut total = 0;
    // TSV=1: each distinct picture as one line, for clustering (`tsv`)
    if std::env::var_os("TSV").is_some() {
        return tsv(&pages);
    }
    for (_, _, pg) in &pages {
        for p in pg {
            total += 1;
            let e = seen
                .entry((p.w, p.h, p.ink.clone()))
                .or_insert((0, p.x1 - p.x0, p.y1 - p.y0));
            e.0 += 1;
        }
    }
    println!(
        "{total} pictures, {} distinct, {} pages",
        seen.len(),
        pages.len()
    );
    let mut by: Vec<_> = seen.into_iter().collect();
    by.sort_by_key(|(_, (k, _, _))| std::cmp::Reverse(*k));
    // (drawn a pixel to a character, every `step`th row and column of the inked box)
    let step: usize = std::env::var("STEP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    for ((w, h, ink), (k, pw, ph)) in by.iter().take(n) {
        let inked = |r: usize, c: usize| ink[r * w + c];
        let rows: Vec<usize> = (0..*h).filter(|&r| (0..*w).any(|c| inked(r, c))).collect();
        let cols: Vec<usize> = (0..*w).filter(|&c| (0..*h).any(|r| inked(r, c))).collect();
        let (Some(&r0), Some(&r1), Some(&c0), Some(&c1)) =
            (rows.first(), rows.last(), cols.first(), cols.last())
        else {
            println!(
                "
{k}x  {w}x{h} px: no ink"
            );
            continue;
        };
        let (sx, sy) = (pw / *w as f64, ph / *h as f64);
        println!(
            "
{k}x  {w}x{h} px  {pw:.2}x{ph:.2} pt  ink {}x{} px = {:.2}x{:.2} pt at ({c0},{r0})",
            c1 - c0 + 1,
            r1 - r0 + 1,
            (c1 - c0 + 1) as f64 * sx,
            (r1 - r0 + 1) as f64 * sy
        );
        if (r1 - r0) / step > 60 {
            continue;
        }
        for r in (r0..=r1).step_by(step) {
            let row: String = (c0..=c1)
                .step_by(step)
                .map(|c| if inked(r, c) { '#' } else { '.' })
                .collect();
            println!("  {row}");
        }
    }
}

/// Each distinct picture of the PDF: how often, the staff space, its inked box in staff spaces,
/// and that box resampled to 16 by 16 (a cell inked where most of it is), as 64 hex digits.
fn tsv(pages: &[fm_vector::PicturePage]) {
    type Seen = (usize, f64, String, Vec<String>);
    let mut seen: BTreeMap<(usize, usize, Vec<bool>), Seen> = BTreeMap::new();
    for (sp, staves, pg) in pages {
        for p in pg {
            // (by the nearest staff's space, as the reader measures it)
            let sp = fm_vector::picture_shape(p, 1.0)
                .and_then(|s| {
                    let mid = (s.at.1 + s.at.3) / 2.0;
                    staves
                        .iter()
                        .min_by(|a, b| (a[2] - mid).abs().total_cmp(&(b[2] - mid).abs()))
                        .map(|st| (st[4] - st[0]) / 4.0)
                })
                .unwrap_or(*sp);
            let e = seen
                .entry((p.w, p.h, p.ink.clone()))
                .or_insert_with(|| (0, sp, describe(p, sp), Vec::new()));
            e.0 += 1;
            if e.3.len() < 6 {
                e.3.push(placed(p, sp, staves));
            }
        }
    }
    for (_, (k, sp, d, at)) in seen {
        println!("{k}	{sp:.3}	{d}	{}", at.join(" "));
    }
}

/// Where a picture's ink stands by the nearest staff, in staff spaces down from its top line:
/// `top..bottom@x`, x from the staff's left in staff spaces (none: `-`).
fn placed(p: &fm_vector::Picture, sp: f64, staves: &[[f64; 5]]) -> String {
    let inked = |r: usize, c: usize| p.ink[r * p.w + c];
    let rows: Vec<usize> = (0..p.h)
        .filter(|&r| (0..p.w).any(|c| inked(r, c)))
        .collect();
    let (Some(&r0), Some(&r1)) = (rows.first(), rows.last()) else {
        return "-".into();
    };
    let sy = (p.y1 - p.y0) / p.h as f64;
    let (t, b) = (p.y0 + r0 as f64 * sy, p.y0 + (r1 + 1) as f64 * sy);
    let mid = (t + b) / 2.0;
    let Some(st) = staves
        .iter()
        .min_by(|a, b| (a[2] - mid).abs().total_cmp(&(b[2] - mid).abs()))
    else {
        return "-".into();
    };
    if sp <= 0.0 {
        return "-".into();
    }
    format!("{:.2}..{:.2}", (t - st[0]) / sp, (b - st[0]) / sp)
}

fn describe(p: &fm_vector::Picture, sp: f64) -> String {
    let Some(s) = fm_vector::picture_shape(p, sp) else {
        return "0	0	0	0	".into();
    };
    let px = |a: f64, b: f64, n: usize, d: f64| ((b - a) / d * n as f64).round() as usize;
    format!(
        "{:.3}	{:.3}	{:.3}	{}x{}	{}",
        s.w,
        s.h,
        s.fill,
        px(s.at.0, s.at.2, p.w, p.x1 - p.x0),
        px(s.at.1, s.at.3, p.h, p.y1 - p.y0),
        s.hex()
    )
}
