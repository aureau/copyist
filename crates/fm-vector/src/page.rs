//! One PDF page as the reader sees it: the music font's glyphs at their places, the text's letters,
//! and the drawn lines, beams and curves. Coordinates are the page's, y growing downwards.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hayro_interpret::font::{Glyph as PdfGlyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};

use crate::smufl;

/// A music font's glyph: its code point, left edge, right edge, origin height (a notehead's
/// origin is its exact staff place) and size (only ever compared with other glyphs' sizes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub code: u32,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub size: f64,
}

/// A letter of the page's text: its left edge, its advance's end, its baseline and its font size.
/// `run` numbers the text-showing operation it came in (a word never spans two).
#[derive(Clone, Debug)]
pub struct Letter {
    pub ch: char,
    pub x0: f64,
    pub x1: f64,
    pub base: f64,
    pub size: f64,
    pub run: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HLine {
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub w: f64,
}

/// A vertical line: x, top, bottom, width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VLine {
    pub x: f64,
    pub y0: f64,
    pub y1: f64,
    pub w: f64,
}

/// A five-line staff: the heights of its lines, top to bottom, and its left and right ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Staff {
    pub lines: [f64; 5],
    pub left: f64,
    pub right: f64,
    /// Where its lines stop and start again within it (a coda set apart on the line).
    pub breaks: Vec<(f64, f64)>,
}

impl Staff {
    pub fn top(&self) -> f64 {
        self.lines[0]
    }
    pub fn bottom(&self) -> f64 {
        self.lines[4]
    }
    /// The staff space: the distance between two lines.
    pub fn sp(&self) -> f64 {
        (self.lines[4] - self.lines[0]) / 4.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub width: f64,
    pub glyphs: Vec<Glyph>,
    pub letters: Vec<Letter>,
    pub hlines: Vec<HLine>,
    pub vlines: Vec<VLine>,
    /// Filled shapes of straight edges only (beams), as their outline's points.
    pub polys: Vec<Vec<(f64, f64)>>,
    /// Filled shapes with curved edges (ties and slurs), as their bounding boxes.
    pub curves: Vec<Rect>,
    /// Stroked lines neither level nor upright (hairpins, glissandos, a pedal's change), as
    /// (x0, y0, x1, y1, width) with x0 <= x1.
    pub diagonals: Vec<(f64, f64, f64, f64, f64)>,
    /// Guitar chord frames (a grid of strings and frets over the staff), as (x0, y0, x1, y1): their
    /// lines are no stems, their dots no ties, their numbers no fingering.
    pub frames: Vec<(f64, f64, f64, f64)>,
    /// The most common notehead size: a smaller head is a grace note. 0 when the page has no
    /// SMuFL noteheads (no music, or a music font this reader does not know).
    pub size: f64,
}

/// The pages of a PDF, read. An error when the file is not a PDF it can open.
pub fn read_pages(bytes: &[u8]) -> Result<Vec<Page>, String> {
    let pdf = hayro_syntax::Pdf::new(bytes.to_vec())
        .map_err(|e| format!("not a PDF it can open ({e:?})"))?;
    let cache = InterpreterCache::new();
    let mut out = Vec::new();
    for page in pdf.pages().iter() {
        let (w, h) = page.render_dimensions();
        let t = Affine::new(page.initial_transform(true).as_coeffs());
        let mut ctx = Context::new(
            t,
            Rect::new(0.0, 0.0, w as f64, h as f64),
            &cache,
            pdf.xref(),
            InterpreterSettings::default(),
        );
        let mut dev = Collect::default();
        interpret_page(page, &mut ctx, &mut dev);
        out.push(dev.into_page(w as f64));
    }
    Ok(out)
}

#[derive(Default)]
struct Collect {
    glyphs: Vec<Glyph>,
    letters: Vec<Letter>,
    hlines: Vec<HLine>,
    vlines: Vec<VLine>,
    polys: Vec<Vec<(f64, f64)>>,
    curves: Vec<Rect>,
    diagonals: Vec<(f64, f64, f64, f64, f64)>,
    runs: usize,
}

/// How much a transform scales lengths (its area scale's square root).
fn scale_of(t: &Affine) -> f64 {
    t.determinant().abs().sqrt()
}

impl Collect {
    fn into_page(self, width: f64) -> Page {
        let mut counts: HashMap<i64, usize> = HashMap::new();
        for g in self.glyphs.iter().filter(|g| smufl::head(g.code).is_some()) {
            *counts.entry(g.size.round() as i64).or_default() += 1;
        }
        let size = counts
            .into_iter()
            .max_by_key(|&(s, n)| (n, s))
            .map(|(s, _)| s as f64)
            .unwrap_or(0.0);
        // some programs draw a line twice (stroke and outline): once is enough
        let r = |v: f64| (v * 10.0).round() as i64;
        let vset: BTreeSet<(i64, i64, i64, i64)> = self
            .vlines
            .iter()
            .map(|v| (r(v.x), r(v.y0), r(v.y1), r(v.w)))
            .collect();
        // and some draw a barline in pieces, a staff or a gap at a time: pieces that touch, on one
        // x and of one width, are one line
        let mut vlines: Vec<VLine> = Vec::new();
        for (x, y0, y1, w) in vset {
            let v = VLine {
                x: x as f64 / 10.0,
                y0: y0 as f64 / 10.0,
                y1: y1 as f64 / 10.0,
                w: w as f64 / 10.0,
            };
            let joins = vlines.iter_mut().rev().find(|p| {
                (p.x - v.x).abs() < 0.05
                    && (p.w - v.w).abs() < 0.05
                    && v.y0 <= p.y1 + 0.5
                    && v.y0 >= p.y0
            });
            match joins {
                Some(p) => p.y1 = p.y1.max(v.y1),
                None => vlines.push(v),
            }
        }
        // (lengths in points, for a page whose noteheads are their usual size: scaled with them)
        let frames = frames_of(&vlines, if size > 0.0 { size / 20.0 } else { 1.0 });
        Page {
            frames,
            width,
            glyphs: self.glyphs,
            letters: self.letters,
            hlines: self.hlines,
            vlines,
            polys: self.polys,
            curves: self.curves,
            diagonals: self.diagonals,
            size,
        }
    }
}

/// Guitar chord frames: four or more thin upright lines of one length, side by side at an even
/// spacing (the strings). `u` is the page's scale: a point where its noteheads are 20 wide.
fn frames_of(vlines: &[VLine], u: f64) -> Vec<(f64, f64, f64, f64)> {
    let mut by_span: HashMap<(i64, i64), Vec<&VLine>> = HashMap::new();
    for v in vlines
        .iter()
        .filter(|v| v.w < 0.6 * u && v.y1 - v.y0 > 4.0 * u)
    {
        by_span
            .entry(((v.y0 * 2.0).round() as i64, (v.y1 * 2.0).round() as i64))
            .or_default()
            .push(v);
    }
    let mut out = Vec::new();
    for vs in by_span.values_mut() {
        vs.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut run: Vec<&VLine> = Vec::new();
        let mut flush = |run: &mut Vec<&VLine>| {
            if run.len() >= 4 {
                out.push((
                    run[0].x - u,
                    run[0].y0 - u,
                    run.last().unwrap().x + u,
                    run[0].y1 + u,
                ));
            }
            run.clear();
        };
        for v in vs.iter() {
            let even = match run.as_slice() {
                [.., a, b] => ((v.x - b.x) - (b.x - a.x)).abs() < 0.5 * u,
                [b] => v.x - b.x < 8.0 * u,
                [] => true,
            };
            if !even
                || run
                    .last()
                    .is_some_and(|b| v.x - b.x > 8.0 * u || v.x - b.x < u)
            {
                flush(&mut run);
            }
            run.push(v);
        }
        flush(&mut run);
    }
    out
}

impl Page {
    /// The width that parts a stem from a barline: a barline is drawn at least this wide, a stem
    /// thinner. A thirteenth of a staff space, or more where the page's stems (its commonest
    /// upright lines of a stem's length) are drawn that wide or wider.
    pub fn barline_width(&self, sp: f64) -> f64 {
        let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
        // (as long as a stem: a barline drawn staff by staff is as tall as the staff)
        for v in self
            .vlines
            .iter()
            .filter(|v| v.y1 - v.y0 > 2.0 * sp && v.y1 - v.y0 < 3.9 * sp)
        {
            *counts.entry((v.w * 100.0).round() as i64).or_default() += 1;
        }
        let stem = counts
            .iter()
            .max_by_key(|(w, n)| (**n, -**w))
            .map_or(0.0, |(w, _)| *w as f64 / 100.0);
        (0.13 * sp).max(stem + 0.05)
    }

    /// Whether a point stands in a guitar chord frame.
    pub fn in_frame(&self, x: f64, y: f64) -> bool {
        self.frames
            .iter()
            .any(|f| f.0 <= x && x <= f.2 && f.1 <= y && y <= f.3)
    }
}

impl<'a> Device<'a> for Collect {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        let p = props.transform * path.clone();
        match mode {
            DrawMode::Stroke(sp) => {
                let w = sp.line_width as f64 * scale_of(&props.transform);
                let mut last = Point::ZERO;
                for el in p.elements() {
                    match *el {
                        PathEl::MoveTo(a) => last = a,
                        PathEl::LineTo(b) => {
                            let a = last;
                            if (a.y - b.y).abs() < 0.5 {
                                self.hlines.push(HLine {
                                    x0: a.x.min(b.x),
                                    x1: a.x.max(b.x),
                                    y: a.y,
                                    w,
                                });
                            } else if (a.x - b.x).abs() < 0.5 {
                                self.vlines.push(VLine {
                                    x: a.x,
                                    y0: a.y.min(b.y),
                                    y1: a.y.max(b.y),
                                    w,
                                });
                            } else {
                                let (p, q) = if a.x <= b.x { (a, b) } else { (b, a) };
                                self.diagonals.push((p.x, p.y, q.x, q.y, w));
                            }
                            last = b;
                        }
                        PathEl::QuadTo(_, b) | PathEl::CurveTo(_, _, b) => last = b,
                        PathEl::ClosePath => {}
                    }
                }
            }
            DrawMode::Fill(_) | DrawMode::FillAndStroke(..) => {
                let els = p.elements();
                if els
                    .iter()
                    .any(|e| matches!(e, PathEl::CurveTo(..) | PathEl::QuadTo(..)))
                {
                    self.curves.push(p.bounding_box());
                    return;
                }
                let lines = els
                    .iter()
                    .filter(|e| matches!(e, PathEl::LineTo(_)))
                    .count();
                if lines >= 3 {
                    let mut pts = Vec::new();
                    for el in els {
                        match *el {
                            PathEl::MoveTo(a) if pts.is_empty() => pts.push((a.x, a.y)),
                            PathEl::LineTo(b) => pts.push((b.x, b.y)),
                            _ => {}
                        }
                    }
                    self.polys.push(pts);
                }
            }
            DrawMode::Invisible => {}
        }
    }

    // hayro hands a rectangular path over as a rectangle (a horizontal beam, often): it is the
    // path it stands for
    fn draw_rect(&mut self, r: &Rect, props: DrawProps<'a>, mode: &DrawMode) {
        self.draw_path(&r.to_path(0.1), props, mode);
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        self.runs += 1;
        for g in run.glyphs() {
            let t = props.transform * g.transform();
            let chars: Vec<char> = match g.as_unicode() {
                Some(BfString::Char(c)) => vec![c],
                Some(BfString::String(s)) => s.chars().collect(),
                None => continue,
            };
            let Some(&c) = chars.first() else { continue };
            let o = t * Point::ZERO;
            // the glyph space is a thousandth of the font size
            let size = scale_of(&t) * 1000.0;
            let advance = match &**g {
                PdfGlyph::Outline(og) => og.advance_width().map(f64::from),
                PdfGlyph::Type3(t3) => t3.advance_width().map(f64::from),
            };
            if smufl::is_music(c as u32) {
                let x1 = match &**g {
                    PdfGlyph::Outline(og) => (t * og.outline()).bounding_box().x1,
                    _ => advance.map(|a| (t * Point::new(a, 0.0)).x).unwrap_or(o.x),
                };
                self.glyphs.push(Glyph {
                    code: c as u32,
                    x0: o.x,
                    x1,
                    y: o.y,
                    size,
                });
            } else {
                let x1 = advance
                    .map(|a| (t * Point::new(a, 0.0)).x)
                    .unwrap_or(o.x + 0.5 * size);
                for ch in chars {
                    self.letters.push(Letter {
                        ch,
                        x0: o.x,
                        x1,
                        base: o.y,
                        size,
                        run: self.runs,
                    });
                }
            }
        }
    }

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

impl Page {
    /// Five-line staves, top to bottom.
    pub fn staves(&self) -> Vec<Staff> {
        let mut rows: Vec<(f64, Vec<(f64, f64)>)> = Vec::new();
        let mut long: Vec<&HLine> = self
            .hlines
            .iter()
            .filter(|l| l.x1 - l.x0 > 0.07 * self.width)
            .collect();
        long.sort_by(|a, b| a.y.total_cmp(&b.y));
        for l in long {
            let y = (l.y * 10.0).round() / 10.0;
            // one height for a line drawn in pieces
            match rows.last_mut() {
                Some((ry, xs)) if y - *ry < 0.0002 * self.width => xs.push((l.x0, l.x1)),
                _ => rows.push((y, vec![(l.x0, l.x1)])),
            }
        }
        let mut out = Vec::new();
        let mut i = 0;
        while i + 5 <= rows.len() {
            let run = &rows[i..i + 5];
            let gaps: Vec<f64> = (0..4).map(|j| run[j + 1].0 - run[j].0).collect();
            let lo = gaps.iter().cloned().fold(f64::MAX, f64::min);
            let hi = gaps.iter().cloned().fold(f64::MIN, f64::max);
            if lo > 0.0 && lo < 0.03 * self.width && hi - lo < 0.1 * lo {
                let xs = run.iter().flat_map(|(_, xs)| xs.iter());
                let left = xs.clone().map(|x| x.0).fold(f64::MAX, f64::min);
                let right = xs.map(|x| x.1).fold(f64::MIN, f64::max);
                // the top line's pieces, short ones too (a line drawn bar by bar has short bars)
                let mut top: Vec<(f64, f64)> = self
                    .hlines
                    .iter()
                    .filter(|l| (l.y - run[0].0).abs() < 0.15 * lo && l.x1 - l.x0 > 1.0 * lo)
                    .map(|l| (l.x0, l.x1))
                    .collect();
                top.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut breaks = Vec::new();
                let mut reach = f64::MIN;
                for (x0, x1) in top {
                    if reach > f64::MIN && x0 - reach > 2.0 * lo {
                        breaks.push((reach, x0));
                    }
                    reach = reach.max(x1);
                }
                out.push(Staff {
                    lines: [run[0].0, run[1].0, run[2].0, run[3].0, run[4].0],
                    left,
                    right,
                    breaks,
                });
                i += 5;
            } else {
                i += 1;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staff_s_lines_stopped_and_started_again_are_a_break() {
        // a coda set apart on the line: each line drawn from 70 to 150, and again from 170
        let mut hlines = Vec::new();
        for k in 0..5 {
            let y = 100.0 + 3.4 * k as f64;
            hlines.push(HLine {
                x0: 70.0,
                x1: 150.0,
                y,
                w: 0.5,
            });
            hlines.push(HLine {
                x0: 170.0,
                x1: 570.0,
                y,
                w: 0.5,
            });
        }
        let pg = Page {
            width: 600.0,
            hlines,
            ..Page::default()
        };
        let st = pg.staves();
        assert_eq!(st.len(), 1);
        assert_eq!((st[0].left, st[0].right), (70.0, 570.0));
        assert_eq!(st[0].breaks, vec![(150.0, 170.0)]);
    }

    #[test]
    fn a_chord_frame_is_found_on_a_page_drawn_large() {
        // six strings 80 long, 17.5 apart, 2 wide: a frame where noteheads are 100 wide, not
        // where they are 20
        let vlines: Vec<VLine> = (0..6)
            .map(|k| VLine {
                x: 400.0 + 17.5 * k as f64,
                y0: 3000.0,
                y1: 3080.0,
                w: 2.0,
            })
            .collect();
        assert_eq!(frames_of(&vlines, 5.0).len(), 1);
        assert!(frames_of(&vlines, 1.0).is_empty());
    }
}
