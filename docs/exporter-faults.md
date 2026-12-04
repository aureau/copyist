# Span ends with no partner in exported MusicXML

A study of the raw XML of every MusicXML file open to us: where an exported file writes one end of
a span (a slur, a tie, a hairpin, a line of dashes, an ottava line, a pedal line, a glissando, a
trill line) and not the other, why, and what a reader should make of it. Written for stage 3 of the
score model, beside the reader's own count of bars it doubts for a lone end.

## What an unpartnered end is

MusicXML pairs the ends of a span within a part, by kind and `number` (1 when left out), in
document order: `start` (`crescendo`, `diminuendo`, `up`, `down`) opens the number, `stop` closes
it, `continue` (optional) says the span is still open. A tie (`<tied>`, drawn; `<tie>`, sounded)
has no number of its own: it joins a note to the next note of the same pitch. An unpartnered end
is a `start` never closed, a `stop` with nothing open, or a `continue` with nothing open. In a
file that is not an excerpt, that is malformed MusicXML, or the music says so on purpose (a tie
into a second ending), or it only looks lone to a reader that pairs too simply.

How the reader treats one (stage 3): it keeps its best reading of the bar and marks the bar
doubted, never closed; `.fmn` says the end alone with `:open` / `:end` (see `docs/transcribing.md`).
A slur with `continue`s and no stop is read as ending on the last note that carries its `continue`.

Every case below is one of three classes, kept apart throughout:

- (a) exporter fault: the output is malformed; something is missing, or numbered wrongly.
- (b) the music or a convention: a tie into a second ending or across a repeat, a slur into an
  ending, a pedal held to the end, a genuine excerpt.
- (c) not unpartnered under a correct reading: the partner is in the file, written before its
  start (in an earlier voice or staff of the measure), or numbered so that strict document order
  misses it. These are the reader's business: a reader that pairs strictly in document order says
  a lone end where there is none.

## How this was measured

A scanner (standard library Python, kept with the stage-3 scratch, `lonescan.py`) walks each part
in document order, keeping every span event's measure, voice, staff and onset (divisions, backup,
forward, chord and grace notes followed), pairs the ends as MusicXML says, and for each lone end
tries two more readings before calling it lone:

- time order: the same events paired by onset (stops before starts at one time) pair it: class (c);
- cross-voice, stop first: a lone stop and a lone start of the same kind and number, the start
  written later in the same measure in another voice or staff and not later in time: class (c)
  (the number is also taken by another slur overlapping in time, so neither order pairs it alone).

A tie pairs with the next stop of its pitch whose note begins no earlier than the start's note
ends, in the same bar or the next, the same voice's first (a tie may pass over notes between, as a
held note in a figure is written). Pedal `resume` opens a line and `discontinue` closes one (MusicXML
4); `fmn` pairs no pedal mark, so pedal ends are counted but matter to no reading.

Each lone end then gets an automatic pattern class from its context: number reuse (a start while
its number is open), number mismatch (a lone end of the other side with another number would pair
it), at a system or page break, first or last measure, beside an ending or repeat or jump, a tie
whose two notes differ in pitch (respelt, an octave apart, other), with a `continue` trail.

Where the reader's view is given, it is the main checkout's `read_foreign` (Dec 3): `closed.tsv`,
`printed.fmn`, `anew.musicxml`, and every `:open` / `:end` of `printed.fmn` compared with the raw
XML.

Corpora: the catalogue (1,458 files, all MuseScore: 4.5.2 1,355 files, Studio 4.6.1-4.6.5 103), the
working PDF set's truth files (`sets/gen/back`, 298 files; MuseScore Studio 4.7.7 wrote them all,
not the compiler, so nothing there was said in fmn), the repository's two MusicXML fixtures, and
the five open real files r00 r02 (Finale 25), r07 (Dorico 6.2), r11 r14 (Soundslice). The held
real files and the held PDF sets were run for counts only (file, exporter, counts by kind and by
class), never opened.

## Soundslice

### r11: a slur started and never stopped (a)

Part P1, measure 65 L6643: `<slur placement="below" type="start" number="1"/>` on the bar's last
note. The bar ends with a light-light barline and a "D.S. al Coda" instruction; measure 66 is the
Coda (`<coda/>`, `<sound coda="1"/>`) and begins a system. From m66 to m73 every note of voice 1
carries `<slur type="continue" number="1"/>` (21 notes), the last on m73's 4th and last note (the
note at L7209, slur at L7220); m73's voice 2 is a whole bar's rest, m74 is a whole bar's rest, and
from m75 on no note carries number 1 again. No `stop` of number 1 follows anywhere in the part.
(The file's slurs do carry `number`: 1, 2, 3.)

The exporter's rule, from the other 18 slurs of the file (16 in P1, 2 in P2), all closed:

- `start` on the first note, `stop` on the last, `continue` on every note of the start's voice
  strictly between, tied notes included; never on another voice's notes; never on a rest (the one
  rest under the faulty slur, m67 L6788, carries nothing);
- nested slurs take the next number (2 inside 1, 3 inside 2 in voice 2) and close properly inside
  the faulty one (n2 m66 L6703 to m67 L6774; n2 m70 L6913 to m72 L7061; n3 m71 L6982 to m72 L7096);
- every closed slur in P1 is a melisma (its inner notes carry no syllable). The faulty one is not:
  most of its notes carry their own syllable, so it is a phrase mark, the only one in the file, and
  the only slur that crosses a jump (from the bar before "D.S. al Coda" into the Coda).

Where it was meant to end: the `continue`s stop at m73's last note and do not reach m75, so the
exporter's own span ended after m73 L7209 and before m75's first note. Either the end was that note
and a `continue` was written where the `stop` belongs, or the end was on a rest (m73 voice 2 or
m74) and slur notations are never written on rests, so the stop was lost. Both read the same: the
slur from m65's last note to m73's last note. The likely trigger is the slur's crossing of the
D.S./Coda jump (the exporter may walk the notes in playback order, in which m65 is followed by the
segno bar, not the Coda), but one case cannot show it. Sure of: the stop is missing and the
`continue`s say where the span ran. Unsure of: the exact cause.

Minimal reproduction (made-up pitches):

```xml
<measure number="1">
  <note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice>
    <type>quarter</type><notations><slur type="start" number="1"/></notations></note>
  <barline location="right"><bar-style>light-light</bar-style></barline>
</measure>
<measure number="2">
  <direction><direction-type><coda/></direction-type><sound coda="1"/></direction>
  <note><pitch><step>D</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice>
    <type>quarter</type><notations><slur type="continue" number="1"/></notations></note>
  <note><pitch><step>E</step><octave>5</octave></pitch><duration>2</duration><voice>1</voice>
    <type>quarter</type><notations><slur type="continue" number="1"/></notations></note>
</measure>
<measure number="3">
  <note><rest measure="yes"/><duration>4</duration><voice>1</voice></note>
</measure>
<!-- no <slur type="stop" number="1"/> follows -->
```

Rule for a reader: a lone `start` followed by `continue`s of its number ends at the last note that
carries one; doubt the bar of the start (and the end it supplies).

What the reader does today: m65 is not closed; `anew.musicxml` writes the start as a new lone
`<slur type="start" number="16"/>`, so the slur is said open and nothing is doubted. Separately,
every bar of r11 that holds a slur `continue` (m24, m42-m44, m66-m73, m71-m72, m78-m80: all 15 of
r11's `misread` bars) is closed `misread`, because the facts count a `continue` and a bar written
anew has none (reader fault F1 in the stage-3 notes).

r14 (Soundslice): every span paired; its one slur has a `continue` on each of its 7 inner notes.

Held Soundslice files (counts only): r08 1, r09 1, r10 3, r15 4 lone hairpin starts, all of class
number reuse (a hairpin started while its number is open); r13 none. Not looked at.

## Finale (r00, r02)

- r02 P1 m35: a slur from voice 2 (L4429, start, onset 1/2 of the bar) to voice 1 (L4396, stop, a
  later onset), written stop first because voice 1 is written first. P2 m11 L9178 stop (voice 3) /
  L9196 start (voice 4) likewise. Class (c), sure. The reader pairs them (printed `ds5/8)` in voice
  1, `b5/4(` in voice 2), and our own compiler writes the same order: `printed.fmn` compiled again
  gives the stop before the start in both bars.
- r00 P2 m31 L7151: `<pedal line="no" type="start"/>`, the only pedal mark of the file, three bars
  from the end, never released. Class (b), likely: a `Ped.` held to the end of the piece. Not
  certain: the release sign may have been dropped; nothing in the file says.
- r00 writes `continue` and `stop` on the same note (e.g. m30 L6938-6939): the same slur, not a
  lone end.

Minimal reproduction of the cross-voice order (valid MusicXML; the partner is earlier in the file):

```xml
<measure number="1">
  <note><pitch><step>A</step><octave>5</octave></pitch><duration>3</duration><voice>1</voice>
    <type>quarter</type><dot/></note>
  <note><pitch><step>D</step><octave>5</octave></pitch><duration>1</duration><voice>1</voice>
    <type>eighth</type><notations><slur type="stop" number="1"/></notations></note>
  <backup><duration>4</duration></backup>
  <note><pitch><step>B</step><octave>5</octave></pitch><duration>2</duration><voice>2</voice>
    <type>quarter</type><notations><slur type="start" number="1"/></notations></note>
  <forward><duration>2</duration><voice>2</voice></forward>
</measure>
```

## Dorico (r07) and the fixtures

r07: every span paired. The fixtures `crates/fm-transcribe/tests/shapes/musescore.musicxml`
(MuseScore 4.4.0: a pedal `start`, `discontinue`, `resume`, `stop`, paired under MusicXML 4's
meaning) and `crates/fm-score/src/musicxml/testdata/parts-out-of-list-order.musicxml`: none. (MusicXML
written inline in the Rust tests was not scanned.)

Held Dorico files (counts only): r03 and r04 each 9 lone tie ends (`<tied>`: 6 starts, 3 stops),
of classes tie between two pitches, plain, and time order; r05 r06 r12 none. Held: r01 (Finale) none;
r16 (CapXML to MusicXML converter 1.11) one lone tie start.

## MuseScore (catalogue: 4.5.2, Studio 4.6.x; gen: Studio 4.7.7)

Most of MuseScore's lone ends are class (c). Truly lone ones are mostly hairpins and pedal marks.

### (c) Stop written before its start, across voices or staves

MuseScore writes a measure voice by voice (each `<backup>` starts the next), and a span's stop is
written with the voice or staff of the element it ends on. A span from a later-written voice to an
earlier-written one has its stop first in the file:

- slurs: 890 ends in the catalogue (686 cross-voice stop-first, 204 time order), 160 in gen. E.g. 11speb4chz P2 m15: two slurs (n1, n2) from a voice-2 chord at
  L7151 (starts L7163, L7164) to voice 1's note at L7063 (stops L7074, L7075), written stops first;
  number 1 is also used by a voice-1 slur that is open at the start's time (L7013 to L7060), so
  neither strict document order nor plain time order pairs n1.
- hairpins: 827 ends in the catalogue, 152 in gen. A hairpin begun in voice 2 or on staff 2 is
  stopped by a direction written at the end of voice 1's stream (289 of the lone stops of this kind
  sit right before a `<backup>`). E.g. 07940pnrxb P2 m2: a diminuendo n2 begins in voice 2's stream (L2223)
  and its stop is written earlier in the file, in voice 1's stream (L2110), at a later onset.
- ties: 378 drawn tie ends in the catalogue (`<tied>` starts and stops), 74 in gen: a tie from one
  voice into another (02gat1zmcz P2 m12: start L6928 in voice 6, stop L6883 in voice 5, written
  first).
- pedal lines (178), lines of dashes (31), ottava lines (10), brackets (2): the same.

Sure: yes (each paired by time and checked by hand in the examples). The files are valid MusicXML
in practice (every importer we know pairs these), and our compiler writes cross-voice slurs the same
way. The reader pairs all of them and says none alone, except where the partner's bar is closed
(below). A doubting reader must not doubt these.

### (c) Partner in a bar the reader closed

Not a property of the files, but the largest source of wrong "lone" readings today: the reader says
an end alone (`:open` / `:end`) when its partner is in a bar it closed for an unrelated gap. Catalogue:
342 ends (slur 163, tie 128, hairpin 45, dashes 5, trill line 1); gen: 119; open: r02 P1 m29 tie
(L3793 to m30 L3815, m30 closed for a lyric extender), r00 P1 m31 tie (L2163 to m32 L2186), r00 P2
m9 diminuendo (L3399 to m10 L3588, m10 closed). Reader fault F3 in the stage-3 notes.

### (a) Hairpins: stops and starts that do not pair (MuseScore 4.5.2 and 4.6.x)

Catalogue 264 truly lone hairpin ends in 82 files (4.5.2: 80; 4.6.2: 10; 4.6.3: 86; 4.6.4: 1; 4.6.5:
87; the 4.6.x files, 7% of the catalogue, hold two thirds); gen 13. Sub-patterns:

- A stop numbered unlike its start (56 ends). 2mqkfkzcpv (Studio 4.6.3) P1 m21: `crescendo
  number="1"` (L1488), then `stop number="2"` (L1514) in the same bar, and the next hairpin (m22
  L1521) is numbered 3: the exporter's number table took the stop for a new hairpin and gave it a
  free number, leaving 1 and 2 both "open". Sure of the fault; the cause inside MuseScore is
  inferred.
- A stop with nothing open (71 lone stops; 11 at a system break, 4 in a part's first bar), often
  a second stop at the end of a bar: 4zthry9666 P1 m3:
  crescendo n1 (L315), stop n1 (L335), stop n1 again (L373, at the bar's end); m5 the same (L518,
  L570). After it the numbers drift (2, 3, 4) and some hairpin is left open: m7 crescendo n3 (L754)
  is never stopped. 0x2v8043q4 P2 m1 shows the same at a bar's end on both staves (L1624, L1630,
  L1893).
- A start never stopped (105 lone starts; 22 of them in the last bar before a system or page break),
  e.g. 540jtxe49n P1 m39: two stops (L2467 closes the diminuendo of L2393; L2484 a second), then
  m40 (a new system) a diminuendo n1 (L2508) never stopped.
- A start while its number is open (32): two hairpins overlapping with one number (0x2v8043q4 P2
  m2 L1907 diminuendo n1 then L1954 crescendo n1 before any stop of 1).
- A stop at the same onset as a start of the same number on another staff (0ze7rc9ds0 P2 m20:
  staff-1 crescendo L7961 and stop L7979 at one onset, then a staff-2 stop L8235 and crescendo
  L8371 at another single onset): whether the stop belongs to the staff-1 hairpin (giving it a
  length) or ends a zero-length staff-2 one cannot be told from the file. The reader pairs the
  staff-2 stop with the staff-2 crescendo by its own rule.

The likely common cause: MuseScore's exporter writes a hairpin's stop at the hairpin's end, which
for a hairpin ending at a barline is both "the end of this bar" and "the start of the next", and
its per-part table of open numbers then disagrees with what it wrote. Confidence: high that the
output is malformed; low on the exact mechanism (not checked against MuseScore's source).

Minimal reproductions (made-up pitches):

```xml
<!-- stop numbered unlike its start -->
<direction><direction-type><wedge type="crescendo" number="1"/></direction-type></direction>
<note><pitch><step>F</step><octave>5</octave></pitch><duration>4</duration><voice>1</voice>
  <type>half</type></note>
<direction><direction-type><wedge type="stop" number="2"/></direction-type></direction>

<!-- a second stop at the bar's end -->
<direction><direction-type><wedge type="crescendo" number="1"/></direction-type></direction>
<note><pitch><step>E</step><octave>4</octave></pitch><duration>3</duration><voice>1</voice>
  <type>quarter</type><dot/></note>
<direction><direction-type><wedge type="stop" number="1"/></direction-type></direction>
<note><pitch><step>F</step><octave>4</octave></pitch><duration>1</duration><voice>1</voice>
  <type>eighth</type></note>
<direction><direction-type><wedge type="stop" number="1"/></direction-type></direction>
```

The reader says 264 truly lone hairpin and dashes ends alone (`:open` / `:end`) in the catalogue,
and pairs the rest by its own rule (fmn pairs hairpins on a staff); 14 lone hairpin stops it pairs
silently (e.g. the 0ze7rc9ds0 case). Whether its pairing is the intended one is not checked here.

### (a) Hairpins: a stop written again after its hairpin closed (MuseScore, decided 3 Dec)

The commonest of the lone stops above is a hairpin's stop written a second time: a `stop` of a
number whose latest hairpin has already closed, none of that number started since. The scanner
(`dupscan.py`, kept with the stage-4 scratch) finds 51 in the catalogue (MuseScore 4.5.2 16,
MuseScore Studio 4.6.x 35) and 5 in gen (Studio 4.7.7). Of the catalogue's 51: 32 at their bar's
very end, after its last note; 19 in the first stop's bar, 15 one bar on, 17 two or more on; 46 on
the first stop's staff; in 15 crescendos the first stop has no `spread` and the second has one
(4zthry9666 P1 m3: stop L333, again with `spread` L371 at the bar's end). Sure of the fault; the
cause inside MuseScore is inferred (a stop written for the hairpin's end both as this bar's end and
as the next bar's start is our guess).

What the reader does: such a stop closes nothing and loses nothing (its hairpin is already the
file's, start to first stop), so it is read as the file has it, a close of none (`\!:end`), and
**not doubted**, whatever exporter wrote it. A stop whose number matches no hairpin that has closed
(a number no hairpin has had, as `stop number="2"` after `crescendo number="1"`) is still doubted:
the reader cannot tell which hairpin it meant to close, if any. A start of the number ends the run
of stops written again: the next stop is the new hairpin's own. Tests: `doubt_tests.rs`,
`a_hairpin_stopped_again_after_it_closed_is_not_doubted` and
`a_hairpin_stop_whose_number_matches_no_start_is_still_doubted`.

Effect on the reader's count (below): catalogue doubted bars 228 to 191 (hairpin doubts 245 to 194;
hairpin, start missing 79 doubts to 28), gen truth files 23 to 20 (36 doubts to 31). A draft report
to MuseScore, with made-up pitches, is kept with the stage-4 scratch; it has not been sent.

### (a) Lines of dashes: one number for two lines (MuseScore 4.5.2)

Two lines of dashes that overlap get one number. 3r8ztyracd P1 m31: a tempo text in one language
with its line (start L2251) and the same text in another with its own line (start L2259), both
`number="1"`; both stop in m33 (L2503, L2511). Strictly the second start reuses an open number (8
such starts in the catalogue) and the first line is left open; read innermost first, both pair. 22
more dashes ends are numbered unlike their partner (number mismatch, e.g. 4zthry9666 P1 m6 L594), 15
others lone. Sure of the fault. The reader reads 3r8ztyracd as two lines (one named `--1`).

```xml
<direction><direction-type><words>slower</words></direction-type>
  <direction-type><dashes type="start" number="1"/></direction-type></direction>
<direction><direction-type><words>piu lento</words></direction-type>
  <direction-type><dashes type="start" number="1"/></direction-type></direction>
<note><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><voice>1</voice>
  <type>whole</type></note>
<direction><direction-type><dashes type="stop" number="1"/></direction-type></direction>
<direction><direction-type><dashes type="stop" number="1"/></direction-type></direction>
```

### (a) Slurs (few)

Truly lone in the catalogue: 12 ends; gen: none.

- Number reuse (3): wd5advhzza P2 m9: a slur from staff 2 voice 5 (start n1 L4431) runs, likely,
  into m10 (stop n1 L4544, staff 1), and voice 6's own slur in m9 (L4493 to L4507) is also numbered 1 while
  the first is open. Also m32 L8979; aj6bnz8nsr P2 m36 L12018. Malformed (two open slurs share a
  number); the reader pairs them by voice.
- Number mismatch (2): 04jjjfcrpr P2 m20: one note carries `stop number="2"` twice (L4671, L4672);
  the slur begun in m19 (n3, L4585) is never stopped: one of the two stops should be number 3.
  Likewise p4fgwm6spc P2 m18 L6947.
- Before a system break (258gpte6z7 P2 m27 L12521) and two others (p4fgwm6spc P1 m17 L1264,
  t8j4fpxt46 P2 m27 L17086): not looked at closely.
- Class (b): pzvx84cvb6 m83 (backward repeat, the second ending next): slurs begun before the
  repeat in P1 (L3388, L3389) and slurs ending on it with no start in P2 (L7007) and P4 (L14197):
  slurs into the first bar of the repeat / the second ending. The reader closes the bar.

### Ties

Truly lone drawn ties: catalogue 96 ends, gen 41.

- (a) Tie between notes an octave apart, an ottava line starting between them (10 catalogue, 6
  gen): jcw4smb1g4 P2 m19 L9139 (start) to m20 L9398 (stop), `octave-shift type="down"` at L9232
  between; 7ah2wj33a8 P2 m20 L10754 to L10811. MuseScore writes sounding pitch, so the two notes are
  written alike and sound an octave apart; MusicXML ties join one pitch. Malformed; the intended
  reading (a tie at the written pitch) is clear. The reader says both ends alone.
- (a) Tie onto another spelling (27 catalogue, 8 gen): 7qt2bp3dfc P2 m6 L1779 to L1797 (a sharp
  tied to a flat of the same sound). Malformed strictly; the reader pairs it.
- Tie between two different pitches (15 catalogue): e.g. 4hcawzsgst P2 m42 L18892 to m43 L19253;
  among grace notes, jcw4smb1g4 P2 m31 (L13328-L13392). Cause not established.
- (b) into an ending or across a repeat (2 catalogue, e.g. pzvx84cvb6 m83 at the backward repeat);
  at the end of a part (2).
- Plain lone ties (40 catalogue, 25 gen): not sampled closely.

```xml
<!-- tie into an ottava: two sounding pitches -->
<note><pitch><step>C</step><octave>5</octave></pitch><duration>4</duration><tie type="start"/>
  <voice>1</voice><type>half</type><notations><tied type="start"/></notations></note>
<direction><direction-type><octave-shift type="down" size="8" number="1"/></direction-type></direction>
<note><pitch><step>C</step><octave>6</octave></pitch><duration>4</duration><tie type="stop"/>
  <voice>1</voice><type>half</type><notations><tied type="stop"/></notations></note>
```

### Pedal marks

MuseScore writes the `Ped.` sign and the release star as `pedal start` / `stop` with
`line="no" sign="yes"`, and no `number`. Two pedal marks that overlap (6bsmh1qxd9 P2 m1: `Ped.` at
L3406 and L3482, stars at L3515 and L3565, at 0, 6, 8 and 12 of the bar's 12 divisions) cannot be paired; 114 lone
starts in the catalogue are of this kind, 74 other lone ends are stars with no `Ped.` or the
reverse. Class (a) for the missing numbers; harmless to `fmn`, which writes each pedal mark where it
stands and pairs none.

## Counts

Lone ends per corpus, from the raw XML (this scanner). `c`: lone only under strict document order,
the partner found in time order or cross-voice (class (c)); `t`: truly lone (classes (a) and (b)).
Ties are the drawn `<tied>` ends (the sounded `<tie>` ends run alongside and are not counted twice).
Pedal ends do not concern `fmn`'s reading. Blank: none.

Catalogue (1,458 files; 501 with a lone end of any kind):

| exporter (files) | slur c / t | tie c / t | hairpin c / t | dashes c / t | ottava c / t | pedal c / t | other |
|---|---|---|---|---|---|---|---|
| MuseScore 4.5.2 (1,355) | 727 / 7 | 336 / 94 | 779 / 80 | 31 / 35 | 10 / 6 | 178 / 173 | bracket 2 / 0, trill line 0 / 1 |
| MuseScore Studio 4.6.2 (14) | 20 / 0 | 4 / 0 | 4 / 10 | | | | |
| MuseScore Studio 4.6.3 (52) | 66 / 0 | 24 / 0 | 14 / 86 | 0 / 4 | | 0 / 14 | |
| MuseScore Studio 4.6.4 (2) | 2 / 0 | | 0 / 1 | | | | |
| MuseScore Studio 4.6.5 (34) | 75 / 5 | 14 / 2 | 30 / 87 | 0 / 7 | | 0 / 6 | |
| MuseScore Studio 4.6.1 (1) | | | | | | | |

gen, the working PDF set's truth (298 files, MuseScore Studio 4.7.7; 90 with a lone end): slur 160 /
0, tie 74 / 41, hairpin 152 / 13, dashes 0 / 2, ottava 2 / 5, pedal 44 / 52.

Open real files: r00 (Finale 25) pedal 0 / 1; r02 (Finale 25) slur 4 / 0; r07 (Dorico 6.2) none;
r11 (Soundslice) slur 0 / 1; r14 (Soundslice) none. Fixtures: none.

Held (counts only, every class together; tie and tie-sound ends both counted here, as the counts
tool prints them): real r03, r04 (Dorico 6.2) 18 each, ties only; r08 1, r09 1, r10 3, r15 4
(Soundslice) hairpin starts, number reuse; r16 (CapXML converter) 2, a tie start; r01 r05 r06 r12
r13 none. PDF sets (all MuseScore Studio 4.7.7): `held` 197 files, 71 with a lone end, 444 ends
(time order 248, cross-voice 132, other 24, number reuse 24, system break 8, plain tie 7, end of part
1); `fresh` 296 files, 96, 678 (time order 482, cross-voice 128, number reuse 19, other 23, respelt
tie 16, system break 7, plain tie 3); `fresh2` 276 files, 88, 658 (time order 329, cross-voice 126,
number reuse 72, other 58, system break 34, plain tie 24, respelt tie 8, tie between pitches 4,
octave tie 2, start of part 1).

### The reader's own count of doubted bars

The reader (`fm_score::musicxml::foreign`, stage 3) pairs by time and across voices, so class (c)
never reaches it, and an end whose partner is in a bar it closed is not doubted. What is left it
reads as best it can and doubts (`Score::doubts`, `tools/same/facts_check.py`'s "Doubted" section):
a bar is doubted, never closed, for a span end with no partner. A lone tie end is doubted only where
no convention explains it (a seam of the playing order, a tie left to ring), and a hairpin's stop
written again after its hairpin closed is not doubted (above). Pedal marks are not spans to the
reader. Counted on 3 Dec, after the rule for stops written again:

| corpus | files | bars | doubted bars | doubts | by kind (doubts) |
|---|---|---|---|---|---|
| catalogue, MuseScore 4.5.2 | 1,355 | 75,302 | 54 (0.07%) | 81 | hairpin 41, dashes 24, tie 11, ottava 4, trill line 1 |
| catalogue, MuseScore Studio 4.6.x | 103 | 5,455 | 137 (2.51%) | 164 | hairpin 153, dashes 11 |
| gen truth files, MuseScore Studio 4.7.7 | 298 | 15,725 | 20 (0.13%) | 31 | tie 14, hairpin 12, ottava 3, slur 2 |
| open real, Soundslice (r11, r14) | 2 | 144 | 1 | 1 | slur 1 (r11 m65: stop missing, ended on its last `continue`) |
| open real, Finale 25 (r00, r02) | 2 | 73 | 0 | 0 | |
| open real, Dorico 6.2 (r07) | 1 | 30 | 0 | 0 | |
| held real (12 files, counts only) | 12 | 668 | 9 | 10 | hairpin, stop missing 9; tie, stop missing 1 (r08 1, r09 1, r10 3, r15 3, r16 1 bars) |

Catalogue by kind and missing end (bars / doubts): hairpin, stop missing 142 / 166; hairpin, start
missing 24 / 28 (67 / 79 before stops written again went undoubted); dashes, stop missing 13 / 18; dashes, start missing 12 / 17; tie, start missing
7 / 9; tie, stop missing 2 / 2; ottava, stop missing 3 / 3; ottava, start missing 1 / 1; trill
line, start missing 1 / 1. No slur end in the catalogue is doubted. Of the catalogue's 21 tie ends
the reader says alone, 11 are doubted and 10 are explained by a convention.

The reader's counts are lower than the scanner's "truly lone" column: the scanner counts ends, the
reader bars; the reader pairs hairpins by time where the scanner pairs by number in document order;
ends in bars closed for another reason are not doubted (the bar is already closed); and pedal ends
are not counted.

## Uncertain

- r11: whether the slur's intended end is m73's last note or a rest after it, and whether the
  D.S./Coda crossing is the cause (one case).
- r00: whether the lone `Ped.` is held to the end on purpose or its release was dropped.
- MuseScore hairpins: the mechanism inside the exporter (inferred from the numbers it writes, not
  from its source); and, for stops and starts at one onset on two staves, which hairpin a stop
  belongs to.
- MuseScore ties between two different pitches (not octave, not respelt), and the plain lone ties:
  not sampled closely enough to name a cause.
- The held Soundslice files' lone hairpin starts and the held Dorico files' lone ties: seen as
  counts only; whether they share r11's or MuseScore's causes is unknown.
- Time-order pairing puts stops before starts at one onset; a span of length zero written start
  first would be read otherwise. The cross-voice rule pairs within one measure only.
- The comparison with the reader maps `printed.fmn`'s bars to measures by order; a part whose
  measures the printer skips would shift it (none seen: every said end in the open corpora matched
  a raw end or a closed partner).
