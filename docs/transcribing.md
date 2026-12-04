# Transcribing a public-domain score by hand

When a piece we want has no free MusicXML (no OpenScore, no CC0 upload),
we write it out from a public-domain edition ourselves. The transcription
is kept as text (`score.fmn`, "Fermata notes"), compiled to MusicXML by
`fermata-cli transcribe`, proofed against the scan page by page, and
committed with a note of where it came from. The text is what is edited;
the MusicXML is always its output (`tests/transcribed.rs` checks the two
agree).

Built 2026-11-22 for Mozart's "Voi che sapete": `crates/fm-transcribe/src/lib.rs`
(the compiler and its unit tests), `scripts/transcribe-proof.mjs` (the
proof), `apps/fermata-cli/tests/transcribed.rs`, `fixtures/transcribed/`,
and the `transcribe-score` skill (`.claude/skills/transcribe-score/`).

## May we?

A transcription copies two things, and both must be free:

1. **The work**: the music and the words. Free when the composer and the
   lyricist died more than 70 years ago (the rule in the EU and the UK)
   *and* it was first published before 1931 (the US rule as of 2026: a
   year's works come free on 1 January 95 years on). Mozart (d. 1791) and
   Da Ponte (d. 1838) are free everywhere.
2. **The edition we copy from**: a piano reduction is an arrangement and
   the arranger has rights in it, and so does an editor who adds to the
   text; a translation is the translator's. The source must be published
   before 1931 *and* its arranger, editor and translator must have died
   more than 70 years ago (before 1956 for 2026). IMSLP's "Public Domain"
   tag is where to start, not the end: read the file's Arranger and Editor
   fields. Take the original-language words only, unless the translator is
   free too.

What we add ourselves (the encoding, a playing tempo in `<sound>`) is ours,
and a transcription goes in as CC0 1.0. The scan is never committed: it
lives in git-ignored `fixtures/private/sources/<name>/`.

## The workflow

1. **Choose the source** on IMSLP: a vocal score (voice and piano) from
   before 1931 whose arranger is long dead, else a full score to reduce
   (a reduction we make is ours, but takes far longer and must be
   proofed by ear too). Record its IMSLP index (#NNNNN), publisher, plate,
   year, editor/arranger and pages.
2. **Fetch it** into `fixtures/private/sources/<name>/source.pdf`, and cut
   the pages wanted to images: `pdftoppm -r 150 -png -f 98 -l 103
   source.pdf fixtures/private/sources/<name>/p` (300 dpi reads best).
   Read the music a bar or two at a time, never a whole page:
   `scripts/transcribe-guide.py layout p-*.png` lists every staff and its
   barlines, and `scripts/transcribe-guide.py crop p-098.png X0 X1 Y0 Y1 TTB
   out.png 1.25` cuts bars out with every line and space of each staff
   named in the margins, so a pitch is read against a named line, not
   counted; zoom (a last argument of 2 or more) on any note in doubt. On
   Voi che sapete this caught a wrong left-hand note the eye had read twice.
   IMSLP serves a file's PDF without its bot check from
   `https://vmirror.imslp.org/files/imglnks/usimg/<a>/<ab>/IMSLP<index>-<file name>`,
   `<a>/<ab>` being the hash path in the file's own `/images/<a>/<ab>/` URL
   (the API's `prop=imageinfo` gives it).
3. **Write `score.fmn`**: the header by hand (metadata, parts, key,
   time, clefs, tempo; no bars), then the bars by the API (next section),
   which costs a dollar or two a song where an agent session reading the
   crops itself cost about $20 for Voi che sapete. By hand, the agent
   writes system by system as the source sets them
   (`bar N system` on each system's first bar), so the proof lines up.
   Write a voice in the clef singers read today (treble, a tenor's
   treble8), not an old edition's soprano or alto C clef: the pitches are
   the source's, the clef is the reader's.
   Compile after every system: `cargo run -p fermata-cli -- transcribe
   fixtures/transcribed/<name>/score.fmn`. It refuses a bar whose voices
   do not fill it, lyrics that do not fit the bar's sung notes, a tie onto
   another pitch, a slur or hairpin left open, and names the bar and line.
4. **Proof it**: `node scripts/transcribe-proof.mjs
   fixtures/transcribed/<name>/score.musicxml target/proof/<name> --source
   fixtures/private/sources/<name>` engraves the transcription on the
   source's systems and sets each page beside the scan in
   `target/proof/<name>/index.html`. Read it system by system against the
   scan: pitches, rhythms, accidentals (the compiler shows them by the key
   and the bar, so a wrong one is a wrong pitch in the text), ties, slurs,
   dynamics, words. Publish the page as an artifact for the owner's look.
5. **Open it as the player does**: `FERMATA_OPEN_SCORES="$PWD/fixtures/transcribed"
   FERMATA_OPEN_SCORES_ONLY=1 cargo test -p fermata-cli --test open_scores`,
   and `fermata-cli inspect` (bars, key, the sung part and its range).
6. **Commit** `score.fmn`, `score.musicxml` and `SOURCE.md` (Source:,
   Public domain because:, Licence of this transcription:, which the test
   asks for) under `fixtures/transcribed/<name>/`, and add a row to
   `fixtures/transcribed/README.md`.

## Reading by the API

What an agent session spends on a transcription is mostly re-reading: every
call reads the whole session again, its instructions and every crop viewed
so far, and Voi che sapete took 211 calls at a median 367k tokens, $31.50 at
list prices ($20 of it the reading and proof). Reading one system per API
request, with nothing in it but the format, the header, the bar before and
that system's crops, keeps every request at a few thousand tokens:

1. `scripts/transcribe-guide.py bars - p-*.png` lists the systems it finds
   on the pages (staves joined by a system's opening line, barlines that
   cross every staff); then `scripts/transcribe-guide.py bars WORK p-*.png
   --from 1:3 --to 4:4` writes the piece's systems' crops, a bar each
   enlarged 1.4 times (`--per-crop`, `--scale`: what read best below),
   lines and spaces named, bars numbered, and `WORK/systems.json`. No
   coordinate is typed: on Voi che sapete it found the 79 bars in the 16
   systems the hand count did.
2. `python3 scripts/transcribe-read.py WORK header.fmn score.fmn` asks
   the API for each system's bars (`--model`, default
   `claude-fable-5-2`, the best reader measured; `--effort`, default `high`;
   `--via batch` reads every system in one Message Batch at half price), compiles the piece so
   far after every answer, and sends a refused answer back once with the
   compiler's words (`--retries`). A system still refused stops the run
   (exit 1) with its reading in `WORK/read/sNN.refused.fmn` and the
   refusal in `sNN.error`: correct the reading, save it as `sNN.fmn` and
   delete the `.error`, or run again to read it afresh. Accepted systems
   are kept and not asked again, but compiled again with what comes before
   them on every run, so a correction upstream that breaks one stops the
   run there; `--only A-B` reads systems again. Something a system leaves
   open (a tie, a slur, a hairpin) waits for the next system only when it
   was opened in that system. Every call's usage and cost goes to
   `WORK/read/usage.jsonl`. `--dry-run` sends nothing; `--replay DIR`
   takes the answers from `DIR/sNN.txt` (the tests). Two routes to the
   model (`--via`): `api`, the SDK with `ANTHROPIC_API_KEY` (a cloud
   environment's variable: Anthropic's hosts take no network secret;
   `pip install -r scripts/transcribe-requirements.txt`), or `claude`, a
   `claude -p` per request on the account Claude Code is signed in with,
   from an empty directory with no tools, MCP servers, settings or skills
   and the script's own system prompt (a test crop: 1.9k tokens in). The
   default is `api` where the key is set, else `claude`.
3. With Audiveris's reading as the draft (`--draft`, below), check by
   eye the bars where the result disagrees with Audiveris; without it,
   read twice and check where the two readings disagree. Where every
   reading agrees against yours, look again at yours. Then the proof
   (step 4) and the opening (step 5) as ever: the agent's part is the
   source, the header, the flagged bars, the proof and the corrections.

Which model and effort read well enough is measured, not assumed:
`python3 scripts/transcribe-eval.py CHECKED.fmn CANDIDATE.fmn --bars`
compares two transcriptions note by note (onset, spelt pitch, length per
bar and staff) and syllable by syllable, and prints the share right and
every bar that differs. Voi che sapete, checked by hand against its scan,
is the answer key. Measured on 2026-11-22 and 2026-11-23 through
`claude -p` (list prices; 79 bars, 1,228 notes, 175 syllables), every row
scored again against the key as corrected on 2026-11-23 (below):

| Reading | Notes right | Bars right | Syllables right (by letters) | Cost |
| --- | --- | --- | --- | --- |
| Audiveris alone, no OCR (below) | 90.4% | 8 | 0 | $0 |
| Audiveris with the LSTM patch (below) | 91.3% | 8 | 121 (132) | $0 |
| Opus 5.5 high, two bars a crop | 91.5% | 44 | 166 (169) | $5.18 |
| Opus 5.5 high, a bar a crop at 1.4× | 96.3% | 57 | 171 (173) | $3.44 |
| the same, its bars that disagree with Audiveris settled (`transcribe-settle.py`) | 98.0% | 63 | 171 (173) | $3.44 + $1.25 |
| Opus 5.5 high correcting Audiveris's draft (`--draft`), no words in it | 98.3% | 70 | 174 (175) | $2.72 |
| **Opus 5.5 high correcting the patched Audiveris's draft, its words in it** | **98.6%** | **72** | **174 (175)** | **$2.71** |
| Haiku 5.5 high correcting Audiveris's draft, the legacy OCR's words in it | 99.3% | 59 | 153 (155) | $0.39 |
| Haiku 5.5 high correcting Audiveris's draft, no words in it | 98.0% | 55 | 158 (165) | $0.44 |
| Haiku 5.5 high correcting the patched Audiveris's draft | 97.8% | 57 | 160 (163) | $0.52, and one slur closed by hand |

Opus on the patched Audiveris's draft is the best reading: every word
right by its letters (the one miss is a comma, "ler,"), and of its 7
wrong bars 5 are how a chord's length is written where a second voice
starts under it (bars 29, 33, 51, 59, 62), one a chord's pitches (58)
and one a run Audiveris misread and the model kept (bar 54's voice,
B♭4 for C5). The compiler wrote apostrophes straight then, whatever the
draft had (the OCR's `’`; since 3 Dec 2026 it keeps them as written). Haiku reads the notes as well (97.8 to
99.3% in three runs) and the words worse: it copies the draft's joined
syllables ("cerco", "tremo", "avvam") and misreadings ("vò" for "rò"),
and on the patched draft's system 13 it left a slur open from the
system before four times running, which the compiler refused, until
the one `(` was deleted by hand.

**The key had more errors.** Of the bars where Opus and Audiveris agreed
against it, ten more were the key's, each measured on the scan (the
noteheads' rows against the staff lines'): bars 54 and 56's
right-hand chords, the ties into them, 60, 61, 62 and 76 to 78
(SOURCE.md lists them). Seventeen bars of a careful hand transcription
in all, every one found where independent machine readings agreed
against it: the readings are a check on a person as much as the
reverse.

Low effort on
Opus failed the compiler twice on one system and saved little. Skipping
the model on the 54 bars where Audiveris's rhythm adds up in every voice
was measured and dropped: 7 of them were still wrong, and a sung bar
needs the model for its words anyway. Also tried on bars 51–63 only: medium effort read worse (41 notes wrong
there, against 30 at high) for little saving; Sonnet 5.5 read as well as
Opus and cost more. The cost is the thinking (the first run's $5.18 was
$4.63 of output tokens); correcting a draft thinks about half as much as
reading from nothing.

**The way to read a score, then:** Audiveris (free, a minute), its
MusicXML to a draft (`transcribe-xml2fmn.py`), the API correcting the
draft a system at a time (`transcribe-read.py --draft`, about $2.70 a
song), then by eye only the bars where the result disagrees with
Audiveris (`transcribe-eval.py AUDIVERIS.musicxml RESULT.fmn --bars`):
on Voi che sapete 39 bars, holding all 7 bars the result still had
wrong. Against about $20 for an agent session reading every bar, and
more accurate: the hand transcription itself had 17 wrong bars, found
where the machine readings agreed against it, and corrected; the table
is scored against the corrected key.

### The bench: sixteen answer keys

One aria is too few to tune a pipeline on (its own key turned out to be
wrong in 21 bars). `scripts/transcribe-bench.py` measures it on sixteen
songs for voice and piano (`scripts/transcribe-bench.json`): Italian,
German, French and English, prints from 1786 to about 1910, each a scan on
IMSLP and a checked transcription, fourteen of them the OpenScore Lieder
Corpus's (CC0; the When in Rome repository at the commit the player's
seed reads). `prepare --corpus DIR` fetches the scans, renders the
song's pages, writes each key and a header made from it; `audiveris`
reads them (with the LSTM patch); `crops` cuts the bars where Audiveris
found them and says whether as many bars were cut as the key has; a
reading is `transcribe-read.py` on the song's folder; `score RUN` scores
every song. Everything lands in git-ignored `fixtures/private/bench/`.

Each song's best reading so far (2026-11-24: Opus 5.5 high on the patched
Audiveris's draft, then one recheck; 15 songs, 570 bars; Paradis's oblong
1786 print Audiveris cannot lay out), about $110 of model calls over every
run of the bench. "As heard" counts a note right on whichever of the
piano's staves it was written (`transcribe-eval.py`'s `recall_heard`): 57
of the notes counted wrong were the right note in the other hand, most of
them Chausson's.

| Song | Notes right | As heard | Bars right | Syllables right |
| --- | --- | --- | --- | --- |
| Voi che sapete (our key) | 99.8% | 99.8% | 76/79 | 174/175 |
| Schubert, Ständchen | 99.8% | 99.8% | 49/59 | 149/159 |
| White, When the Swallows | 99.6% | 99.6% | 26/39 | 109/113 |
| Burleigh, Go down, Moses | 99.4% | 99.4% | 36/41 | 87/92 |
| Hensel, Bitte | 99.3% | 99.3% | 14/21 | 100/104 |
| Kralik, Maiglöckchen | 98.9% | 98.9% | 23/25 | 48/49 |
| Gray, Sleep on | 98.4% | 98.4% | 41/50 | 166/171 |
| Brahms, Liebesklage des Mädchens | 98.4% | 98.4% | 19/23 | 65/66 |
| Mayer, Du bist wie eine Blume | 96.3% | 96.3% | 17/32 | 80/87 |
| Schumann, Dein Angesicht | 95.8% | 95.8% | 17/31 | 89/96 |
| Chaminade, Bleus | 95.7% | 95.7% | 12/36 | 132/136 |
| Chausson, Sérénade italienne | 92.2% | 98.1% | 21/36 | 96/102 |
| Wolf, Unfall | 91.7% | 91.7% | 14/31 | 89/90 |
| Fauré, Barcarolle | 91.4% | 91.4% | 13/42 | 99/120 |
| Lang, Der Wanderer an die Quellen | 91.0% | 91.5% | 17/25 | 80/82 |
| **all** | **96.6%** | **97.2%** | **395/570** | **1563/1642** |
| Audiveris alone | 53.3% | 53.5% | 79/571 | 861/1642 |

The four songs added last (Brahms, Lang, Hensel, Kralik) were read once
with nothing tuned on them: 95.9% of their notes, 73 of 94 bars, 293 of 301
syllables, as the eleven before them (96.0%), so the pipeline is not fitted
to its bench. Fauré's first page, cut right once a system Audiveris takes
for two staves is replaced by the guide's own, went from 80.8% to 91.4%.

**One reading is noisy, and two alike do not vouch for each other.** The
same pipeline run again on the five hardest songs moved each by one to
five points either way (Mayer 96.3 and 95.5, Wolf 91.7 and 86.4, Chausson
92.2 and 95.1, Chaminade 95.7 and 96.2, Schumann 95.8 and 94.1). Bar by bar
and part by part over those five, a single pass is right in about 75%; the
two passes agree on 77%, and where they agree 11% are still wrong, since
both read the same crops over the same draft with the same model; where
they differ, one of them is right in 54%. So a second pass of the same
kind neither settles a bar nor certifies one.

**Haiku 5.5 does not read well enough** on a mixed set: read by Haiku and
rechecked by Opus, the aria 97.0%, Ständchen 93.3%, Gray 93.9%, Mayer
82.6%, Schumann 80.1% (the rest were not run). Opus stays the reader.

What the bench found, each now mended: the crops' own system finder
worked on the aria's scan alone (they are cut where Audiveris found the
bars, `transcribe-guide.py --omr`, a courtesy key's sliver no bar); the
margin names took the header's opening clefs (now each crop's, as
Audiveris found them in force) and each line's mean height along the page
(a photographed print's lines rise up to two staff spaces across it; now
the height where the crop is); the reading asked for the first line of
words only (now every verse in the voice's language, no translation).
Then, mended too: a clef changed within a bar (the crop's right margin
names the lines for the clef in force at its end, and the request says
so: Wolf 84% to 89%); the key signature in force spelled out in every
request with the notes it alters, and a key change Audiveris reads passed
on to be checked; an Audiveris bug that left Fauré's first page with no
system (`ClustersRetriever`, in the patch); a tie an earlier system left
open onto a note the next does not start with, taken away from the
earlier bar rather than refusing the next system for ever (Chausson
stopped at its system 15 twice). What it still finds: Fauré's first page
still cut two bars short (Audiveris takes its third system for two
staves and one bar), a missed clef change (a small clef Audiveris did not
see), and in the songs that read well, grace notes, voicing and a missed
accidental, which no pitch check sees; between two runs of one song the
notes move by a point or two.

`scripts/transcribe-verify.py WORK READING --omr BOOK` checks a reading's
pitches against the noteheads Audiveris found, line or space, no
accidentals or rhythm: a note with no head at its place is flagged. On
the aria it caught both wrong pitches (one a run copied from Audiveris)
with 3 false flags; across six songs it flagged 46 bars, 16 of the 42
with a wrong note, the false ones mostly heads Audiveris missed on ledger
lines or in chords. A narrow check, not a substitute for reading the bars
where the model and Audiveris disagree.

**Read again with the evidence** (`scripts/transcribe-recheck.py WORK
HEADER READING OUT --omr BOOK`): the bars the check flags go back to the
model, a system at a time, each with its crop, its reading and the
evidence (on which staff a note is written with no head at its line or
space, and where the page has heads), and come back rewritten where they
compile. On ten songs of the bench (2026-11-23), after Audiveris's
spurious clefs were also filtered out (a clef within a system taken only
where Audiveris grades it 0.6 or more): 96.3% to **97.3%** of the notes,
289 to 302 bars of 434 right, no song worse (Mayer 91.7% to 96.3%, Wolf
89.0% to 91.7%), for $6.26 in all, about 60 cents a song. A second pass
gave nothing more (97.3%, $3.84): what stays flagged is mostly heads
Audiveris missed, which the model rightly keeps. So the pipeline is the
reading on Audiveris's draft, then one recheck.

### Towards a reading to trust

Where this is going (planned 2026-11-24; what is measured is marked so).
No reader gets every bar right unaided, so the aim is not a perfect
reading but one that knows which of its bars to trust:

- the voice's line and its words, at most one error a song;
- the piano as heard, 99.5% of its notes or better;
- every bar either accepted by the machine, the accepted bars measured on
  the bench as wrong in under 0.5%, or shown to a person, worst first.

What stands in the way is above: readings alike make the same mistakes
(the draft's, the crops', the model's), and the one check there is sees
only whether a pitch has a notehead at its line. So the plan is readers
that differ, a check that sees the whole bar, and a measured rule for what
is accepted (what came of steps 1 to 3 is below the list):

1. **Readers that differ in what they are given**, not only in their
   dice: Opus on Audiveris's draft (today's); a reading with no draft, on
   crops twice the size; a reading by another model. What counts is how
   often bars all three agree on are wrong, against the 11% of two passes
   alike.
2. **Engrave and compare.** A bar's reading is engraved (Verovio, as the
   proof page does) and set under its scan; the model is asked only what
   differs. Finding a difference between two pictures is an easier task
   than reading one, and it sees what the notehead check cannot: rhythm,
   accidentals, ties, voices, words. The compiler and the notehead check
   stay as the free gates before it.
3. **Settle by the bar, with the evidence.** A bar the readers differ on,
   or the comparison faults, goes to one request with the bar enlarged,
   each reading of it, the noteheads found and the comparison's words.
4. **The music's own consistency, as flags only**: a passage printed
   twice read two ways, the voice against the piano doubling it, an
   accidental foreign to the key and its neighbours. Nothing is corrected
   by rule.
5. **The layout agreed before reading**: systems and bars a page counted
   by Audiveris, by the guide's own finder and by one request a page, the
   run stopped where they differ (Paradis, and Fauré's first page, were
   whole pages misnumbered).
6. **Calibrate, then hand over.** On the bench, the error rate of the
   bars that pass everything decides whether they are accepted unseen; the
   rest go to the proof page in order of doubt.

**Measured 2026-11-24** on the five hardest songs (Mayer, Wolf, Chausson,
Chaminade, Schumann; 166 bars, 3,492 notes; about $85 of model calls):

| Reading | Notes right | As heard | Bars right |
| --- | --- | --- | --- |
| Opus 5.5 on the draft, its best run | 94.2% | 95.8% | 81/166 |
| Opus 5.5, no draft | 89.8% | 91.5% | 59/166 |
| Fable 5.2 on the draft | **97.2%** | **97.8%** | 102/166 |
| the same, settled against the no-draft reading | 97.1% | 97.7% | 103/166 |

- **The reader is Fable 5.2** (`transcribe-read.py --model
  claude-fable-5-2`, then the one recheck): better on every song (Wolf
  91.7 to 95.3%, Schumann 95.8 to 97.9%, Chausson 92.2 to 97.1%), $3 to $6
  a song where Opus is $2.50 to $4. What it still gets wrong, against the
  keys: accidentals (23 notes, 15 of them Wolf's), a line or space off (20,
  15 in one stretch of Chaminade), notes too many (24, 15 Chausson's), a
  beat or a length (22), notes missing (13, 9 of them Mayer's, where the
  key writes a double-stemmed note twice and the print once).
- **Unlike readers that agree can nearly be trusted**
  (`transcribe-agree.py KEY READING...`): by the notes as heard, a bar of a
  part, two Opus passes alike agree on 77% and are right in 88.9% of it;
  Opus with no draft and Fable agree on 68% and are right in 96.6% (7
  wrong of 207); all four readings on 61%, right in 98.4%. Of those 7,
  three are the key's own choices and one a print that can be read two
  ways, so the true figure is 1 to 2% wrong: near the target, not at it.
- **The keys are not the print.** The words every reader agrees on
  differ from the key in the same 19 places whichever readers are
  compared: the key modernises ("Muth" to "mut", "dass" to "das"). Past
  about 98% the bench cannot say who is right without the scan, bar by
  bar.
- **Settling by a second reading gains nothing**
  (`transcribe-settle.py`, Fable shown the crop and both readings, $9.70):
  where the two differ Fable was mostly right already, and where it was
  wrong the other reading does not save it.
- **Engrave and compare** (`transcribe-compare.py`, a bar's reading
  engraved by `transcribe-engrave-bars.mjs` beside its crop): what the
  checker is decides it. Opus checking Opus's Wolf found 3 of its 17 wrong
  bars ($1.91); Fable checking the same reading found 11, none of them
  falsely ($6.23); Fable checking Fable's own readings found 3 of 9 wrong
  bars in Wolf and 6 of 14 in Chaminade with 4 false alarms ($12), and the
  bars it faulted read again with its words (`transcribe-recheck.py
  --compare`) moved Wolf from 95.3 to 95.1% and Chaminade from 97.5 to
  98.1%. A reader passes its own mistakes: at $6 a song, more than a
  reading, it is not worth its place behind the best reader. It stays as
  a tool for checking a weaker reading with a stronger model.

So no bar is accepted unseen on a hard print, and the plan's fallback
stands: the machine orders a person's proofing. `transcribe-doubt.py WORK
READING OUT --other READING2 [--compare V.json] [--omr BOOK]` gives each bar
points (another reading with other notes 2 a part, other words 1, the
comparison's fault 3, a pitch with no notehead 1 a staff) and writes a page of the doubted bars,
worst first, crop beside engraving with the reasons. On the five songs,
with the no-draft reading and the notehead check, nothing speaks against
53 of the 166 bars and 47 of those match the key (three of the six that do
not are Mayer's double stems); the other 113 are to be looked at, 72 of
them right already. On a clean print far fewer bars are doubted. What is
not built: the consistency flags (step 4), the layout agreed three ways
(step 5). What would help most next is a reader that differs in kind from
a model reading crops (Audiveris's own notes are too poor to vote), and
keys corrected to their prints where the readers agree against them.

**Cost and the keys, measured the same day.**

- *Effort.* Fable at medium effort costs $1.86 to $2.85 a song against
  $3.25 to $4.48 at high, and read four of the five songs at 95.1% of the
  notes where high read 97.3% (Wolf 95.4 to 88.6%, Mayer 98.1 to 96.1%,
  Schumann and Chaminade the same; one run each; Chausson's stopped at a
  system the compiler refused). High stays for hard prints; medium is not
  yet tried on clean ones.
- *No recheck after Fable.* Its readings score 97.5% before the Opus
  recheck and 97.3% after: the step is dropped when Fable reads.
- *Batch.* A Fable reading is about $4.40 a song at high effort, most of
  it output tokens; through the Batch API (`transcribe-read.py --via
  batch`, half price, needs a key) about $2.20. The route's rounds are
  tested with replayed answers; it has not met the live endpoint, and
  what the systems lose by being told a draft's bar before them, not the
  reading's, is not measured.
- *The keys corrected to the print.* `transcribe-bench.json` now names,
  per song, units left out of the scoring because the key was checked
  against the scan and is not what is printed, or the print reads two
  ways (`key_differs`: Wolf 21, Schumann 5, Chausson 29), and words the
  key modernises (`print_words`: Mayer's "Muth" and "dass", Schumann's
  "roth"); `transcribe-eval.py --skip --respell` apply them. (A skipped unit
  goes with its words, so the totals scored since count 1638 syllables,
  not the table's 1642; an entry that matches nothing is said.) A third
  measure, "sounds", counts a note by pitch and onset alone, a
  double-stemmed note once, since editions and readers write those once
  or twice: Fable on the five songs 97.3% of the notes, 97.9% as heard,
  98.5% by sounds.
- *An open model as the second voter.* homr (AGPL, CPU, 17 s a page,
  notes only) as it is reads 89.0% of the notes over 15 songs where
  Audiveris reads 53.3%, and a bar of a part on which Fable and homr
  agree (76.5% on the five hardest) is right in 96.6%, as with the paid
  no-draft reading; all three agreeing, 99.5%. So the free reading
  replaces the paid second one, and fine-tuning it is designed in
  `docs/omr-model.md`. Its readings are in each song's
  `fixtures/private/bench/<song>/homr.musicxml`. oemer and
  Polyphonic-TrOMR's own weights are not worth pursuing (the first mixes
  the voice into the piano, the second reads 46.8%).

**homr in the pipeline (phase 0 of `docs/omr-model.md`), measured
2026-11-24 on the five hardest songs.** `scripts/transcribe-homr.py` runs
homr on the crops' pages, folds its parts into the header's, numbers the
bars by `systems.json` and says where its count of a page's bars is not
the crops' (Audiveris's): the layout agreed two ways, for nothing.

- *homr's notes as the draft, Audiveris's words under them*
  (`transcribe-homr.py draft --words`): the best reading yet, and cheaper.

  | Fable 5.2, high effort, no recheck | Notes right | Bars right | Syllables | Cost |
  | --- | --- | --- | --- | --- |
  | on Audiveris's draft | 97.5% | 110 of 166 | 486 of 507 | $21.88 |
  | on homr's draft | 99.1% | 126 of 166 | 487 of 507 | $17.32 |

  Every song gained (Mayer 98.1 to 99.6%, Schumann 98.0 to 99.0, Wolf
  95.3 to 97.5, Chausson 97.3 to 99.5, Chaminade 98.9 to 99.5); the
  wrong notes fell from 86 to 31. One run each, and all five songs are in
  the corpus homr was trained on, so its draft may flatter it: to be
  measured again on music it has not seen.
- *What the draft costs the second voter.* A reader given homr's draft is
  no longer independent of homr: the two now agree on 83.3% of the bars
  of a part (76.5% before) and are wrong together in 4.3% of them (3.4%
  before; 11 units of 255). Against the no-draft Opus reading, which saw
  neither draft, the new reading agrees on 67.6% and those are right in
  98.1%. So homr still orders the doubt page, with the notehead check,
  and is a little weaker as a witness than it was.
- *homr as the doubt page's second reading*
  (`transcribe-doubt.py --other homr.musicxml --omr`, no model): of the
  five songs' 166 bars it leaves 70 undoubted, 63 of them right in every
  note (90%), where the paid no-draft reading left 53 with 47 right.
- *Taking homr's bars unread does not work.* `transcribe-homr.py trust`
  lists the bars nothing free speaks against (the page's count agreed, a
  notehead at every pitch, every staff filled; optionally Audiveris's
  onsets the same). Over fifteen songs the first three checks pass 61% of
  the bars and 85% of those are right in their notes; with Audiveris 29%
  and 92%. A reading is 99% right, so no bar is taken from homr unread:
  the saving is the draft's, not a smaller reading.
- *On music homr has not seen* (eight songs outside its training sets,
  proofed by the owner, `docs/omr-model.md`, "A fair test set"): Fable
  on homr's draft 99.7% of the notes and every syllable as first read,
  402 of 411 bars; homr alone 88.5%; a no-draft Opus reading 91.1%.
- *The layout from homr, with no Audiveris* (2026-11-25, for the skill
  of `docs/scan-import.md`): `transcribe-homr.py pages OUT_DIR PAGE.png
  ...` reads the pages before any layout exists and keeps homr's staff
  boxes (`p-N.txt`); `transcribe-guide.py bars ... --homr OUT_DIR` takes
  each system's staves from the boxes and its bar count from homr's
  reading, then finds the five lines of each staff (in nine strips across
  it, the middle one first, so a tilted scan's lines are followed) and
  that many barlines in the picture (the fullest columns from the top
  line to the bottom line of the lowest part). A system whose barlines
  are not plain is marked `homr-unsure` in `systems.json`. On the fair
  set's 97 systems homr's bar count was Audiveris's on every one; on the
  90 the finder called sure, 462 of 464 barlines stood within 30 px of
  Audiveris's. Clefs within a piece are not found this way (Audiveris's
  clef marks named the crops' lines; here they follow `--clefs` and the
  reader is told to trust a printed clef over the names), and the draft
  has no words.
- *The questions* (`transcribe-questions.py WORK READING.fmn
  HOMR.musicxml OUT_DIR [--checked SCORE.musicxml]`): where the doubt
  page orders whole bars, this asks about one thing in the print with
  the bar cut from the scan and a band on the line or space: the key
  signature once (homr's notes are first taken in the reading's key, or
  a piece in five flats that homr read in three is a question a note),
  an accidental one reader has, a note at two moments, one or two
  noteheads only one has, a grace note only one has or at a bar's edge;
  no question where the readers differ by more. On the fair set's first
  readings: 54 questions for 411 bars, at most 15 a song, asking about
  seven of the eight bars the owner's proofing corrected (not Godard's
  bar 19, where both readers missed a damaged flat). `FMN_COMPILER`
  names a compiler to use in place of `fermata-cli` (the skill's `fmn`),
  `FMN_FORMAT` a file holding this document from "## The format" on.

### Audiveris, the free reader

[Audiveris](https://github.com/Audiveris/audiveris) (AGPL, optical music
recognition) reads the same pages in under a minute on the machine, for
nothing. Built from source (2026-11-22, commit 7a36078): it needs Java 25
(`apt-get install openjdk-25-jdk-headless`) and, besides Maven Central and
Gradle's plugin portal, `repository.jboss.org` for its JAI library; then
`JAVA_HOME=/usr/lib/jvm/java-25-openjdk-amd64 ./gradlew :app:installDist`
and `app/build/install/app/bin/Audiveris -batch -export -output OUT --
pages.pdf`. Give it the piece alone: blank what comes before and after it
on its first and last page, and it numbers the bars as the transcription
does. Its words need Tesseract's language data, which the build does not
fetch, so it reads none.

Its parts and bars came out as ours (P1 the voice, P2 the piano on two
staves, bars 1 to 79), so `transcribe-eval.py` reads its MusicXML as it
is. With Tesseract's data it also reads the words: the legacy models of
the full `tessdata` set (`git clone --filter=blob:none --sparse
https://github.com/tesseract-ocr/tessdata`, then `ita.traineddata`,
`eng.traineddata`, `osd.traineddata`; the `tessdata_fast` set has no
legacy models and Audiveris refuses it), `TESSDATA_PREFIX` pointing at
them and `-option org.audiveris.omr.text.Language.defaultSpecification=ita`;
it then takes the labels before the systems ("Ch.") for parts of their own
and splits the singer across them, which `scripts/transcribe-omr-merge.py
IN.musicxml header.fmn OUT.musicxml` folds back (89.7% of the notes, 112
of 175 syllables). Audiveris (commit 7a36078) bundles Tesseract 5.5.2 and calls it
in legacy mode (`OEM_TESSERACT_ONLY`), so it takes only the legacy models,
which `tessdata` holds and which were never retrained. The newest Italian
is the LSTM model of `tessdata_best`; switched to LSTM mode alone (a
one-line change) Audiveris read almost no words, its text handling being
built on legacy's results (below: the patch that fixes it). Tesseract 5.5.4
itself (the current release, 2026-10-28; built from source with
Ubuntu's Leptonica, `cmake -DBUILD_TRAINING_TOOLS=OFF`) with
`tessdata_best`'s `ita` reads a system's words cleanly as a block
(`--psm 6`): "che co_sa è a_mor, don . ne ve . de. - te, sio l'ho nel"
for bars 11 to 15, only the apostrophe of "s'io" lost.

Making Audiveris read with the LSTM models (2026-11-23):
`scripts/audiveris-lstm.patch`, against Audiveris 7a36078 (`git apply` it
in the clone and rebuild; Audiveris's own tests pass), adds the option
`-option org.audiveris.omr.text.tesseract.TesseractOrder.useLstm=true`
(off by default, and off nothing changes) and mends what kept Audiveris's
text handling, built on legacy's results, from using the LSTM engine's:

- **The image.** Audiveris hands Tesseract its page with the staves and
  notes erased, in black and white; the LSTM engine reads grey levels
  better, so it gets the original grey page wherever that clean page has
  ink, within 2 px (`SheetScanner.grayInkMargin`), white elsewhere.
- **Font sizes.** The LSTM engine gives none (Audiveris dropped every
  word without one) or nonsense, and its word boxes are loose (a stem
  taken in, a hyphen as tall as the line), so a size fitted to each box
  made some words huge and their whole line invalid. Every word of a line
  now takes the median size of its words of two letters or more, fitted
  to their height.
- **Confidence.** The engine's word confidence is near 0 for many words
  read right ("mich", "der", "sa"), so a word keeps the better of it and
  its symbols' mean rescaled from 0.82 (`lstmSymbolFloor`; marks read as
  text, a scan's border read "MC", stay below Audiveris's cut). A word of
  dashes only takes its symbols' mean.
- **Dots.** The printed hyphens between syllables come back as dots: a
  dot at least 1.6 times as wide as tall is a hyphen (`lstmDashRatio`); a
  word's trailing run of two dots or more is an extension line (editions
  that print a melisma's line as dots, "love . . . . .").
- **Joined syllables.** Set close under close notes, syllables come back
  as one word ("wieei"): a word is split where a gap between its chars is
  a quarter of the font size and 2.5 times its median gap.
- **Vertical text** (a library stamp, a scan's margin), which legacy never
  reported, is skipped: it crashed the step.
- **A staff-line bug** (not the LSTM's): `ClustersRetriever.followCombsNetwork`
  walked a filament's combs while merging filaments changed them, a
  `ConcurrentModificationException` that left a page with no systems
  (Fauré's Barcarolle, page 1, every run); it walks a copy.

Measured with `scripts/omr-lyrics-recall.py` (each verse's syllables
found in order, wherever the reader put them) on three scans in three
languages, against Voi che sapete's checked transcription and the
OpenScore Lieder Corpus's transcriptions of the other two (scans in
`fixtures/private/sources/ocr-test/`):

| Score (syllables) | Tesseract 5.5.4 alone, whole pages | Audiveris, legacy `tessdata` | Audiveris, LSTM `tessdata_best`, patched |
| --- | --- | --- | --- |
| Voi che sapete, Breitkopf, Italian (200) | 138 (146 on the lyric lines cropped) | 146 | 148 |
| Mayer, *Du bist wie eine Blume*, Breitkopf c. 1850, German, 2 verses (90) | 62 | 72 | 71 |
| Louisa Gray, *Sleep on, and dream of me*, Ditson, English, 2 verses (176) | 158 | 163 | 165 |

On Voi che sapete the syllables placed right (`transcribe-eval.py`) go
from legacy's 112 of 175 to 121, the notes unchanged (89.4% against
89.7%). `tessdata_fast` with the patch: 152, 71 and 145. What the LSTM
models still lose is theirs, not Audiveris's: apostrophes ("s'io" read
"sio"), elision ties, hyphens they do not see at all ("cosa"). So for a
reading: the patched build, `TESSDATA_PREFIX` at `tessdata_best` (which
has no legacy models: legacy needs `tessdata`), and `-option
...TesseractOrder.useLstm=true`. Upstream (5.11.0, and `development` on
2026-11-21) still calls legacy only; no issue or pull request asks for
this.

`scripts/transcribe-xml2fmn.py AUDIVERIS.musicxml header.fmn
draft.fmn` writes Audiveris's reading as bars of the format for `transcribe-read.py
--draft` and `transcribe-settle.py` (whose `--compare` takes the MusicXML
itself, a draft not needing to compile: Audiveris drops notes and beats).

## The format

One statement a line; `#` starts a comment at a line's start or after a space
(so `F#7` and `#6` stay whole). Metadata first, then the
parts, then the defaults, then the bars.

```
title: Voi che sapete          # also: subtitle work number composer lyricist
composer: W. A. Mozart         #       arranger source rights transcriber
                               #       transcribed (a date) notes
rights: (c) 2001 A. Publisher  # a line more of the same (a line break in it):
rights:+ All rights reserved   #   `KEY:+ ...`, right after its `KEY:` line
arranger: Source:\u{20}        # a character by its code point (`\u{20}`), as in a
                               #   syllable: a space at a line's end or start, a
                               #   ` #` kept (`\u{23}`); any other `\` is itself
part V "Cherubino" voice lang=it      # a sung part: program 54, voice.vocals
part P "Piano" piano                  # two staves, program 1
# other options: staves=N program=N (MusicXML's 1-based) sound=voice.soprano
#   drums (unpitched percussion: channel 10, a percussion clef)
#   in=bf3 (a transposing part: the note that sounds where c4 is written)

key -2 major                   # fifths, flats negative; major or minor (or
                               # dorian ... locrian, or none: MusicXML's modes)
                               # (`key none`: no key stated at the start, as a
                               # file with no `<key>`: in C, none written)
time 2/4                       # or `time common`, `time cut` (the signs C and cut
                               # C), `time 3+2/8`, `time none` (none printed)
key P.2 0 major                # a part's own (`key Cl -1 major`) or a staff's
time P 6/8                     # a part's own, or a staff's (`time P.2 6/8`)
clef V treble                  # the clefs are listed below
drum D f4 36 "Bass Drum"       # a percussion staff's place, its MIDI note, its name
staff G.1 lines=6              # a staff not of five lines (`lines=1`); a tablature
                               # staff's strings from the lowest line up:
                               # `staff G.1 tuning=e2,a2,d3,g3,b3,e4`
tempo "Andante con moto" 4=72  # the words as printed; the number is ours,
                               # written as <sound tempo> only. A number the
                               # score prints takes `!`: `4=72!`, `4.=60!`
                               # (the metronome mark; `tempo "" 2=50!` alone)
                               # A printed mark of another form: two dots
                               # `4..=132!`, in parentheses `(4=72)!`, one
                               # note equal to another `4=/4.!`, a note with
                               # no number (it is in the words) `4=_!`. A tempo
                               # played that the mark does not say follows
                               # it: `4=66! 4=72`, `4=_! 4=72`

bar 0 pickup                   # bars count up by one; 0 only for a pickup
                               # short: a bar shorter than its time; free: a
                               # bar of no fixed length (a cadenza)
V: f4/8
V lyrics: Voi
P.1: r/8
P.2: r/8

bar 1 system                   # system / page: the source starts one here
key 1 major                    # key, time, clef, tempo change in a bar
barline final                  # final double repeat-start repeat-end; the bar's
                               # end in another style: none (invisible) dashed
                               # dotted heavy heavy-heavy tick short; a fermata
                               # over it in every part: fermata, fermata:inverted
jump segno                     # segno coda (at the bar's start); to-coda fine ds
                               # ds-al-coda ds-al-fine dc dc-al-coda dc-al-fine (at its end)
ending 1                       # the bar is in this ending (volta): `ending 1,2`
V: bf4/8.( c5/16) d5/8 ef5
V lyrics: che _ sa- pe-
P.1: \p bf3/16 d4 f4 d4 bf3 d4 f4 d4
P.1/2: ...                     # staff 1, voice 2: stems apart
P.2: bf2/4-. r
```

**Jumps and endings** are what a player follows, written as MusicXML's
signs and words with their `<sound>` hints. `jump segno` and `jump coda`
put the sign at the bar's start; `to-coda`, `fine`, the D.S. and the D.C.
stand at its end. Each bar of an ending (a volta bracket) says its
numbers (`ending 1`, `ending 1,2`); the bracket runs over the bars that
say the same, closed with a hook where the bar repeats. A repeat closing
an ending of several passes (`ending 1,2`) is taken that many times, so
the third pass goes on to `ending 3`. As played: after a D.S. or D.C. the
repeats are not taken again (the last ending of each is), up to the coda,
whose own repeats are.

**An ending drawn otherwise.** After its numbers, the `ending` line says
how its bracket is drawn where the print does not follow the rule, on a
bar the bracket starts or ends in: `ending 1,2,3 "1.-3."` its printed text
(where it starts); `hidden` the bracket not printed; `hook` or `open` its
end closed with a hook or left open (where it ends), against the rule;
`again` the bracket drawn anew in this bar, the bar before in the same
ending (one ending, a bracket a bar); `over=V,P` drawn over those parts
alone (MuseScore draws one over the top part). Said where nothing of it is
drawn, each is refused. MusicXML's `<ending>` text, `print-object="no"`,
`type="stop"` or `"discontinue"`.

**A key or a time of a part's own.** `key -2 major` and `time 2/4` are the
whole score's. A transposing part, a staff printed with no signature beside
staves with three flats, a piano in 6/8 under a voice in 2/4: `key P -3
major`, `key P.2 0 major`, `time P 6/8`, `time P.2 6/8` give a part (`P`) or
one staff (`P.2`) its own, in the header or in a bar, and it holds until that
part's or staff's next. The score's own line in a later bar is every
staff's again (what a part had of its own ends there), so a part that
keeps its own says it again in that bar; within one bar (and in the
header) the score's line is taken first, whatever the order written. Each
staff's accidentals go by its own key. Each voice must fill its own time's
bar: under `time 2/4` and `time P 6/8` the voice's bars hold two quarters
and the piano's three, and MusicXML gets each part's `<time>` in its own
`<attributes>` (a staff's as `<time number="2">`, a key likewise). In a
pickup, a `short` or a `free` bar the voices under one time must agree with
each other; a staff with no line rests as long as they do, or where its
time has no voice, as long as the others in proportion (an eighth of 2/4 is
a dotted eighth of 6/8). The names of a part's own key or time start with a
letter (`P`, `Cl`), which is how the line is told from the score's.

**No time, and a time printed as a sum.** `time 3+2/8` is written as
printed (`<beats>3+2</beats>`) and its bars hold five eighths. Under `time
none` (no time printed and none kept: chant, an unmeasured prelude) every
bar is as a `free` bar: its voices agree with each other and it holds what
they hold; MusicXML gets `<senza-misura/>`. A part or a staff may be so on
its own (`time P none`): it lasts as long as the others.

**A transposing part** is written as printed, in its own key (`key Cl 2
major` beside `key 0 major`), and says what it sounds: `part Cl "Clarinet
in B♭" in=bf3` (a written c4 sounds bf3; a horn in F `in=f3`, a guitar
`in=c3`, a piccolo `in=c5`). MusicXML gets `<transpose>`, and `readback`
gives the notes where they sound.

**Percussion.** Under a percussion clef (a `drums` part's own, or `clef D.1
percussion`, or `\clef:percussion` from there on) a note has no pitch: it
is written by its place on the staff, the one a treble clef would give the
pitch written (`e4` on the bottom line, `c5` in the third space), as
MusicXML's `<unpitched>`, and shows no accidental. `-head:x` and the other
heads say what is printed. Which drum a place is, the header says a place
at a time, with its MIDI note and its name: `drum D f4 36 "Bass Drum"`,
`drum D c5 38 "Snare"`; each is an instrument of the part in MusicXML and
the notes on its place name it (a place with no `drum` line is left to the
reading program's own drum map). Two drums on one place told apart by
their heads say the head: `drum D g5:x 42 "Hi-hat"` is the notes written
`-head:x` there, beside `drum D g5 49 "Cymbal"` for any other.

**Clefs**, as a staff's (`clef P.2 bass`, in the header or a bar) and as a
change in a bar (`\clef:bass`):

| Name | Clef |
| --- | --- |
| `treble` `bass` `alto` `tenor` | the G clef, the F clef, the C clef on the middle line and on the fourth |
| `treble8` `treble15` `treble8va` `treble15ma` | a G clef with an 8 or a 15 under it (an octave, two octaves down), over it (up) |
| `bass8` `bass15` `bass8va` `bass15ma` | an F clef with an 8 or a 15 under it, over it |
| `french` | a G clef on the bottom line (the French violin clef) |
| `soprano` `mezzo` `baritoneC` | a C clef on the first line, the second, the fifth |
| `baritone` `subbass` | an F clef on the middle line, on the top line |
| `percussion` `tab` | the percussion clef (its notes are places, not pitches: below); a tablature staff's (its notes are written as pitches, with `-string` and `-fret`) |

**A line of music** is `PART[.STAFF][/VOICE]: tokens`. Every voice line
must fill the bar (a pickup's, a `short` or a `free` bar's voices must agree
with each other); a staff with no line rests the bar. `bar 12 free` is a
bar of no fixed length (a cadenza, a bar printed longer than its time): it
holds what its voices hold, and MusicXML's measure simply holds that.

| Token | Means |
| --- | --- |
| `bf4/8` | a pitch: letter, accidentals (`s` sharp, `f` flat, doubled for double, `n` natural), octave (`c4` is middle C), then `/` and the duration (1 2 4 8 16 32 64 128 256; `0` a double whole note, `00` a long, `000` a maxima; dots after, as many as printed: `c5/1...`). **Pitches are absolute**: in B flat a B flat is written `bf4` every time; `b4` is a B natural, and the compiler prints the accidental. The duration carries on to the next note until another is written; a line's first note must give one |
| `c5/8*2/3` `r/4*3/2` | a note or rest that lasts a share of the value written, with no tuplet said: an eighth that lasts two thirds of one, a quarter that lasts a quarter and a half. For a file whose lengths are not its values' (a tuplet exported without its ratio, a program's own scaling); MusicXML gets the value as `<type>` and the length as `<duration>`, and no `<time-modification>`. The share goes with the duration: it carries on to the notes after until a duration is written again (`c5/8*2/3 d5 e5` is three such eighths; `f5/8` ends it). Music printed as a tuplet is written as one (`3:2{ ... }`) |
| `<bf3 d4 f4>/4` | a chord |
| `r/4` `R` `s/8` | a rest; the whole bar's rest; time with nothing written (a voice that enters later, a rest the print hides). A voice may hold rests alone, beside another's notes: `P.2/2: s/4 r/16 r/16 r/8`. A rest takes the marks a rest can have, the whole bar's too (`R-fermata`, a slur's end `R)`, `r/4-breath`); `s` takes none, and a mark that could not be written (`s/4-fermata`, `r/4-upbow`) is refused, never dropped. A whole bar's rest that lasts a share of the bar is `R/1*1/4` (a pickup of a quarter under 4/4 that the file draws as a whole bar's rest); the share is the rest's alone |
| `r/2-hidden-fermata` `R-hidden-fermata` | a rest not printed that carries a mark: a fermata, a slur's end, a breath over nothing drawn (`c5/2( r)-hidden`). MusicXML's `<note print-object="no">` with its marks. Only a rest, and only with a mark: one that carries none is `s` |
| `~` | tie (after the duration: the whole note or chord; after a pitch inside a chord: that pitch). It lands on the voice's next note; where that is not of its pitch (or is a rest, or the voice stops or goes blank with `s`), on the note of that pitch that starts where the tied note ends in another voice of the part, on its staff or the part's other |
| `~~` | a tie held over the notes that follow (an arpeggio whose notes are each held into the chord after it: `a2/8 e3 g3 cs4~~ g3~~ e3~`, then `<e3 g3 cs4>/2.`). It lands on the part's next note of its pitch that starts where the tied note ends or later, in this bar or the next, whatever its voice has between: the earliest such note, and of several at once its own voice's, then its own staff's. Written where `~` is: after the duration, or after a pitch inside a chord (`<c3 c4~~>/8`). The note it lands on shows no accidental, as with `~`, but is a new note of its voice's line: sung, it takes a lyric token (`_` or `*` where no syllable is printed under it). One with no note to land on by the end of the next bar is refused |
| `~=` | a tie onto the same sound spelt otherwise (`ef4/2~= ds4/2`, an E flat tied to a D sharp; in a chord after the pitch, `<c4 ef4~=>/4`): it lands on its voice's next note, or where that voice does not go on, on another voice's note that starts where it ends, as `~` does, on the pitch that sounds the same. The note it lands on shows its own accidental. A plain `~` onto another spelling is refused as ever |
| `~g` | a tie onto the grace note its voice goes on with, not the note after it (`f4/4~g g:f4/16 f4/4`: the grace note is the tie's end, and the note after it is struck again; in a chord after the pitch, `<c4 f4~g>/4`). The grace note may open the next bar. One with no grace note of its pitch before its voice's next note is refused |
| `~:open` `~:end` | a tie's end alone, its other end on no note: `~:open` a tie's curve from the note that lands on none (into a second ending, before a repeat back), `~:end` one into the note from none (a second ending's first note); written where `~` is (`e5/4~:open`, `<c4 g4~:end>/4`), before it where the note has both (`c4/4~:end~`). MusicXML gets the tie's start or stop, `<tie>` and `<tied>`, with no other end. Heard as written: the note is struck and lasts its own length, the tie joining it to nothing; a `~:end` note shows no accidental where a tied note would not, and leaves the bar's accidentals as a tied note does. Written as a tie's ends are, nothing tells two of them from a tie, so one a reader would pair with another of its pitch in its part is refused: a `~:end` where a tie of its pitch (or a `~:open`) has ended and not yet landed, a `~:open` that ends while a tie of its pitch is between its ends. A tie whose two ends are written is `~` |
| `-lv` | a tie's curve after the note that lands on no note (laissez vibrer: left to ring), a chord's on each of its notes; MusicXML's `<tied type="let-ring"/>` |
| `(` `)` | slur start, end (after the duration). `)` ends its own voice's innermost open slur; with none open in its voice, the one opened last in another voice of its part (its own staff's before the other's), so a slur may start in one voice and end in another (`P.1/2: e4/4( f4`, `P.1: c5/4 d5)`). A slur from a grace note that ends on another voice's note at the grace note's time is begun `(>` (`P.1/2: g:f4/8(> a4/2`, `P.1: c5/2)`; named, `(2>`): the grace note's marks are taken before the others at its time, as it sounds before them. Only a grace note before its note takes it |
| `(2` `)2` | a slur with a name (1 to 9), for the slurs that rule would pair otherwise: `)2` ends the slur `(2` began, whichever voice or staff of the part it began in and whatever other slurs are open (two that cross: `c5/4( d5(2 e5) f5)2`; one that leaves its voice past another's: `P.1/2: e4/4(2 f4`, `P.1: c5/4( d5)2 e5)`). A name is free again once its slur has ended; plain `(` and `)` pair among themselves as before |
| `(:open` `):end` | a slur's end alone, its other end on no note (one into a second ending, out of a bar the file's reader could not say): `(:open` a slur from the note to none, `):end` one into the note from none (`c5/4(:open d5 e5):end f5`); `):end` where `)` is, `(:open` where `(` is. Every span said alone is said so, one rule: a start whose end is not written takes `:open` after its mark, an end whose start is not `:end` after its (for a tie and a glissando, which have no mark of their own at the end, after the start's: `~:end`, `-gliss:end`). Neither pairs with a span said plainly nor counts for one; MusicXML gets the start (numbered 16) or the stop (15) with no other end |
| `-.` `->` `-_` `-^` `-'` | staccato, accent, tenuto, marcato, staccatissimo |
| `-fermata` `-tr` `-turn` `-mordent` `-prall` `-arp` `-breath` | the marks so named |
| `-nonarp` | a non-arpeggiate bracket: the chord's notes struck together, not spread (`<c4 e4 g4>/2-nonarp`); a chord's from its lowest note to its highest, or a note's (a bracket beside one note); never a rest's. MusicXML's `<non-arpeggiate type="bottom"/>` on the lowest and `type="top"` on the highest, on one note its `top` alone (as MuseScore writes it) |
| `-sym:articStaccatoBelow` | a symbol placed by hand on the note (or rest): a SMuFL glyph by its name, letters and digits, drawn and not played. MusicXML's `<other-notation type="single" smufl="…"/>` |
| `-fermatabelow` `-shortfermata` `-longfermata` | a fermata under the note; the angled one; the square one |
| `-caesura` `-spiccato` `-portato` `-stress` `-unstress` `-softaccent` `-scoop` `-plop` `-doit` `-falloff` | more articulations (`-portato`: dots under a slur, MusicXML's detached-legato) |
| `-invturn` `-delayedturn` `-shake` `-schleifer` `-haydn` | more ornaments |
| `-trline` | a trill with its wavy line, as long as the note (`c5/1-trline`): MusicXML's `<trill-mark/>` and a `<wavy-line>` that starts and stops on the note, as MuseScore writes a trill line over one note |
| `-trstart` `-trstop` | a trill whose wavy line runs on over later notes: `-trstart` on the note with the trill sign, `-trstop` on the note the line ends over (`c5/2-trstart~ c5/4 d5/4-trstop`). `-trstop` ends its own voice's open line, else one another voice of its part opened; a line may end in a later bar, and one never ended is refused, as a hairpin is |
| `-trstart:open` `-trstop:end` | a trill's wavy line alone: `-trstart:open` one that runs on to no note, `-trstop:end` the end of one from none (`c5/2-trstart:open:flat`: the accidental after) |
| `-upbow` `-downbow` `-open` `-stopped` `-snap` `-thumb` | a string part's marks: the bowings, an open string (o), stopped (+), a snap pizzicato, thumb position |
| `-harm` | a natural harmonic (the small circle over the note) |
| `<d4 g4>/4-aharm` | an artificial harmonic, written as its chord: the stopped note, then the note touched (drawn as a diamond), then the sounding note if it is printed too |
| `-string2` `-fret3` | the string and the fret; a chord's one a note, low to high: `-string432`, `-fret0,2,2` |
| `-doubletongue` `-tripletongue` `-heel` `-toe` | a wind player's and an organist's marks |
| `-turnsharp` `-turnflat` `-turnnatural`; `-sharpturn` `-flatturn` `-naturalturn` | a turn with an accidental printed under it (its lower note) or over it (its upper) |
| `-tr:sharp` `-trline:natural` `-trstart:flat` `-prall:natural` `-mordent:flat` | a trill or a mordent with the accidental printed over it (under a mordent), the note it reaches: `sharp` `flat` `natural` `double-sharp` `sharp-sharp` `flat-flat` `natural-sharp` `natural-flat` (MusicXML's `<accidental-mark>` after the ornament) |
| `bf4!` `bf4?` `bf4??` | an accidental shown even where not needed: plain, in parentheses (a cautionary), in square brackets (an editor's: MusicXML's `bracket="yes"`) |
| `g:d5/16` `gs:d5/8` | a grace note, an acciaccatura (slashed), before the note it leads to |
| `ga:c5/16` `gsa:c5/16` | a grace note after its note (a trill's closing notes): it follows the note it belongs to, and takes a share of its time |
| `3:2{ c5/8 d5 ef5 }` | a tuplet: 3 in the time of 2; tuplets nest (`3:2{ c5/4 3:2{ d5/8 e5 f5 } g5/4 }`) |
| `-f1` `-f135` | fingering: one digit a note, a chord's low to high |
| `-trem3` | a tremolo of three strokes on the note; `-trem2=` joins it to the next note (a two-note tremolo: each is written at the whole length, and takes half) |
| `-gliss` | a glissando to the voice's next note |
| `-gliss:open` `-gliss:end` | a glissando alone: `-gliss:open` one to no note, `-gliss:end` on the note one lands on from none |
| `-cue` | a note or rest printed small, its time still its own (a second verse's other rhythm, an optional note, an ossia); MusicXML's `<type size="cue">`, as MuseScore writes a small sung note. Per note or chord |
| `-cue:silent` | a cue note: printed small and not played (another part's notes shown for the entry, an ossia over the staff, a second verse's rhythm the first does not sing); it fills its voice's time as any note. MusicXML's `<cue/>`, as MuseScore writes a small note with its playing turned off; `readback` leaves it out of what sounds. Per note, chord or rest |
| `-head:x` | the notehead's shape: `x` `diamond` `triangle` `slash` `square` `cross` `circlex` |
| `-head:none` | a note with no head (a tie's far end drawn into a second ending, an arpeggio's held notes, a rhythm's stems alone): it keeps its pitch, its time and its ties; MusicXML's `<notehead>none</notehead>`, as MuseScore writes a note whose head is hidden |
| `-head:hollow` `-head:filled` | the head hollow or filled against its value (a hollow eighth: a note held on inside an arpeggio; a filled half); with a shape, both: `-head:diamond-head:hollow`. MusicXML's `<notehead filled="no">normal</notehead>` |
| `-acc:none` | the accidental the rules show, left out: on the note (every pitch of a chord), or on one pitch of a chord (`<fs3-acc:none as3>`). As MuseScore leaves one out after a courtesy accidental on a tied-over note, which it counts for the rest of the bar (`fs4!/2 fs4-acc:none`), or on one of two notes of a pitch at once. It changes only what is drawn: the accidental still counts for the bar. A rest has none |
| `-head:paren` | the head in parentheses (a note that may be left out, a ghost note): MusicXML's `<notehead parentheses="yes">` |
| `<c4 e4-head:x g4-cue>` | a chord's pitch drawn otherwise than its note: after the pitch, inside the chord, `-head:` a shape, `normal` (where the note's is a shape), `filled`, `hollow` or `paren`, `-cue` or `-cue:no` (printed small or not, against the note's `-cue`), and `-cue:silent` or `-cue:played` (a cue note's pitch, small and not played, or not, against the note's `-cue:silent`) |
| `c3/4@1` | a note of this staff's voice drawn on staff 1 (cross-staff; after the duration) |
| `[` `]` | after a note's duration: beam these notes as one group (otherwise beams go by the beat) |
| `\p` `\sf` `\fp` ... | a dynamic before the next note: any run of the letters `p m f s z r n` as printed (`\pppppp`, `\n`, `\sfzp`, `\sfffz`); one MusicXML has no element for is written as `<other-dynamics>` |
| `\dyn:dolce` `\dyn:"più f"` `\dyn:"sub."` | words printed as a dynamic (MusicXML's `<other-dynamics>`): its text, bare or in quotes; beside a dynamic in one mark, each is said (`\dyn:"più " \f`) |
| `\mf:72` `\p:61.11` `\dyn:"più f":100` `\dyn:dolce:50` | a dynamic played at another loudness than its own: `:` and the loudness, a percent of forte's (MusicXML's `<sound dynamics>` in its direction; 100 is MIDI velocity 90), digits with a point and digits where it has them. Each dynamic has its own loudness, MuseScore's (velocity over 90, two decimals): `pppppp` 1.11, `ppppp` 5.56, `pppp` 11.11, `ppp` 17.78, `pp` 36.67, `p` 54.44, `mp` 71.11, `mf` 88.89, `f` 106.67, `ff` 124.44, `fff` 140, `ffff` `fffff` `ffffff` 141.11, `fp` 106.67, `pf` 100, `sf` `sfz` `sfp` `sfzp` `fz` `ffz` `rf` `rfz` `sfmf` 124.44, `sfpp` 42.22, `sff` `sffz` `sfff` 140, `m` 106.67, `r` 124.44, `s` 106.67, `z` 88.89, `n` 0 (where the catalogue's commonest value for a mark is another than MuseScore's, that one; `pf`, `s`, `sfpp` and `n` rest on few files or none and are accepted as they are). One equal to the dynamic's own is not said (`\p:54.44` is `\p`) and nothing is written for it; words as a dynamic (`\dyn:dolce`) have none of their own, so any loudness beside them is said. Of a file's direction with several dynamics (`più` and `f`), its one loudness is said on the first that has its own (`\dyn:"più " \f:100`). A file's loudness that is no plain decimal (a sign, an exponent) closes its bar |
| `\loud:72` | a loudness played from here on with nothing printed: MusicXML's `<sound dynamics>` alone in the measure, where it stands. It holds in its part, on every staff of it, as a dynamic's does, until the part's next (`fm_score::sound::loudness_at`): a loudness is the part's, as MusicXML's `<sound>` is, and never another part's |
| `\<` `\>` `\!` | a hairpin opens, closes: the staff's, whichever of its voices' lines each mark is written on (opened in `P.1/2` and closed later in `P.1` is one hairpin); a staff's marks pair in time order |
| `\<2` `\>2` `\!2` | a second hairpin at once on the staff (and `3`, `4`), closed by its own number |
| `\<:open` `\>:open` `\!:end` | a hairpin drawn alone, paired with nothing: `\<:open` (and `\>:open`) a hairpin the file never closes, `\!:end` a close that closes none (old spelling `\!:alone`, kept); neither takes part in the staff's pairing, so `\<:open c4/2 \< d4 \!` is one open hairpin and one closed |
| `^"dolce"` `_"cresc."` | words above, below. In any quoted text (words, a part's name, a tempo's, a mark's) `\"` is a double quote and `\n` a line break: `^"Solo\n\"cantabile\""` |
| `_"cresc."--` `\--` | words with a line of dashes running on from them (`cresc. - - -`), and where the line ends: `\--` ends its own voice's line or, where that has none open, the one another voice of its staff opened (in time order, as hairpins); `^""--`, a line from no words |
| `_"rit."--:solid:down` `\--:down` | a line of dashes drawn as a bracket (a text line): at its start or its end, the end of the line (`none` `up` `down` `both` `arrow`) and before it, where said, the line (`solid` `dashed` `dotted` `wavy`): `^"8va bassa"--:dashed:up c4/1 \--:up`. Each end of the line says its own; one with nothing after `--` is dashes. MusicXML's `<bracket>` for `<dashes>` |
| `_"cresc."--:open` `\--:end` | a line of dashes alone: `--:open` one that runs on to no end, `\--:end` the end of one from none; the bracket options after (`^"8va bassa"--:open:solid:down`) |
| `_"dim."--2` `\--2` | a line of dashes with a name (1 to 9), for two open at once in one voice, which the plain rule would pair otherwise: `\--2` ends the line `--2` began, whatever other lines are open (`_"rit."-- c5/4 _"dim."--2 d5 \-- e5 \--2 f5`). A name is free again once its line has ended |
| `\barline:dotted` | a barline drawn inside the bar, after the note it follows in its voice's line (a phrase's division, a chant's verse): `final` `double` `none` `dashed` `dotted` `heavy` `heavy-heavy` `tick` `short`. It divides nothing: the bar's time is the bar's. MusicXML's `<barline location="middle">` |
| `\clef:bass` | a clef change in the bar |
| `\key:2` `\key:-3:minor` | a key change in the bar, before the note it holds from, on the staff it is written on (each staff of a piano says its own); the mode only if said |
| `\chord:Cm7` `\chord:F#7b9/C#` `\chord:N.C.` | a chord symbol over the next note |
| `\chordtext:IV` `\chordtext:"V7/V"` | a chord symbol of text alone, no root and kind (a numeral, a function): MusicXML's kind `none` with the text, on a root not printed, as MuseScore writes one. Text that is a chord symbol is refused here: it is `\chord:` |
| `\chord:G \frame:6x5:3,2,0,0,0,3` | a chord symbol's fretboard diagram, right after the symbol: its strings `x` its frets, then each string from the lowest to string 1, `x` not played or the fret stopped (`0` open), the finger after `f` (`3f2`), a barre's start `[` or end `]` after it (`1[` ... `1]`); then where drawn, `:@3` the first fret (`:@3>` on the right, `:@3<` the left, `:@3"III"` its text) and `:u"o"` what is drawn over a string not played (`:u""` nothing). MusicXML's `<frame>` |
| `\mark:A` `\mark:"Verse"` | a rehearsal mark |
| `\sym:keyboardPedalDot` | a symbol placed by hand by itself, before the next note: a SMuFL glyph by its name, letters and digits, drawn and not played. MusicXML's `<other-direction smufl="…"/>` |
| `\tempo:"Più mosso"` `\tempo:"Più mosso":4=96` `\tempo:4=96!` | a tempo mark inside the bar, before the note it holds from: its words, its number (with `!` where printed), or both; a mark of another form as the `tempo` line has it, and the tempo played beside it after a `:` (`\tempo:"Bewegt (":4=_!:4=72`, `\tempo:(4=/4.)!:4=100`) |
| `\ped` `\ped^` `\ped*` | the pedal down, changed, up (each mark is written where it stands; none is paired with another, so any voice's line of the staff will do) |
| `\ped:discontinue` `\ped:resume` | a pedal mark left open: it ends here with no release sign printed (`Ped.` with no star after it, a pedal line broken off); and a pedal taken up again with no new press. MusicXML's `<pedal type="discontinue">` and `type="resume"`, as MuseScore writes a pedal whose end is hidden |
| `\8va` `\15ma` `\8vb` `\15mb` `\loco` | an ottava line opens (the pitches are written as they sound), closes: the staff's, over every voice of it, whichever voice's line says it |
| `\8va:voice` `\15ma:voice` `\8vb:voice` `\15mb:voice` | an ottava line over the notes of its own voice alone (the staff's other voice is as printed); that voice's next `\loco` closes it |
| `\8va:open` `\loco:end` | an ottava line alone: `\8va:open` (`\15ma:open` `\8vb:open` `\15mb:open`, `\8va:voice:open`) one that runs on to no end, shifting the notes after it on its staff up to its staff's next ottava mark; `\loco:end` the end of one from none |
| `\fig:6/4` `\fig:#6/_` | figured bass: the figures top to bottom, `/` between, `_` an extender |

**A line of words** is `PART[.STAFF][/VOICE] lyrics[N]: tokens`, one token
per sung note of that voice in the bar (a note reached by a tie, a grace
note and a rest take none). The words are in the part's language
(`lang=it`); a verse in another (a singing translation under the original)
says so once, `V lyrics2 lang=en: ...`, and it holds for that verse of the
part from there on:

| Token | Means |
| --- | --- |
| `sa-` | a syllable the word goes on from |
| `pe` | a syllable that ends its word (or a word alone) |
| `sa_è` | two syllables on one note (an elision, ‿) |
| `_` | the syllable before is held over this note (a melisma: the line after the word, or the hyphens inside one) |
| `der. \ ` | a syllable of a space alone (a no-break space, a verse's note left blank): a backslash and the space, at a line's end too |
| `ser,_` `fri_-` | an `_` at a syllable's end: its extender is drawn, where no `_` token after it says so (the notes it is held over are reached by ties and take no token, or its word goes on: `fri_- ce` draws the line under `fri` and the hyphen) |
| `*` | nothing on this note |
| `s’io` `lʼho` | an apostrophe printed curly (’) or as the modifier letter (ʼ) stays as written, in lyrics as in words and metadata; `'` is straight. `s\’io` (escaped) is the same and still read |
| `la\u{A0}` `der\u{20}\u{A}` | a character by its code point (one to six hex digits): a no-break space, a space or a line break at a syllable's end, any character hard to type. A `\u` not followed by `{HEX}` is a `u` as it stands |
| `to\ the` `a\_b` `\*` `\#1` `x\-` `\\` | a backslash takes the character after it as it stands: a space inside a syllable (two words under one note), and the marks read otherwise: an underscore, an asterisk, a sharp after a space (else a comment's start), a hyphen at a syllable's end that is its own, a backslash |

## What the compiler decides

- **Accidentals** come from the key and the bar so far, per staff across
  its voices (the staff's own key where it has one); a note tied over shows
  none; a new bar starts from the key. A key change inside a bar (`\key:2`)
  says every line anew: what the bar had altered before it is forgotten.
- **Beams** go by the beat: within a quarter in x/4 and x/2 time, a
  dotted quarter in 6/8, 9/8 and 12/8 (each voice by its own part's or
  staff's time); rests break them, as does a note crossing the group. `[` `]` overrides. Grace notes beam among
  themselves. A chord's beams are on its first note only (Verovio drops
  the rest of a bar otherwise, verovio#4560).
- **Stems** are left to the engraver, except where a staff has two voices
  in a bar: the first up, the second down.
- **Syllables** take begin, middle, end or single from the hyphens; `_`
  after a word-final syllable draws its extender.
- **Voices** are MuseScore's numbering, 1 to 4 on the first staff and 5 to
  8 on the second, which `fm_model::choir` and the repairs expect.
- The page head (title, subtitle, composer, lyricist) is written as
  credits; the source, the rights and the transcriber go into
  `<identification>`.

- **An ottava over one voice** (`\8va:voice`) moves that voice's notes
  alone, and its `<octave-shift>` names the voice. MusicXML has no stronger
  way to say whose the line is: a program that takes every ottava for the
  whole staff's will draw the other voice an octave off, though each note's
  pitch is right.
- **A part's own time** makes its bars its own length in MusicXML (a 6/8
  piano's three quarters under a 2/4 voice's two). `readback` counts such a
  part's notes in the first part's quarters, so they sound together.
  MuseScore's export of a local time signature is this shape too: each note at its written
  length, each part's bar its own (`docs/local-time-signatures.md`); a rest it stretched is
  written as a share of its value (`r/4*3/2`) in a `free` bar.

- **Numbers.** MusicXML tells a part's slurs, hairpins, lines of dashes,
  ottava lines and glissandos apart by number, and a reading program pairs
  each kind's starts and stops by it, some in the order of the file and
  some by time. The two orders differ wherever a part has two voices (a
  voice's whole bar is written before the next voice's), so two of a kind
  share a number only where both orders agree that one is over before the
  other starts: the left hand's slur that ends on the beat where the right
  hand's starts keeps its number to itself.
- **Time with nothing written inside a tuplet** (`3:2{ s/8 g4/4 }`) is
  written as a rest that is not printed (`print-object="no"`), so the tuplet
  has all its members and its bracket both ends; outside a tuplet it is
  `<forward>`. A grace note is no end of a bracket.
- **A grace note's tie** (`gs:f4/8~ f4/2`) ends on its voice's next note
  of its pitch, up to the note it leads to, which stays a note of its own (it
  takes its syllable). One that finds no such note is left out, with a
  warning.
- **Accidentals** go by the staff a note is drawn on (`c4/8@2` counts with
  the other staff's notes) and by the line it is printed on (under an ottava
  line, not where it sounds).
- **A verse's language** is said on each syllable's `<text xml:lang="it">`
  (the schema has none on `<lyric>`).

The MusicXML is checked three ways, none of them by `cargo test` unless asked
(`tools/validate/README.md`): a structural check, the MusicXML 4.0 schema, and
a round trip through MuseScore. What MuseScore's importer does not keep, though
it is written rightly: a tie that passes over other notes (`~~`: the tie's
start becomes a note left to ring), an accidental printed again in a bar
where it already holds, a grace note after its note, a key change or a
tempo's metronome mark inside a bar, a tuplet short of its members (a
triplet written as two brackets around a grace note: it pads each with rests
and the bar's later notes move), a part's own time (every part gets the
longest bar), `time none`, a verse's language, a turn's accidental, strings
and frets off a tablature staff, artificial harmonics, the segno and coda as
signs (they come back as words), `<sound>` hints; and it gives nothing at all
for a breath mark on a tuplet's last note at a bar's end.

Where a score needs something the format cannot write, add it to
`crates/fm-transcribe/src/lib.rs` with a test and its row here.
