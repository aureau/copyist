# A part in a time of its own

## Where it stands (1 Dec 2026)

The first version of this note set out four options and recommended A (`time V 2/4 scaled`:
write the part as its own music and stretch every length to the score's bar, "MuseScore's
shape"). A was chosen and built. Checking it against the catalogue showed that **its premise was
wrong**, so it is not on this branch. It is kept, with its tests, on the local branch
`fmn-gaps-scaled` for a decision. What the files do hold needs no new syntax; the rule for reading
them is below ("Decided").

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

## Decided: the rule for reading such a file

The stretched rests are a slip of the export, not a meaning to keep. A conversion from MusicXML
to `.fmn` reads a part that has a time of its own so:

- **A whole bar's rest is `R` in its part's own time, whatever `<duration>` the file gives it.**
  A compiled `R` lasts its own bar; the bar counts as editable, and the rebuilt bar is the part's
  own length, as the notes of the bars around it are. A whole-bar rest's `<duration>` is not
  compared when a rebuilt bar is checked against its original.
- **A plain rest is read at its written value** (`<type>` and dots, and its tuplet's ratio), not
  at its `<duration>`. It is the same slip: the exporter writes a note by its value and a rest
  by the time it takes in MuseScore's stretched bar. Read at their written values, 143 of the 145
  simple bars that hold a stretched rest fill their own time exactly (the other two: a pickup,
  and one bar short for another reason); as the file has them, none does. So the bar needs
  neither `free` nor a share (`r/4*3/2`): those can say the file's lengths literally, and the
  conversion does not use them here.
- **Notes are read as they are**: they are at their written length already.
- This holds only where parts or staves are in times of different lengths at once. Elsewhere a
  length that is not its value's is something else (a tuplet exported without its ratio) and is
  kept, as a share.

With that, no bar is locked by a local time signature (644 bars, 20 scores, were counted so at
first; 199 after the first correction).

`time V 2/4 scaled` (every part's measure one length) is not this: no file here is written that
way. It stays on the local branch `fmn-gaps-scaled`, unmerged, until that is decided.

## Not yet known

- What the player and the engraver make of MuseScore's stretched rests (a bar of 2 3/4
  quarters in 2/4). If they misplace the notes after one, the files want repairing on import,
  whichever option is taken.
- The 29 notes that are not at their written length (twice or three times it) were not looked
  at one by one; `*` writes them.
