# Why copyist is free

## Your PDF already has the music in it

Most sheet music shared today as a PDF was never on paper. MuseScore, Dorico, Sibelius, Finale or
a publisher's engraving system printed it, and the PDF holds the music as the engraver set it:
every notehead a glyph at its exact place, every staff line, stem, beam and barline a drawn line,
every word under the voice as text.

Reading that back is not recognition. A notehead's pitch is where it sits on the staff. A note's
length is its head, its flags or beams and its dots. Nothing has to be guessed from pixels, so
nothing needs a model, a server or a subscription.

Yet the usual way to get such a PDF back into a notation program is to treat it as a photograph:
rasterise it, run optical music recognition on the picture, pay for the privilege, and correct the
guesses by hand. The information was in the file the whole time.

## What we think

- **Reading a modern PDF score should be free.** Free of charge, and free to build on: copyist is
  MIT or Apache-2.0, so any notation program, app or library can include it.
- **It should run where the score is.** copyist is Rust with no network and no model; it builds to
  WebAssembly and reads a PDF in the browser, so the score never leaves the reader's machine.
- **It should be exact, or say it is not.** Every bar copyist gives is compiled and checks out.
  A bar it cannot make add up is not guessed: it is left as a rest, named, and put to a person as
  a question with the readings it could be.
- **It should be measured in the open.** The figures below come from tools in this repository, and
  `docs/quality.md` keeps every set's numbers, how each round of work moved them, and what is known
  and not mended.

## How well it does

Songs engraved with MuseScore, read back, and compared staff by staff and bar by bar with what was
engraved (each note's start, spelled pitch and length):

| | songs | staff bars | read right | left for you to check | read wrong |
| --- | --- | --- | --- | --- | --- |
| **never seen, both sets** | **473** | **82,000** | **98.0%** | **1.4%** | **0.4%** |
| never seen, the newer set | 276 | 50,000 | 97.9% | 1.4% | 0.4% |
| never seen, kept back | 197 | 32,000 | 98.2% | 1.3% | 0.5% |
| the rules were worked out on these | 298 | 51,000 | 98.8% | 1.0% | 0.2% |

Of the bars it gives as read, **99.5% to 99.8% are right**, depending on the set.

On a real library of about 2,800 PDFs, 2,300 are scans (copyist says "a scan" and stops: that is
work for optical recognition). Of the 655 that a program wrote, **583 give a score**: SMuFL fonts
(MuseScore 4, Dorico), the older fonts of Sibelius, Finale, capella, Doremi and LilyPond, and
Musicnotes' glyphs drawn as pictures or bare outlines, which copyist knows by their shapes. The same
song printed in two keys is read twice and compared: across 49 such pairs from Musicnotes, every
compared bar agrees on rhythm, note placement and accidentals.

It is not finished. A bar read wrong that still adds up is not always caught; `docs/quality.md`
lists what is known.

## Try it

[Fermata](https://app.fermatissimo.com) reads a PDF with copyist in your browser: drop a PDF score
on it, answer the few questions it asks about bars it could not read, and play the score back.
Nothing is uploaded.

## Use it

```
cargo add fm-vector
```

```rust
let reading = fm_vector::read_pdf(&std::fs::read("score.pdf")?)?;
std::fs::write("score.musicxml", reading.musicxml)?;
```

Issues and pull requests are welcome, especially a PDF it gets wrong that you are free to share.
