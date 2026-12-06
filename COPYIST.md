# copyist

Reads the notation back out of an engraved PDF. A PDF that a notation program wrote (MuseScore,
Dorico, Sibelius, Finale, LilyPond) holds every notehead, stem, beam and barline as a glyph or a
line where the engraver put it. copyist reads those, not pixels: a notehead's pitch is its place
on the staff, a note's length is its head, flags or beams and dots, and the words are the PDF's
text. Nothing is guessed from a picture, and a scan is refused as a scan.

**Reading a modern PDF score should be free.** copyist is MIT or Apache-2.0, runs where the score
is, and says so when it is not sure. [WHY.md](WHY.md) says why, with the numbers; try it in
[Fermata](https://app.fermatissimo.com), which reads a PDF with it in your browser.

It writes the score as `.fmn` (a text format for scores, `docs/transcribing.md`), and every system
it reads is compiled bar by bar before it is kept. A staff's bar it cannot read (its rhythm does
not add up, or its notes do not stand where the other staves' say they start) is left as a bar's
rest and listed with where and why. The plain read refuses a PDF where more than an eighth of
the staves' bars are left so; the review read never does, and puts each such bar to a person with
the readings it could make of it. The compiled score comes out as MusicXML. It is Rust with no
server and no model, and builds to WebAssembly to run in a browser.

## What it reads

Notes, chords, rests and two voices to a staff; ties, slurs, tuplets, grace and cue notes;
accidentals, key and time signatures and their changes, clefs; dynamics, hairpins, articulations,
ornaments, fermatas, fingering, pedal, ottavas, tremolos, glissandos, arpeggios, chord symbols,
cross-staff notes; repeats, endings, segno, coda, D.S. and D.C.; bars that run on over a system's
end; systems that leave empty staves out; the words under the voice, verse by verse.

It reads SMuFL music fonts (Bravura, Leland, Petaluma and the like, as MuseScore 4 and Dorico
set), LilyPond's and MuseScore 1's, and the older ones of Sibelius (Opus, Helsinki, Inkpen),
Finale (Maestro, Petrucci, Engraver), capella and Doremi, also where a PDF printer has taken the
font's name away, and Musicnotes' glyphs drawn as pictures or as bare outlines, known by their
shapes.

## How well

Measured by engraving songs with MuseScore, reading the PDFs back and comparing each staff's bar
with what was engraved (each note's start, spelled pitch and length). A staff bar is one bar of one
staff, so a bar of a song for voice and piano is three. The first row combines the two sets of
ordinary songs it never saw, each weighted by its staff bars:

| | songs | staff bars | read right | left for you to check | read wrong | of the bars it gives as read, right |
| --- | --- | --- | --- | --- | --- | --- |
| **never seen, fresh2 and kept back together** | **473** | **82,000** | **98.0%** | **1.4%** | **0.4%** | |
| never seen (fresh2) | 276 | 49,748 | 97.9% | 1.4% | 0.4% | 99.6% |
| never seen (kept back) | 197 | 32,267 | 98.2% | 1.3% | 0.5% | 99.5% |
| never seen, many hiding empty staves (fresh) | 296 | 57,677 | 96.7% | 2.0% | 0.5% | 99.5% |
| the rules were worked out on these | 298 | 51,160 | 98.8% | 1.0% | 0.2% | 99.8% |

- On 17 real library PDFs with their own MusicXML (Dorico, capella, web exports) it does worse:
  two are refused and one capella score reads a bar too many, which puts its later bars out of
  line. Of the other 14, 99.6% of the bars read are right.
- In a real library of about 2,800 PDFs, most are scans, which it says and stops. Of the 655 a
  program wrote, 583 give a score; `docs/quality.md` lists why the other 72 do not.
- A typical song read for review raises 0 to 2 questions.

`docs/quality.md` has how this is measured, every set's figures, how each round of work moved
them, and what is known and not mended. `docs/pdf-import.md` says how it reads and what it
refuses.

## Layout

- `crates/fm-vector`: the reader.
  - `read_pdf(bytes)`: the `.fmn`, the MusicXML, the unread bars and notices, or a refusal.
  - `read_pdf_review(bytes)`: also the questions for a person, with the candidate readings of
    each bar as bar rewrites that compile, where each bar and note is on the page, and the
    readings to offer for a bar a person flags.
  - `page_svg(bytes, page, region)`: a part of a page drawn from the PDF's own outlines, lines
    and shapes, to show a bar beside its question.
  - Feature `serde` (off by default): Serialize and Deserialize on the review's types.
  - Examples: `read_pdf` (a PDF to `.fmn`), `review` (a PDF's questions as JSON, or a page part
    as SVG), `dump` (everything drawn over one system), `fontdump`, `survey`.
- `crates/fm-transcribe`: the `.fmn` compiler, which checks a score bar by bar and writes
  MusicXML; `replace_bars` puts a person's answer in.
- `tools/measure`: the measure (`measure.py`), its counts of wrong and unread bars, the two-key
  comparison and the engraving styles. `tools/validate`: the MusicXML checked against the schema
  and round-tripped through MuseScore.

```
cargo add fm-vector
```

```rust
let reading = fm_vector::read_pdf(&std::fs::read("score.pdf")?)?;
std::fs::write("score.musicxml", reading.musicxml)?;
```

```
cargo test --workspace
cargo run --release -p fm-vector --example read_pdf -- SCORE.pdf OUT.fmn
cargo run --release -p fm-vector --example review -- SCORE.pdf --count
```

No PDFs or scores are kept here but one small test PDF engraved from the repo's own `.fmn`: the
ones it is measured on are copyrighted.

## History

`fm-vector` and `fm-transcribe` were written in Fermata, a score player, and moved here with their
history. `readback`, which the tests and the `read_pdf` example use to read the compiled
MusicXML back, is cut from Fermata's MusicXML reader and its repeat expansion: only what those
checks ask.

## Licence

MIT or Apache-2.0, at your option (`LICENSE.md`). Issues and pull requests are welcome, especially
a PDF it gets wrong that you are free to share.
