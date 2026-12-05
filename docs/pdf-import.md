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
and brackets: a sign is the staff's it stands under, in the system it stands
under however far, and is written at the time of the note over it, in blank
time where its own staff has none; `(Ped.)` at a system's start is the pedal
still down, and a sign set in a line of words is no mark), ottava lines, glissandos, fingering, clef changes inside a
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
outlines or pictures it does not know, a music font it does not know
(LilyPond's, MuseScore 1's), no barlines found, and more than an eighth of the staves'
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

**Pictures** (`pictures.rs`). Musicnotes draws each glyph as a small
600-dpi image (a stencil in its own PDFs; colour with transparency when one
is printed again through Windows' PDF printer), the same pictures in both.
Each is measured in its own staff's spaces (a page may set a small staff
beside full-sized ones) and resampled to 16 by 16, and is the nearest of
the references in `pictures.txt` (some 260, labelled by eye from the 41 such
PDFs of a library) that is of its size and within 40 of the 256 cells; it is
then set as the SMuFL glyph it is, its origin where SMuFL puts it. A filled
box is told by its size: a ledger line, a thick barline, or a whole or half
rest (by the line it hangs from or stands on). A brace drawn in two halves
is one brace; a time signature's 12 drawn as one picture is two digits. A
picture it does not know is left out, and the ink checks ask about its bar.

Windows' Print to PDF can instead print a music font as bare outlines, one
filled path to a glyph. On a page with no music font, each small filled
outline (curved, or many-sided) is drawn as a picture of 600 dots to the
inch and read the same way, against references of that font labelled the
same way. Its words are outlines too, so such a score has no title, lyrics
or chord symbols. A filled path of several closed parts is that many shapes
(that printer fills a system's beams as one path).

A staff is read by its own staff space, not its system's, where the two
differ by more than a tenth (a cue's or an instrument's small staff above a
piano's); where they differ less, only by where the lines were rounded to,
the system's.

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
lines (a coda set apart on the line) ends no bar.

A curve keeps how high its two ends stand, and that says most of what it
is. A slur's end is the note it stands over or under: over the middle of
the note's heads or, on the side the stem points to, between that and the
stem. Of two voices' notes there, it is the one whose top (its highest head
or its stem's end; its foot, for a slur under the notes) the end is nearest;
for a slur coming from the system before, the one stemmed like the note it
left. An end by no note of its staff, or a staff space nearer a note of the
part's other staff, is that staff's note: a slur from one hand to the
other. A tie's two ends stand at one height, over its head if it arches
upwards and under it if it hangs: a curve between two notes of one pitch
that slants is a slur, and so is one whose tie the voices give no note to
land on (the next note has an accidental of its own, or other notes of the
voice come between), unless it ends by its heads as a tie's does. Over a
system's end a level curve is a tie's half and a slanting one a slur's; a
tie the next system does not take up (no note at its place) is taken out of
the system before. A small note's curve to a note of full size is a grace
note's slur, however short. One thing the page does not tell: a slur
between two neighbouring notes of one pitch is drawn as a tie is, and is
read as one.

## Measured

On songs engraved by MuseScore and read back one staff's bar at a time, the
reader gives 99.5% to 99.8% of the bars it reads right, depending on the set,
and leaves 1% to 2% unread and says so; on sets nobody tuned on, 96.7% to
98.2% of all bars are read right. `docs/quality.md` has how it is measured,
every set's figures, the round-by-round progression, the library's coverage
and what is known and not mended.

## In the web app

Fermata runs the reader in a Web Worker of its own, fetched only when a PDF
is opened, so the PDF interpreter and the fonts it carries never weigh on
the page and a long read never stops it; its heap goes when the worker
ends. The review (`fm_vector::read_pdf_review`) crosses to the app once, in
the types the `serde` feature derives, and the app applies a person's
answers with `fm_transcribe::replace_bars` and compiles them itself.
Fermata's own docs say how it is built and shown.
