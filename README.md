# copyist

Reads the notation back out of an engraved PDF. A PDF that a notation program wrote (MuseScore,
Dorico, Sibelius, Finale, LilyPond) holds every notehead, stem, beam and barline as a glyph or a
line where the engraver put it. copyist reads those, not pixels: a notehead's pitch is its place
on the staff, a note's length is its head, flags or beams and dots, and the words are the PDF's
text. Nothing is guessed from a picture, and a scan is refused as a scan.

It writes the score as `.fmn` (a text format for scores, `docs/transcribing.md`), and every system
it reads is compiled bar by bar before it is kept: a bar whose rhythm does not add up is refused
with where and why, never written wrong. The compiled score comes out as MusicXML. It is Rust with
no server and no model, and builds to WebAssembly to run in a browser.

## What it reads

Notes, chords, rests and two voices to a staff; ties, slurs, tuplets, grace and cue notes;
accidentals, key and time signatures and their changes, clefs; dynamics, hairpins, articulations,
ornaments, fermatas, fingering, pedal, ottavas, tremolos, glissandos, chord symbols, cross-staff
notes; repeats, endings, segno, coda, D.S. and D.C.; the words under the voice, verse by verse.

It needs a SMuFL music font (Bravura, Leland, Petaluma and the like, as MuseScore 4 and Dorico
set). PDFs in older fonts that are not SMuFL (Sibelius's Opus, Finale's Maestro) are refused.

## How well

- Against six PDFs with the MusicXML their program exported beside them, every one of the 607
  staff-bars is read right (each note's pitch, onset and length), and all six read whole.
- Of 102 SMuFL PDFs tried, 34 read whole; the rest are refused at a named bar, most often a bar
  whose notes do not add up or two voices it cannot time.
- A PDF takes 5 to 150 ms natively.

`docs/pdf-import.md` says how it reads and what it refuses.

## Layout

- `crates/fm-vector`: the reader. `fm_vector::read_pdf(bytes)` gives the `.fmn`, the MusicXML and
  notices, or a refusal. Examples: `read_pdf` (a PDF to `.fmn`), `dump` (everything drawn over
  one system, for finding why a bar was refused), `survey`.
- `crates/fm-transcribe`: the `.fmn` compiler, which checks a score bar by bar and writes
  MusicXML.

```
cargo test --workspace
cargo run --release -p fm-vector --example read_pdf -- SCORE.pdf OUT.fmn
```

No PDFs or scores are kept here: the ones it is measured on are copyrighted.

## History

`fm-vector` and `fm-transcribe` were written in [Fermata](https://github.com/imedwei/fermata) and moved here with their
history. `readback`, which the tests and the `read_pdf` example use to read the compiled
MusicXML back, is cut from Fermata's MusicXML reader and its repeat expansion: only what those
checks ask.

## Before this is made public

- Choose a licence (`LICENSE.md`) and take out `publish = false`.
- Fermata then takes both crates from here instead of its own copies.
