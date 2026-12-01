# A part in a time of its own: a design question

Not built. This note sets out the choice; it needs a decision before any code.

## What the scores hold

A voice in 2/4 over a piano in 6/8, and the like: 644 bars in 20 of the catalogue's 1,458
scores (0.80% of bars, the largest gap left; it frees few whole scores, being confined to those
twenty).

MuseScore keeps one bar length for the whole score and scales the odd part's notes to it. In
its MusicXML the voice's part says `<time>` 2/4, each note keeps the value printed (`<type>`
quarter), and its `<duration>` is stretched by the ratio of the two bars (a quarter of the 2/4
lasts a dotted quarter of the 6/8), with no `<time-modification>`. Every part's measure is the
same length.

`.fmn` already has a part's own time (`time P 6/8` beside `time 2/4`), but writes it the other
way: each part's bar at its own length (the piano's three quarters under the voice's two), which
is what MusicXML's `<time>` literally says. `readback` rescales such a part to the first part's
bar so the notes sound together. MuseScore's importer does not keep it (every part gets the
longest bar).

So the music can be said; the lock is that a bar compiled from `.fmn` has another length than
its neighbours in a MuseScore file, and cannot be spliced in.

## Options

**A. A scaled own time, said in the header: `time V 2/4 scaled`.** The part prints 2/4 and its
voices are written as 2/4 music (the bar check uses 2/4). The compiler stretches every length of
that part by (the score's bar / the part's bar) and writes MuseScore's shape: `<time>` 2/4,
values as printed, durations scaled, measures all one length. `time P 6/8` without the word
keeps today's meaning.
- For: the bar is spliced as it stands; the `.fmn` reads as the page does; small (the lengths
  are the `/8*2/3` share, applied to a whole part; the bar check and the beams already go by the
  part's own time).
- Against: two ways to say nearly the same thing; `readback` must not rescale a scaled part a
  second time; a reading program that trusts `<type>` over `<duration>` will misplace the notes
  (MuseScore reads its own; Verovio and others would need trying).

**B. Leave the format alone; convert at the splice.** MusicXML to `.fmn` unscales MuseScore's
bar into `time V 2/4`; the compiler writes own-length bars as now; the splice rescales the
durations of the compiled bar to its neighbours'.
- For: no new syntax; one meaning in the format.
- Against: the splice must understand times, not just carry bars; a whole score compiled from
  `.fmn` still comes out in the shape MuseScore's importer does not keep; two conventions live in
  the pipeline, and a mistake between them is silent (every note the wrong length by 3:2).

**C. One convention: a part's own time always compiles to the scaled shape.** `time P 6/8`
keeps its syntax and changes what it writes.
- For: one way, and it is the one the files have; what MuseScore imports and exports.
- Against: changes documented behaviour and its tests (`features.fmn`, `readback`'s rescaling,
  `docs/transcribing.md`); own-length bars, the literal MusicXML, can no longer be written; needs
  a rule for which part's bar is "the score's" (the header's `time`).

**D. Note by note with `*`.** Now that a length can be a share of its value (`c5/4*3/2`), the
converter could write the odd part's notes each with its share. It is refused today: the part's
own time makes its bar two quarters and the scaled notes fill three; without an own time the
part prints the score's. It would need a time that is printed and not counted (`time V 2/4
shown`), and then every note of the part carries `*3/2`: A, said the long way.

## Recommendation

A, with the word chosen to read plainly in the header (`scaled`), because it is the only option
where a single bar compiled alone has the length of its neighbours and the text still reads as
the page. C is where A leads if the own-length shape turns out to have no reader that wants it;
that can be decided later without changing any `.fmn` written under A.

## To settle first

1. Which programs must read the result besides MuseScore (the player's engraver)? Try one
   scaled bar in each before choosing between A and C.
2. Is a whole score compiled from `.fmn` meant to match MuseScore's export (then C or A as the
   converter's default), or only the spliced bar?
3. The ratio is fixed by the two times in force. Where a bar's times change in one part only,
   the scale changes with it: confirm that is what the catalogue's twenty scores do (the scan
   found them by lengths that disagree with values, not by reading each).
