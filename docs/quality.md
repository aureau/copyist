# How well copyist reads, and how it got there

The README gives the summary. This is the detail: how the reader is measured, where it stands,
and how each round of work moved the numbers, kept-back sets included. Every figure is for the
reader alone: no model, no picture, no person.

## How it is measured

**Generated answer keys** (`tools/measure`). MuseScore engraves MusicXML songs to PDF and writes
out what it engraved; the reader reads the PDF; the two are compared one staff's bar at a time.
A staff's bar is *right* when its notes (start, pitch as spelled, length; grace notes and rests
apart) are the key's, *unread* when the reader left it as a rest and said so, *wrong* otherwise.
Where the reading has another number of bars than the key, bars are paired by what they hold, so
a barline missed costs its bar and not the score; a bar the key keeps as two with no barline
printed between them counts as the one bar the page shows.

*Of the bars given as read, right* (right / (right + wrong)) is the figure that matters most: an
unread bar says so and a person can be sent to it; a wrong bar does not.

**The marks that are not notes** (`tools/measure/marks.py`). The measure above is of notes alone,
and a pedal written on both staves of a piano passes it. So `measure.py score` prints a second
table (and `measure.py marks` that table alone): in the same staves' bars, by the same pairing,
the key's marks against the reading's MusicXML, by kind: pedal, dynamics, hairpins, slurs, ties,
articulations, fermatas, ornaments, tremolos, arpeggios, breaths, chord symbols, lyrics (each
note's syllable, by verse), clefs, ottavas, words, tempo and rehearsal marks, segno and coda,
fingering, tuplets, glissandos, grace notes, key and time changes, repeats and endings. A mark is
*right* when the reading has it on the same staff's bar (a mark on a note: at the same note),
*missing* when only the key has it, *extra* when only the reading has it, on the *wrong staff*
when it is missing on one staff and extra on another of the same bar; a direction right but at
another time in its bar is counted as *moved*. A pedal stop (release) after a bar's last note and one at the next bar's start on the same
staff are the same mark when neither has one of its own to match in its bar (as a clef set after a bar's last note is the next bar's first). A slur the key starts or ends on a rest (an entry accident) is, once the bars' own slurs are matched, the reading's slur start on the next note after the rest or end on the nearest note before it, on the same staff and in that bar or the next or last. The key's marks in bars left unread, and in scores
not compared, are counted apart. It writes `marks.tsv` (the table), `marks-scores.tsv` (a
score's kinds) and `marks-wrong.tsv` (every mark missing, extra or on the wrong staff: score, bar,
staff, kind, which, the mark, and whether that staff's bar's notes were right). Lyrics are
compared as text and never written out: a syllable is named by its verse, its note and its length.
Some of what it counts is the key's way of writing and no fault: MuseScore gives a hairpin or a
`cresc.` between a piano's staves to the upper staff where the reader gives it to the nearer one
(most of *wrong staff*), and writes one `6` over six notes where the reader writes two triplets.

**The audit, for a PDF with no key** (`fm_vector::audit_pdf`, the `audit` example). Two things can
be told from a PDF and its reading alone. *What is printed is what is written*: each pedal sign,
dynamic, fermata, staccato, accent, tenuto, marcato, ornament, breath and ottava sign is a glyph
of the music font, counted where it stands, a system at a time, against the marks the `.fmn`
writes in that system's bars (not in a system with a bar left unread; a pedal's end may be a
hook and an ottava's sign is printed again where its line runs on, so those are told one way
only; a pedal's sign is counted for the system it stands under, and `(Ped.)` in parentheses
or a sign set in words is not counted). And *readings that cannot be right*: a pedal written on two staves where one is printed,
or on a voice's staff; a pedal let up that was never down, or down twice; the same dynamic in
one bar on both staves of a piano where one is printed; a slur or hairpin closed that was never
opened, or never closed; a pedal, dynamic or hairpin on a staff with no note in the bar. Each
finding has a weight (1 to 4), and a bar's, a system's and a PDF's suspicion are the sums. On
the working set, where the keys can check it, 89% of the bars it flags do hold a mark the key
says is wrong (39% of all bars do), but it flags under a fifth of those: it does not see slurs,
ties, words or lyrics, nor a mark on the wrong staff of a piano.

**The proof sheet** (`tools/audit/proof.py`): one local HTML page for a batch of audited PDFs,
its most suspect systems first, each as the PDF draws it (`fm_vector::page_svg`) above the same
bars engraved back from the reading by MuseScore, the audit's reasons beside it. The pages are
other people's: the sheet is written where it is told to and is never committed or published.

```sh
# the marks, with the notes (GENDIR the set, GENOUT where the readings and scores go)
python tools/measure/measure.py read && python tools/measure/measure.py score
python tools/measure/measure.py marks                  # the marks' table alone

# the audit: one PDF, or a list of them (a path a line), eight at a time; run again to retry
cargo build --release -p fm-vector --examples
target/release/examples/audit SCORE.pdf OUT.json [OUT.musicxml [OUT.fmn]]
python tools/audit/audit.py LIST.txt OUTDIR            # OUTDIR/index.tsv, ranked.tsv

# the proof sheet of one or more audited batches (MUSESCORE: MuseScore 4's executable)
python tools/audit/proof.py OUTDIR [OUTDIR2 ...] --out PROOFDIR --top 50 --per-pdf 4
```

**The sets.** All are songs for voice and piano, and some choral, from one catalogue, engraved by
MuseScore 4 at its default settings unless said otherwise.

| set | scores | staves' bars | use |
| --- | --- | --- | --- |
| working | 298 | 51,160 | worked on and tuned on |
| kept back | 197 | 32,267 | scored only to confirm a finished round |
| fresh | 296 | 57,677 | picked in round 6 from songs neither had; scored three times, counts only |
| fresh2 | 276 | 49,748 | picked in round 7 from the catalogue's last unused songs; scored twice, counts only |
| real (all 17, as scored) | 17 | 2,539 | library PDFs with their own MusicXML beside them; scored once; every past figure of "real" is over these 17 |
| realheld (the real set's kept-back 12, from 2 Dec) | 12 | 1,798 | the remainder after `realopen` left; counts only: compiled and measured, never tuned on |
| realopen (from 2 Dec; PDFs too from 3 Dec) | 5 | 741 | five of the real set's files, MusicXML and PDF, open for study and tuning (below) |

Nobody looks into the kept-back, fresh, fresh2 or `realheld` sets' bars: only their counts are read.
A fault found there is described, not fixed against them. The catalogue has no unused songs left,
so a further honest test needs songs from elsewhere.

### 2 Dec: five of the real set's files move into the open set `realopen`

The user decided that a few of the real set's files may be opened so that the rows the Fermata
side-by-side comparison cannot explain on them (dynamics, slurs, tuplets, chord symbols, tempos)
can be studied. Moved (their MusicXML copied, in the library's names `rNN.musicxml`): `r00`
(Faure, Le Secret; Finale v25), `r02` (Faure, Notre Amour; Finale v25), `r07` (Les Feuilles Mortes;
Dorico 6.2), `r11` (K-Pop Free; Soundslice export), `r14` (From the Start; Soundslice export):
741 staves' bars of the real set's 2,539. Their unexplained rows: tempos 1 and 2 (`r00`, `r02`),
tuplets 8 (`r07`), slurs 58 and chord symbols 2 (`r11`), dynamics 12 and chord symbols 8 (`r14`).

The rule was blind to content, applied before any chosen file was opened, from file names, the
`<software>` and `<encoding-date>` elements, sizes, bar counts and the per-field counts of the
unexplained rows (no row's value was read): the cheapest file (fewest staves' bars) of Finale and
of Dorico with an unexplained row; the one file with slurs; the cheapest file with both dynamics
and chord symbols that has no twin (a twin left behind would leak its pair: `r08`/`r09`,
`r03`/`r04`, `r05`/`r06` are one piece each); then any kind with fewer than 3 rows gets the
cheapest file that has more (tempos, so `r02`). No file written by Sibelius is among the 17, so
Sibelius is not covered. The two other producers present, Soundslice's exporter (eight files) and
a capella converter (one), are covered by `r11` and `r14` only by chance of the rule.

The other 12 files (1,798 staves' bars) stay kept back and counts-only. Every past score of "real"
(73.0% right, 7 whole scores, and the rest) included the five files that have moved; kept-back
figures from now on are over the remainder of 12 and will not compare with those. `realopen`
is never a test of the reader: it is studied, and tuned on.

### 3 Dec: golden's `real` set is split into `realopen` and `realheld`

The split of 2 Dec is now in the frozen golden set itself. `golden/sets.tsv` no longer has `real`:
it has `realopen` (r00, r02, r07, r11, r14; kind `open`) and `realheld` (r01, r03, r04, r05, r06,
r08, r09, r10, r12, r13, r15, r16; kind `kept`), each with its own folder of PDFs, MusicXML and
`set.tsv` under `sets/`, its own readings and manifest. Nothing was read again: the 17 readings
frozen for `real` were divided by file, 13 and 34 manifest lines, 4 and 11 compiled texts, the
hashes unchanged. The old `golden/real` is kept beside golden as `real-before-split-2026-12-03`.

- **`realopen` is open in full**: the five files' PDFs as well as their MusicXML may be opened,
  studied and used to tune the PDF reader. `same.py` compares its readings by hash and does not
  score it; the laws name its failures with their reasons, as for the working set (kind `open`).
- **`realheld` is never tuned on**: its 12 files are compiled and measured only, by counts and
  file names. No tool prints their content.
- **Open does not mean committable.** No PDF and no MusicXML file of the real set, open or held, is
  committed to git unless it is verified to be in the public domain. They stay in the golden folder
  outside the repository. A fixture made for a fault found there is written anew, minimal, with
  made-up notes and no lyric text.
- Scores of "real" before 2 Dec were over all 17 and compare with neither set.

### 3 Dec: golden re-frozen once for apostrophes; 8 more test texts

A bare curly apostrophe in a lyrics line (`s’io`) now stays curly; before, the compiler wrote it
straight unless it was escaped. This is the one change to what frozen texts compile to since golden
was frozen: 2 texts (both tests' texts, 3 apostrophes), verified character by character against the
old compiler's output; no reading and no score changed, because the PDF reader writes a lyric's
apostrophe straight itself. The old lines are kept in `refreeze-apostrophe-2026-12-03` beside
golden. Golden also gained 8 test texts additively (the loudness forms `\mf:72`, `\loud:72`): the
tests' records went from 363 to 371 and the texts compiled from 1,429 to 1,437. The working set
stays at 99.80% right, 103 wrong of 50,673.

### 3 Dec: golden gained 40 test texts

The frozen golden set gained 40 test texts, additively (13 and 27): the tests' records went from
323 to 363 and the texts compiled from 1,389 to 1,429. No old line changed. The working set stays
at 99.80% right, 103 wrong of 50,673.

## Where it stands (round 9: pedals, slurs and ties; 1 Dec)

| | working | kept back | fresh | fresh2 | real |
| --- | --- | --- | --- | --- | --- |
| right | 98.8% | 98.2% | 96.8% | 97.9% | 73.0% |
| unread, and said so | 1.0% | 1.3% | 2.0% | 1.4% | 1.1% |
| wrong | 0.2% (103) | 0.5% (164) | 0.5% (260) | 0.4% (211) | 6.4% (162) |
| in a score refused whole | 0% | 0% | 0% | 0.2% (1 score) | 19.5% (2 scores) |
| staves or bars counted otherwise | 0 | 9 bars | 0.8% (1 score) | 24 bars | 0 |
| of the bars given as read, right | **99.80%** | **99.49%** | **99.54%** | **99.57%** | 91.96% |
| scores whole and right | 153 | 94 | 121 | 112 | 7 |

The marks that are not notes, in the same bars (of the key's marks, the share the reading has
right, on the right staff; the fresh sets' counts read, never their bars):

| | working | kept back | fresh | fresh2 |
| --- | --- | --- | --- | --- |
| pedal | 97.6% of 2,719 | 98.9% of 1,858 | 98.9% of 2,060 | 97.9% of 3,545 |
| slurs | 97.4% of 37,292 | 96.3% of 24,660 | 97.4% of 37,996 | 97.9% of 36,388 |
| ties | 96.6% of 9,225 | 95.5% of 6,022 | 95.7% of 9,890 | 95.3% of 8,578 |
| grace notes | 97.4% | 98.7% | 97.3% | 97.9% |
| articulations | 95.1% | 95.8% | 92.8% | 91.2% |
| lyrics (syllables) | 94.4% | 94.1% | 96.1% | 96.6% |
| tuplets | 91.2% | 94.0% | 91.8% | 95.2% |
| dynamics | 87.7% | 87.4% | 89.6% | 93.9% |
| hairpins | 84.9% | 87.1% | 86.2% | 86.2% |
| fermatas | 69.1% | 65.2% | 66.3% | 60.6% |
| words (directions) | 55.8% | 56.2% | 58.2% | 59.9% |

Fermatas and words are now the weakest marks: a fermata over a rest is often lost, and directions
are split, merged or put on the other staff.

Since then (branch `fmn-gaps`, working set only, the other sets not scored again): the compiler
writes the fermata on a whole bar's rest (`R-fermata` had compiled and lost it), so the working
set's fermatas are 70.9% right (919 of 1,296, from 895); an articulation or ornament read over a
staff of rests alone is no longer written (3 fewer written where none is printed). The notes are
as they were: 99.80% of the bars given as read right, 103 wrong.

On the MuseScore sets, about one staff's bar in 200 to 250 that the reader gives as read is wrong.
The fresh set's extra unread bars are in scores that leave empty staves out of some systems: where
nothing on the page says which parts a short system shows, its bars are left unread.

The real set (Dorico, capella and web exports) is small, and three scores make most of its
figure: one capella score reads a bar more than its key, which puts every later bar out of line
(154 of the 162 wrong), and two PDFs are refused as having no staff lines (a web export that may
draw its staves as filled rectangles, and a browser's print). Without the first, 8 bars are wrong
of 1,851 read (99.6%). The eight Dorico PDFs give 1 wrong and 3 unread bars of 832.

Before that set there were six library PDFs with the MusicXML their program exported beside
them (four songs, two in two keys, 607 staves' bars). The faults they showed when first compared (a key signature's last flat taken for the first note's,
an accidental not carried to the staff's other voice, a note on one staff's ledger lines given
to the other, and others) were the first mended, and all 607 were then read right.

## How it got there

Each step is a round of work merged into main; the figures are right / unread / wrong and, in
bold, of the bars given as read, right. The kept-back set was scored at the end of each round
only.

| when | step | working | kept back |
| --- | --- | --- | --- |
| 29 Nov | first measured | 47.5 / 1.7 / 2.9, **94.3%** (43% of bars in scores refused whole) | |
| | a bar it cannot read left as a flagged rest instead of refusing the score | 76.4 / 3.8 / 5.0, **93.9%** | 73.3 / 3.8 / 3.1, **96.0%** |
| | four fixes: a key for each staff, clefs and parts, a timing check, older fonts | 92.5 / 5.2 / 0.7, **99.27%** | |
| | the measure pairs bars by content | 93.9 / 5.2 / 0.7, **99.26%** | 93.6 / 5.5 / 0.8, **99.18%** |
| round 3 | empty staves, two voices, tuplets; a staff's own time signature, ties into another voice and other `.fmn` features | 97.4 / 2.1 / 0.4, **99.57%** | 97.0 / 2.2 / 0.8, **99.23%** |
| round 4 | a voice passing between a part's staves; doubts kept only where they catch more wrong than they cost right; held ties, marks paired across voices | 98.1 / 1.4 / 0.3, **99.70%** | 97.6 / 1.8 / 0.6, **99.41%** |
| round 5 | tuplets shared between staves, blank time inside a tuplet; ties into close chords; voices told apart by place | 98.5 / 1.1 / 0.2, **99.76%** | 97.9 / 1.6 / 0.5, **99.46%** |
| round 6 | bars running on over a system's end; LilyPond's and MuseScore 1's fonts; systems that leave staves out; repeats read from the bars that print them again; a spacing solver for bars the rules leave; lines of dashes, arpeggios, cue-size notes | 98.8 / 1.0 / 0.2, **99.77%** | 98.1 / 1.3 / 0.5, **99.47%** |
| round 7 | a choir's joined staves are voices, not a piano; dots two voices' notes share; a split unison's accidentals; ties past another voice's note | 98.8 / 1.0 / 0.2, **99.79%** | 98.2 / 1.3 / 0.5, **99.47%** |
| round 8 | the review (below); no reading changed | same | same |
| round 9 | pedals under the system they belong to; slurs and ties by the height of their ends (below); marks measured | 98.8 / 1.0 / 0.2, **99.80%** | 98.2 / 1.3 / 0.5, **99.49%** |

The fresh set, scored before and after the rounds that followed its making:

| | fresh | fresh2 |
| --- | --- | --- |
| before round 6 | 96.3 / 1.4 / 1.4, **98.52%** (834 wrong) | |
| after round 6 | 96.9 / 1.3 / 0.9, **99.04%** (544) | |
| before round 7 | | 97.9 / 1.5 / 0.4, **99.55%** (219) |
| after round 7 | 96.7 / 2.0 / 0.5, **99.52%** (268) | 97.9 / 1.4 / 0.4, **99.56%** (215) |
| after round 9 | 96.8 / 2.0 / 0.5, **99.54%** (260) | 97.9 / 1.4 / 0.4, **99.57%** (211) |

Over rounds 6 and 7 the fresh set's wrong bars fell from 834 to 268, nearly all in the six scores
that leave empty staves out of some systems; the other scores' wrong bars, about 210, hardly
moved. In round 7, 276 bars stopped being wrong and 370 more were left unread: where a short
system's parts cannot be told apart, the reader now says so instead of guessing.

**What the rounds taught.**
- Rules about what the page shows carry over to songs nobody tuned on; fixes made cause by cause
  for one set do not. Round 3's wrong-bar gain on the working set did not reach the kept-back
  set; rounds 4 and 5, made of general rules, did.
- Two sets drawn the same way can both miss a fault a third meets often: the tail is in whole
  scores (systems that hide staves), not in bars.
- After round 5 nothing left on the working set has a pattern bigger than a few bars. About a
  third of its remaining wrong bars are the key's own (an ornament written out and hidden, a note
  under another's head) and a sixth are lengths nothing on the page shows.
- Doubt signals built afterwards (a classifier over the reader's features, a bar read twice in
  repeats, the spacing solver's verdict) did not catch wrong bars: the reader is wrong
  consistently where it is wrong.

## The pedal (round 9)

By the marks' measure; the notes' figures did not move.

| | working | kept back |
| --- | --- | --- |
| the key's pedal marks, in bars given as read | 2,719 | 1,858 |
| right, before | 2,123 (78.1%) | 1,365 (73.5%) |
| right, after | 2,654 (97.6%) | 1,838 (98.9%) |
| missing | 523 to 64 | 471 to 20 |
| extra | 83 to 27 | 76 to 26 |
| on the wrong staff | 73 to 1 | 22 to 0 |
| right, at another time in the bar | 447 to 146 | 187 to 43 |

The signs had been looked for no further than eight spaces under a system; MuseScore sets the
row clear of the lowest ledger lines, often further down, and a whole system's pedal was lost.
A sign is now the system's it stands under, down to the next system, and the staff's it stands
under; `(Ped.)` at a system's start is no second press; a sign at the size of words (`senza
Ped.`) is words; and each mark is written at the time of the note over it, on whichever staff
that note is, into blank time where its own staff has none. What is left on the working set is
mostly the key's and not the page's: pedals the key has that are not printed (two that overlap
print as one), a star that MuseScore moves right of the next `Ped.` and so into the next bar,
and a pedal the key ends on the other staff. With every bar of a system read, the audit finds
no system of the working set whose printed pedal signs are not all written.

## Slurs and ties (round 9)

The marks measure put slurs first among its faults: one slur's end in seven was missing and as
many again were written where none is printed. A curve had been kept as its bounding box alone;
it now keeps how high its two ends stand, and most of the rules below read that
(`docs/pdf-import.md` says them in full). Before and after, in the staves' bars given as read
(of the key's: right, missing; extra: the reading's alone; the kept-back set scored once, at
the end):

| | working: slurs | ties | kept back: slurs | ties |
| --- | --- | --- | --- | --- |
| before: right | 31,797 of 37,292 (85.3%) | 8,614 of 9,225 (93.4%) | 20,626 of 24,658 (83.6%) | 5,620 of 6,024 (93.3%) |
| missing / extra / wrong staff | 5,370 / 2,038 / 125 | 611 / 343 | 3,957 / 1,240 / 75 | 404 / 364 |
| after: right | 36,335 (97.4%) | 8,910 (96.6%) | 23,743 of 24,660 (96.3%) | 5,752 of 6,022 (95.5%) |
| missing / extra / wrong staff | 905 / 387 / 52 | 315 / 213 | 907 / 296 / 10 | 270 / 263 |
| notes: wrong bars | 106 to 103 | | 168 to 164 | |

What was wrong, in the order mended (working set, slur ends right after each):

| cause | right |
| --- | --- |
| as measured | 31,797 |
| an end hung on the note inward of its own: it is by the note it stands over, at the heads' middle or the stem | 33,969 |
| a tie that lands on no note dropped, and the slur it was with it (a figure back to its first note; F sharp to F natural) | 34,934 |
| a grace note's slur too short to count | 35,400 |
| a slanting curve between two notes of one pitch read as a tie | 35,581 |
| a slur from one staff of a piano to the other closed on the staff it left | 35,893 |
| over a system's end: flat slurs read as ties and long ties as slurs, the curve given to the wrong staff, a slur begun before the system's last bar left out | 36,335 |

(The first two were mended in turn with one another, and the fifth and sixth; each is given
its own share.) Ties gained most from three smaller rules: the head a tie belongs to is on the
curve's own side, the note it reaches may be set a head's width aside, and a whole note's tie
over a system's end is one (8,635 to 8,853 right), and from the curve's staff being chosen by
the ends that are at notes (to 8,910).

Still wrong on the working set: about 190 slurs between two neighbouring notes of one pitch,
which the page draws exactly as ties (told apart by nothing the reader has found); about 200
ties missing and 100 read as slurs, mostly in chords where a tie stands nearer a neighbour's
head; slurs over a system's end whose two halves the reading does not join (about 100); slurs
the key hangs on a rest (an entry slip; the scorer pairs them with the nearest note); and the last hundred or so ends on the
wrong one of two voices' notes.

## Other engravings

The fresh set's first 100 songs (17,899 staves' bars) engraved again with a style file each
(`measure.py engrave STYLE`, `tools/measure/styles`), as measured in round 6:

| style | right | wrong | unread | of read, right |
| --- | --- | --- | --- | --- |
| as first engraved (Leland, 1.75 mm staff space) | 98.0% | 39 | 312 | 99.78% |
| Bravura | 97.9% | 40 | 330 | 99.77% |
| Emmentaler | 97.9% | 36 | 335 | 99.80% |
| Petaluma (handwritten) | 97.8% | 73 | 322 | 99.58% |
| tight (notes 0.05 space apart, 7 pt words) | 97.2% | 82 | 417 | 99.53% |
| small (A5, 1.3 mm) | 98.0% | 45 | 310 | 99.74% |
| large (9 by 12 in, 2.2 mm) | 97.8% | 42 | 354 | 99.76% |

Font, page and staff size hardly matter. The three faults these showed (an accidental set close
after the clef in Petaluma, a head touching the stem before it when set tight, and a chord's
sharps after the clef taken for a key signature) were then mended, the first two in part.

## The library

About 2,800 PDFs, 2,100 of them scans. Of the 647 engraved, 102 use SMuFL fonts and 545 older ones
(about 260 Sibelius's, most through Windows' PDF printer; 64 Doremi; about 50 capella; 30
Finale). How many give a score:

| when | give a score | of SMuFL | of older fonts |
| --- | --- | --- | --- |
| 29 Nov, morning | 85 | | |
| 29 Nov, evening | 451 | 99 | 352 |
| after round 5 | 464 | 100 | 364 |
| after round 6 | 519 | 100 | 419 |
| 5 Dec: ink checks, pictures, outlines | 583 | | |

None takes over five minutes (whole opera anthologies take two to four). On 5 Dec, of the 655
that are not scans, 583 give a score (520 the survey before; none that read then is refused now).
Of the 72 refused, 13 are in a music font the reader still has no table for (one is a syllabus, not
a score), 29 have too many unread bars to read without a person (the review reads all of them), 14
a staff with no clef found at its start, 7 are not PDFs it can open, 6 have no barlines and 3 a time
signature it cannot make out.

The older fonts have no answer keys. The same song printed in two keys is compared instead,
rhythm to rhythm and pitches a constant interval apart (`tools/measure/pairs.py`); with the
reader of round 6:

| music font | pairs | staves' bars | agree |
| --- | --- | --- | --- |
| Sibelius's through Windows' printer (names taken away) | 55 | 6,056 | 97.1% |
| Opus (Sibelius) | 21 | 3,010 | 98.1% |
| unnamed TrueType (one song in three keys) | 9 | 1,418 | 65.9% |
| SMuFL | 7 | 801 | 97.9% |

A difference is one reading's fault or the two printings' (one song's printings differ in their
clef changes); agreement is no proof.

**Pictures (4 Dec).** Musicnotes draws its glyphs as images, and none of the 42 library PDFs that
do gave a score; now 41 do (the last draws no pictures: it is bare outlines). Their 49 pairs,
10,297 staves' bars compared: rhythm 0, step 0, accidental 0, octave 844, unread 28 (91.8% agree).
Every octave difference looked at is the printings': a song's voice set at F4 in C minor and at A3
in E minor, under the same treble clef. Reading them found a reader bug that was not theirs: a
system's bars were read by its first staff's space, so a small staff above full-sized ones (a cue,
a voice) read every pitch off; each staff is now read by its own where it differs by more than a
tenth. The MuseScore sets read exactly as before.

**Outlines (4 Dec).** Of the 19 library PDFs that print their music font as bare outlines, none gave
a score; now 14 do, about 2,500 staves' bars with some 125 (5%) left unread, most as bars that do not
add up or a key signature not made out. No song among them is printed in two keys, so they have no
pairs; read by eye, Someone Like You's opening is right note for note. Of the 5 refused, 2 have a
staff with no clef found (Carmina Burana, an anthology), 2 no music the reader knows, and one too many
unread bars. They have no words: their text is outlines too.

## The review: what is left to a person

A bar left unread can be put to a person with the readings the reader could make of it
(`fm_vector::read_pdf_review`). Measured in round 8:

| | working set | the 135-song diag set |
| --- | --- | --- |
| questions a score: mean / median / 90th percentile | 1.6 / 0 / 5 | 2.3 / 0 / 6 |
| scores with none | 55% | 53% |
| the right reading among the choices | 34% | 37% |
| choices a question | about 3 | about 3 |

On the library: SMuFL PDFs mean 1.2 questions (median 0, 90th percentile 2); older-font PDFs mean
16.9 (median 1, 90th percentile 28; a few large books make the mean). Where the right reading is
offered, the reader's own first choice is it 84% of the time; a small, fast vision model shown the
bar and the choices did worse (it answered 29% and was right on 62% of those), so no model is
used. For the two thirds of questions whose right reading is not offered, and the wrong bars a
person finds by ear or eye (about one a song; the choices offered for a flagged bar hold the
right one 11% of the time), the bar is entered by hand.

A bar given as read is asked too (kind `ink`) when some of its printed ink is in none of its notes:
a stem no head on the page hangs from, a beam across two of its notes' stems that no note took, a
flag on no stem or on a note whose length took none (`doubt::INK_*`). On the working set this asks
63 of 47,040 read staff-bars, 3 of them among its 96 wrong ones: the reader's wrong bars are mostly
ink read the wrong way (two voices' notes on one stem), not ink left over. It is kept for glyphs
the reader may not know, where a mark it misses leaves its ink unused.

## Speed

Most PDFs read in under 150 ms natively (median about 80 ms with the review). Large books take
longer: whole opera anthologies two to four minutes. Round 6
had doubled the anthologies' time (a second pass for repeats compiling the whole score twice a
system); round 7 made the check incremental and they went from 323 s to 130 s, every reading the
same.

## Known and not mended

- A system after a short one that leaves staves out, where two staves are set alike ("Soprano"
  over "Soprano II"): left unread.
- One fresh-set score is read with three staves where it has four.
- Notes passing between a part's staves that the key puts on the other staff, a second voice
  never parted out, tuplets without a printed number: most of the unread bars, and the questions
  with no right choice.
- Music fonts drawn as pictures or bare outlines; PDFs whose staves are not lines.
