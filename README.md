# copyist

Reads the notation back out of an engraved PDF. A PDF that a notation program wrote (MuseScore,
Dorico, Sibelius, Finale, LilyPond) holds every notehead, stem, beam and barline as a glyph or a
line where the engraver put it. copyist reads those, not pixels: a notehead's pitch is its place
on the staff, a note's length is its head, flags or beams and dots, and the words are the PDF's
text. Nothing is guessed from a picture, and a scan is refused as a scan.

It writes the score as `.fmn` (a text format for scores, `docs/transcribing.md`), and every system
it reads is compiled bar by bar before it is kept. A staff's bar it cannot read (its rhythm does
not add up, or its notes do not stand where the other staves' say they start) is left as a bar's
rest and listed with where and why, for a person or another reader to fill in; past an eighth of
the staves' bars the PDF is refused. The compiled score comes out as MusicXML. It is Rust with
no server and no model, and builds to WebAssembly to run in a browser.

## What it reads

Notes, chords, rests and two voices to a staff; ties, slurs, tuplets, grace and cue notes;
accidentals, key and time signatures and their changes, clefs; dynamics, hairpins, articulations,
ornaments, fermatas, fingering, pedal, ottavas, tremolos, glissandos, chord symbols, cross-staff
notes; repeats, endings, segno, coda, D.S. and D.C.; the words under the voice, verse by verse.

It reads SMuFL music fonts (Bravura, Leland, Petaluma and the like, as MuseScore 4 and Dorico
set) and the older ones of Sibelius (Opus, Helsinki, Inkpen), Finale (Maestro, Petrucci,
Engraver), capella and Doremi, also where a PDF printer has taken the font's name away. A PDF whose
music is drawn as pictures or bare outlines, and LilyPond's and MuseScore 1's fonts, are refused.

## How well

- Measured on generated answer keys (`tools/measure`): songs engraved by MuseScore and read back,
  one staff's bar at a time (each note's start, spelled pitch and length). On 296 songs never
  tuned on and scored once (57,677 staves' bars): 96.9% read right, 1.3% left unread and said so,
  0.9% read wrong; of the bars it gives as read, 99.0% are right. Most of the wrong bars are in
  two scores that leave empty staves out of some systems; without the scores that do, 99.6%.
  On a second kept-back set of 197: 98.1% right, 1.3% unread, 0.5% wrong (99.5% of read bars).
- On a library of 647 engraved PDFs (102 in SMuFL fonts, 545 in older ones), 492 give a score, some
  with bars left unread (LilyPond's and MuseScore 1-2's fonts included). The older fonts have no answer keys: what is measured for
  them is that the same song printed in two keys reads alike.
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
