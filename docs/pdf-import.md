# PDF import: a notation program's PDF read from its vectors

Built 2026-11-29: `crates/fm-vector` (the reader), `apps/fermata-pdf` (it
behind wasm-bindgen), `apps/fermata-web/pdf/worker.js` and
`apps/fermata-web/src/pdf.rs` (the web app's side). It runs in the
browser, on the reader's machine: no server, no model, nothing uploaded.

## What it is for

Most sheet music sold or shared today as a PDF was not scanned: MuseScore,
Dorico, Sibelius or Finale printed it. Such a PDF holds the music as the
engraver set it. Every notehead, rest, clef, accidental, flag and dot is a
glyph of a SMuFL music font at its exact place. Every staff line, stem,
barline and beam is a drawn line or shape. The words are text. Read from
there, a notehead's pitch is its place on the staff and a note's length is
its head plus its flags or beams and dots: nothing is guessed from a
picture. A scan goes to `docs/scan-import.md` instead; this reader says
"a scan" and stops.

Measured on two such PDFs (an easy-piano song from MuseScore, 13 systems;
a voice-and-piano song in 2/4 and 3/4 with hidden rests, 9 systems): both
read whole. The notes match the reviewed transcription of the first in
468 of 469 notes, as the Python reader it was ported from did, and the
words match that reader's token for token. Reading takes 5 to 25 ms a PDF
natively.

## How it reads

`fm_vector::read_pdf(bytes) -> Result<Reading, Refusal>`:

1. **Pages** (`page.rs`): hayro (pure Rust) interprets each page into a
   `Device` that keeps music glyphs (code points in the Private Use Area,
   E000 to F8FF, are SMuFL), the text's letters, stroked lines (horizontal
   and vertical), filled straight-edged shapes (beams; hayro hands a
   rectangular one over as a rectangle) and curved fills (ties, slurs).
   A barline drawn a staff at a time is joined into one line.
2. **Layout** (`layout.rs`): five evenly spaced long lines are a staff;
   staves a vertical line joins are a system. In the fullest system, staves
   joined by barlines are a piano's (the last two of a group), and a staff
   with words under it is a voice. The title is the largest line of text on
   the first page; the composer a right-aligned line under it.
3. **Bars** (`staff.rs`, `read.rs`): per system and staff, heads hang from
   stems; a stem's flags or crossing beams give its length; rests, dots,
   accidentals, ties, slurs, dynamics, fermatas and articulations are
   placed. Two voices on a staff split by stem direction; a voice whose
   rests the program hid is timed by the other voice's notes and padded with
   blank time. Key, time and clef come from each system's start.
4. **Words** (`words.rs`, `lyrics.rs`): letters become words (some
   programs show every letter on its own, some a whole line in one string
   placed a syllable at a time), lines under a voice's staff become verse
   lines, and hyphens and extender lines drawn after a syllable say whether
   the word goes on or the syllable is held. Syllables are matched to the
   sung notes in order by where they stand. A song with no voice part (easy
   piano) takes the words between the piano's staves when most systems have
   them.
5. **Jumps and endings** (`jumps.rs`): over each system's top staff, the
   segno and coda signs (glyphs, often of the font's text companion) are
   put on the bar they open; "To Coda", "Fine", "D.S. al Coda", "D.C. al
   Fine" and their kind on the bar whose barline they end at; an ending's
   number ("1.", "1, 2") with the bracket line over it on the bars under
   that line. The coda sign printed beside "To Coda" is that jump's. On the
   easy-piano song (a segno, To Coda, endings 1, 2 and 3, D.S. al Coda, a
   coda with its own endings) the score plays as written: 1-50, 21-50,
   21-49, 51, 21-34, 52-62, 55-61, 63-64.
6. **Out**: the bars are written as `.fmn` (`docs/transcribing.md`) and
   compiled by `fm_transcribe` system after system, so what comes out
   always opens; a system's words that do not fit are left out with a
   notice, and its notes are kept.

Besides the notes it reads (`marks.rs`, `staff.rs`): tuplets (the number,
as digits of the music font or of the text, over a bracket or a beam;
nested ones too), grace notes and acciaccaturas (heads smaller than the
staff's own; small notes the bar needs the time of are cue notes and
played), the ornaments (trill, turn, mordent, prall, arpeggio, breath; small notes
after a bar's last note, that no other reading takes, are its closing
grace notes, written `ga:`),
x noteheads (written `-head:x`), tremolos (strokes across one stem, or between two notes' stems or whole
notes' heads, each note then sounding half its length), hairpins (over
systems too), words above and below the
staves, a tempo mark with its metronome note, rehearsal marks (boxed
words), chord symbols (guitar frames are passed over), the pedal (signs
and brackets), ottava lines, glissandos, fingering, clef changes inside a
system, cross-staff notes (beamed with the part's other staff) and
endings whose bracket runs on into the next system. In a staff of two
voices it tries which voice each rest and stemless note is of until both
fill the bar; a whole rest beside or over notes is the other voice resting,
and a voice that enters late under a long note may end with the bar. Heads
of two kinds on one stem (a half note and a quarter) are two notes, and a
whole note beside a stem is not on it.
A multi-bar rest (the thick bar on the middle line, its count in digits
beside it) is that many bars' rests. A bar shorter than its time with no
time signature (a 2/4 bar in 4/4) is taken as short where every staff with
notes falls short of the time by the same length, their voices starting
together.

**Older fonts** (`legacy.rs`, `shapes.rs`). The music fonts before SMuFL
are read as SMuFL: Sibelius's (Opus, Helsinki, Inkpen, Reprise and their
Special and Text companions), Finale's (Maestro, Petrucci, Engraver),
capella's and Doremi. Most share the layout of Adobe's Sonata for what
every score has (a black notehead at 0xCF, `&` and `?` the clefs, `j` and
`J` the flags). A font is known by its name; where a PDF printer took the
name away ("Microsoft Print to PDF" calls every font CIDFont+F1) or the
font is a Type 1 with no name to be had, by what it sets (a font a good
part of whose glyphs are noteheads), and where its codes say nothing, by
its glyphs' outlines. Each glyph is given the SMuFL code point the rest of
the reader knows, moved where its origin differs (a flag's is a space
inside the stem's end). A dot is an augmentation dot beside a notehead and
a staccato dot over or under one. A 32nd is a 16th's flag with one added.

**Read in part.** A staff's bar that cannot be read (its voices do not add
up however its rests are given out, a notehead has no stem, the compiler
will not have it) is left as a bar's rest and listed in `Reading::unread`
with its bar, staff and why, and the rest of the score is kept. Past an
eighth of the staves' bars the PDF is refused for the first of them
(`read_pdf_leaving` sets the share; 0 refuses at the first). Hairpins and
ottava lines that pair with nothing are left out a system at a time, and a
dynamic the format has not is left out, each with a notice.

**Checked by columns** (`columns.rs`). An engraver sets notes that sound
together one above the other across all the staves of a system, and what
starts later further right. Each bar's starts as read are held against
where its notes stand: a staff whose reading contradicts what the others
agree on is timed again by their columns where one reading fits, else left
unread. This is what catches a bar filled with blank time that was not
there.

**A voice between the staves** (`passing.rs`, `between.rs`). A piano's
line often passes from one staff to the other with no beam joining them and
no rest printed where it left: each staff alone then has a gap. The notes
and rests of both staves, taken in the order they stand, are read as one
line where they follow one another and fill the bar, what each staff has
besides is whole voices, and every such chain gives the same starts. A
tuplet whose members stand on both staves (a rest above, two beamed eighths
below) is found the same way, and taken only where it is the one reading.

**Doubt** (`doubt.rs`). A bar that reads but leaves something on the page
unexplained is left unread and said so: an accidental or a dot by its notes
that none of them took, dots beside two voices' notes that fit no choice of
them, a tie out of a bar that was not read onto a place with an accidental,
a tuplet's number no notes were given to in a bar with time filled in,
small notes read as taking time after time the reader filled in. Each rule
was kept only where, measured, it caught a wrong bar for every two right
bars it cost; some twenty others were measured and dropped (blank time in a
voice, a head two stems share, a tie with nowhere to land: each costs 6 to
170 right bars for a wrong one). A note placed at the wrong time has no
such sign: it stands by its column like one placed rightly.

**Keys** (`key.rs`). Each staff's key signature is its own (a transposing
part's differs); a signature after a barline changes the key from that bar,
its naturals cancelling the old one, and one after a system's last barline
is the next system's. Accidentals set like a signature that are not one
leave the staff's key unknown and its bars unread.

It refuses, saying which system and why: a scan, a PDF whose music is
pictures or bare outlines, a music font it does not know (LilyPond's,
MuseScore 1's), no barlines found, and more than an eighth of the staves'
bars unread. Figured bass is not read. A slur, tie or hairpin that pairs with
nothing (a slur's end with no start, a tie to a note that is not there, a
hairpin opened over another) is left out with a notice, and the bar kept.

Each staff's band of glyphs stops halfway to the system beside it on the
page, and a head well out past a staff's ledger lines is not that staff's,
so a low note of the system above (or a high one of the system below) is
not read into this one. Where no barline is wider than the stems, a line
running from the top staff's top line to the bottom staff's bottom line is
one. Two dynamics set one over the other are two words. A tuplet's bracket
may be only its two hooks, it belongs to the staff its hooks turn toward,
and a chord frame's fret number is no tuplet. Where the stems do not part a
staff's voices (two stemmed one way, a voice alone for part of the bar, a
voice set beside the other past its dots), up to four voices are found by
when each note starts and where it stands.

Stems and barlines are told apart by width: a barline is wider than the
page's commonest stem, so an engraver's thin barlines and thick stems both
read.

Dorico sets Bravura's own alternate noteheads (U+F4BC to F4BE), which are
read as the standard ones.

A tuplet's bracket may be drawn as two filled shapes, each half hooked at
its outer end, rather than as lines: a thin shape that stops at a tuplet
number, level with it, is the bracket's and no note's beam, and a sloped
half is met at its inner end. A number between two staves may be either's:
each staff takes it only if it stands within 2.5 spaces of the notes it
would group, and of two numbers over the same notes (one staff's own, the
other's set between them) the nearer wins. With two voices under a number,
its notes are the voice its stems point to; a rest of the other voice at a
note's place stays out, and a note whose stem was turned (unbeamed, with
no note of the other voice beside it) is counted in the number's voice.
When every stem points one way but two voices sound together, the heights
tell the voices apart. A small note that the bar needs, or that leads to
nothing, is a cue note in either voice. A rest standing out between two
staves of a part, where its staff's bar does not add up, goes to the staff
beside if both then do. A barline that only closes a break in the staff
lines (a coda set apart on the line) ends no bar. A tie whose next note has
an accidental of its own at its place is a slur; a curve run off a system
that the next system does not take up as a tie (no note at its place) is
taken out of the system before. Of two voices' notes at a slur's end, the
one stemmed like the note at its other end (or, coming from the system
before, like the note it left) is taken, then the one nearer its height.

## Measured

**Generated answer keys** (`tools/measure`). MuseScore engraves MusicXML
scores to PDF and writes out what it engraved; the reader reads the PDF;
the two are compared one staff's bar at a time. A staff's bar is right when
its notes (start, pitch as spelled, length; grace notes and rests apart)
are the key's. Two sets of songs for voice and piano (and some choral):
one to work on, one kept back and read only to score a finished change.

| | worked on (298 scores, 51,229 staves' bars) | kept back (197, 32,267) |
| --- | --- | --- |
| right | 98.8% | 98.2% |
| unread, and said so | 1.0% | 1.3% |
| wrong | 0.2% (106 bars) | 0.5% (168 bars) |
| in a score refused whole | 0% | 0% |
| a bar of the key the reading has none for | 0 bars | 9 bars |
| of the bars given as read, right | 99.79% | 99.47% |
| scores whole and right | 153 | 94 |

A third set of 276 songs (`fresh2`), picked from the catalogue's last
unused songs, was read once before round 7 and once after: right 97.9%
both times, wrong 219 then 215 bars, unread 741 then 717, of the bars
given as read 99.55% then 99.56% right.

(A bar the key keeps as two with no barline printed between them is now
counted as the one bar the page shows.)

The kept-back set is the honest figure. When this measure was first taken
the two columns stood at 93.9% and 93.6% right, 0.7% and 0.8% wrong. Work
that fixed the worked-on set's wrong bars cause by cause did not carry over
to the kept-back set; rules about what the page shows did (below).

Where the reading has another number of bars than the key, the bars are
paired by what they hold, so a barline missed costs its bar and not the
score. Before this measure the same reader scored 73% right and 3.1% wrong
on the kept-back set (bars paired by number), with 12% in scores refused
whole: reading 85 of 102 library
PDFs "whole" had said little about whether they were read right. What the
measure found, by weight: one key taken for every staff and for the whole
system; a staff's last bar dropped where its lines end in short pieces;
voices with hidden rests timed from the bar's start; every C clef read as
alto; a notehead two voices share read as one voice's.

Unread bars are mostly rhythm that does not add up: a voice with rests the
program hid beside a line that passes between the staves, a tuplet one of
whose members is hidden. Of the bars still wrong on the worked-on set, about
a third are the key's own (an ornament written out and hidden, a note under
another's head) and a sixth are a length nothing on the page shows (a
quarter drawn only as a head on another voice's beamed stem). A bar of
the key with none in the reading is mostly MuseScore's own: a bar it keeps
as two with no barline printed between them (at a key change or an ending
inside the bar). Known and not mended: a bar so long that it runs on over a
system's end is read as a bar to each system (one kept-back score, 72
staves' bars made of 26 bars' worth).

**A fresh set** (round 6, reader f1e415a). Both sets above have been scored many
times, so a third was picked from songs neither had (`measure.py pick` with
`EXCLUDE` naming both and `FMV_NAMES`), engraved the same way and scored once:

| | fresh (296 scores, 57,677 staves' bars) | without the 6 scores that hide staves (290, 54,002) |
| --- | --- | --- |
| right | 96.3% | 98.1% |
| unread, and said so | 1.4% | 1.5% |
| wrong | 1.4% (829 bars) | 0.4% (201 bars) |
| staves counted otherwise, or a bar with none in the reading | 0.8% | 0.1% |
| of the bars given as read, right | 98.53% | 99.62% |
| scores whole and right | 105 | 105 |

After round 6 (main 2bb4d4e), scored once more: right 96.9%, unread 1.3%,
wrong 0.9% (544 bars), of the bars given as read 99.04% right, 117 scores
whole and right. Of the 290 bars the wrong count fell by, nearly all are in
the scores that hide staves (the fix below); the other scores' wrong bars,
about 210, did not move.

After round 7 (main 3299313): right 96.7%, unread 2.0%, wrong 0.5% (268
bars), of the bars given as read 99.52% right, 121 scores whole and right.
A choir's staves joined by barlines are no longer taken for a piano, and a
short system whose parts nothing on the page tells apart is left unread:
276 fewer wrong bars, 370 more unread, 94 fewer right.

Three scores hold 628 of the 829 wrong bars, and a fourth is read with a staff too
few: all four leave empty staves out of some systems (2 to 6 staves a system), and
the staves a short system shows are given to the wrong parts, so a staff's notes
stand on its neighbour (`wrongs.py --counts`: as many bars read empty as bars with
notes the key has none for). Only 2 of the worked-on set's 298 scores hide staves,
and both read; a voice left out over a piano is told rightly, one of two voices or
of two pianos is not. The working set's 34 scores of four staves or more, engraved
with `styles/hidden.mss`, go from 24 wrong bars to 332 the same way. `unreads.py`
counts why bars were left unread; neither it nor `wrongs.py --counts` shows a bar,
so both are safe on a set kept back.

**Other engravings** (`measure.py engrave STYLE`, `styles.py`). The fresh set's
first 100 scores (17,899 staves' bars), engraved by MuseScore with a style file
each, against the same scores as first engraved (Leland, 1.75 mm
staff space):

| style | right | wrong | unread | of read, right | right to wrong | right to unread |
| --- | --- | --- | --- | --- | --- | --- |
| as first engraved | 98.0% | 39 | 312 | 99.78% | | |
| `bravura` (font) | 97.9% | 40 | 330 | 99.77% | 3 | 29 |
| `emmentaler` (font) | 97.9% | 36 | 335 | 99.80% | 4 | 33 |
| `petaluma` (handwritten font) | 97.8% | 73 | 322 | 99.58% | 39 | 28 |
| `tight` (notes 0.05 space apart, 7 pt words) | 97.2% | 82 | 417 | 99.53% | 39 | 132 |
| `small` (A5, 1.3 mm) | 98.0% | 45 | 310 | 99.74% | 4 | 19 |
| `large` (9 by 12 in, 2.2 mm) | 97.8% | 42 | 354 | 99.76% | 5 | 67 |
| `hidden` (empty staves left out) | 98.0% | 39 | 312 | 99.78% | 0 | 0 |

Font, page and staff size do not matter: some thirty bars go unread and a dozen
come back with any new line breaking. Three faults showed. In Petaluma the
accidental of a system's first note, set close after the clef, is lost (30 of its
39 new wrong bars). Set tight, a head that touches the stem of the note before it
is read on that stem too, as a chord, and again as itself (27 of 39, and
most of the bars given up). The three sharps of a chord that opens a system,
stacked after the clef, are taken for a key signature that cannot be made out; the
score has no signature, so nothing after it makes the key known again and the
staff stays unread to the score's end (48 bars of one score, in `tight` and
`large`, where the line breaks put that chord first).

**The library.** Of about 2,800 PDFs, 2,100 are scans. Of the 647 engraved
ones, 102 use SMuFL fonts and 545 older ones (about 260 Sibelius's, most
printed through Windows' PDF printer; 64 Doremi; about 50 capella's; 30
Finale's). 519 give a score: 100 of the SMuFL ones and 419 of the others,
none taking longer than five minutes (the longest, whole opera anthologies,
about four). Of the 126 older-font PDFs refused, 83 are in a font the reader
has no table for (about 50 of them draw their music as pictures, 25 as bare
outlines). The older fonts have no answer keys; the
same song printed in two keys (73 pairs, 7,643 staves' bars) is compared
instead, rhythm to rhythm and pitches a constant interval apart
(`tools/measure/pairs.py`). With the reader of round 6 (405 of the 545 older-font
PDFs read in part, 85 pairs):

| music font | pairs | staves' bars | rhythm | octave | step | accidental | agree |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Sibelius's through Windows' printer (names taken away) | 55 | 6,056 | 11 | 81 | 63 | 18 | 97.1% |
| Opus (Sibelius) | 21 | 3,010 | 36 | 0 | 14 | 6 | 98.1% |
| unnamed TrueType (one song in three keys) | 9 | 1,418 | 48 | 218 | 147 | 71 | 65.9% |
| SMuFL (the 102) | 7 | 801 | 13 | 1 | 0 | 3 | 97.9% |

On the 73 pairs first compared, 628 staves' bars differed then and 395 now (rhythm
134 to 35, accidentals 150 to 45, pitch 344 to 315). What differs sits in a few
songs: one whose printings do not have the same clef changes (all 81 octaves),
one whose C minor printing differs from its other two throughout. A difference
is one reading's fault or the two printings'; agreement is no proof.

**Measured against answers.** Six of the PDFs have the MusicXML their
program exported beside them (four songs, two in two keys). Compared bar
by bar and staff by staff (each note's pitch, onset and length; not which
voice, nor ties, slurs, words or dynamics), all 607 staff-bars are read
right, and all six PDFs read whole. Before the fixes this measure found, 16
were written wrong (a key signature's last flat taken for the first note's,
the first note's own accidental cut off, an accidental not carried to the
staff's other voice, a flag past the band's halfway line, a note on one
staff's ledger lines given to the other) and 39 refused (one song's
triplets in filled brackets, a coda set apart on its line, and the ties
and slurs between two voices at a system's end). Only 3 of the 607 had
more than one reading that fills the bar.

## In the web app

Opening (or dropping) a `.pdf` starts a worker of its own
(`pdf/worker.js`, `fermata_pdf.wasm`), built by `cargo xtask pdf` and
copied by Trunk as the diction worker is. It is fetched only when a PDF is
opened, so the PDF interpreter and the standard fonts it carries never
weigh on the page's own wasm, and it is terminated with its answer, so its
heap goes with it (`docs/workers.md`). Its wasm is 5.1 MB raw and
1.6 MB gzipped before wasm-opt (hayro's standard fonts are 0.23 MB of
that, and kept: a PDF that sets its words in Times without embedding it
needs them); the service worker precaches it with the rest of the shell,
so a PDF opens offline. The MusicXML it answers with is
taken in as a MusicXML file of the PDF's name would be, kept in the library
with the PDF's bytes as its origin (so the same PDF again opens the kept
piece). A refusal is shown as the open's red note without an error report:
it is an answer, not a fault. The notices go to the log.
