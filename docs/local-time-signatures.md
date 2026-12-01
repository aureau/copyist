# A part in a time of its own

## Where it stands (1 Dec 2026)

The first version of this note set out four options and recommended A (`time V 2/4 scaled`:
write the part as its own music and stretch every length to the score's bar, "MuseScore's
shape"). A was chosen and built. Checking it against the catalogue showed that **its premise was
wrong**, so it is not on this branch. It is kept, with its tests, on the local branch
`fmn-gaps-scaled` for a decision.

## What the scores hold

A voice in 2/4 over a piano in 6/8, and the like: 644 bars in 20 of the catalogue's 1,458
scores.

The scan that found them, and this note's first version, took MuseScore to keep one bar length
and scale the odd part's notes to it. It does not. In those 644 bars:

- **Notes keep their written length.** Of 12,816 notes, 12,787 last exactly what their value
  says. Each part's bar is its own length: the voice's two quarters beside the piano's three.
  This is what `.fmn`'s own time (`time P 6/8` beside `time 2/4`, no new word) has always
  compiled to.
- **Rests are stretched, some of them.** 502 plain rests last 3/2 or 2/3 of their value, and
  202 whole-bar rests (`<rest measure="yes"/>`) last the other part's bar, not their own. A
  part's bar that holds such a rest is then neither its own length nor the score's (a quarter
  rest of 3/2, an eighth rest of 3/2 and an eighth note make 2 3/4 quarters of a 2/4 bar). It
  is a slip of MuseScore's exporter: it writes notes by their value and rests by the time they
  take in its stretched bar.

How it was checked: `localtime.py` (every staff's lengths against its values, bar by bar) and
`lt_roundtrip.py` (the odd part of three scores written as `.fmn` and compiled, each bar's notes
compared with MuseScore's), both beside the scan's scripts. In the three scores, 197 of the odd
parts' bars compile to MuseScore's notes exactly (135 as they stand, 62 with a stretched rest
written as a share of its value, `r/4*3/2`, in a `free` bar); no bar differs in a note; 141
differ in one thing only, the whole bar's rest that MuseScore stretched. (Only bars of single
notes and rests in one voice were rebuilt; bars with chords, tuplets or grace notes were left
out of the comparison.)

## What that means

- A bar of such a score **was already expressible** in most cases, and the scan's 644 locked
  bars were mostly not locked. Counted again with that known: 199 bars in 13 scores are, each
  for a stretched whole-bar rest.
- **`scaled` would not match these files.** It writes every part's measure at one length; the
  files have each part's at its own. A bar compiled with it and spliced in would be the one bar
  of the score written the other way.
- What is left is small and of one kind: `R` lasts its own bar, and MuseScore's stretched one
  lasts another's.

## Options now

1. **Let `R` take a share: `R*3/2`.** The whole bar's rest with the length the file gives it.
   Closes the last 199 bars literally. Small, but it writes down an exporter's slip, and a
   `free` bar's rule (a resting voice lasts what the others do) would need an exception for it.
2. **Leave it, and let the splice normalise.** A compiled `R` is the part's own bar long, which
   is what the notes around it say; the stretched length in the file is wrong, not a meaning to
   keep. The 199 bars then count as editable, the rebuilt bar being more right than the
   original. Needs only an agreement that a whole-bar rest's `<duration>` is not compared.
3. **`scaled` as well, for scores written that way.** No file here is. Merge `fmn-gaps-scaled`
   only if some program's export, or the player, turns out to want one bar length for all parts.

Recommended: 2, and leave 3 unmerged until something needs it.

## Not yet known

- What the player and the engraver make of MuseScore's stretched rests (a bar of 2 3/4
  quarters in 2/4). If they misplace the notes after one, the files want repairing on import,
  whichever option is taken.
- The 29 notes that are not at their written length (twice or three times it) were not looked
  at one by one; `*` writes them.
