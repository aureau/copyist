# The score model at the centre

A design, 2026-12-01. Nothing here is built, and this note changes no code. References are to
copyist branch `fmn-gaps` at 96139f7 (`lib.rs` is `crates/fm-transcribe/src/lib.rs`), to Fermata
branch `pdf-vector-reader` at fc915eec (`pdf-review-kept.md`, `pdf-bar-editor.md`, `bar_edit.rs`,
`crates/fm-musicxml`), and to the gap scan of 1 Dec (`report.md`, `stats_catalogue.md`).

## Decided

"The model is at the centre of the universe; fmn is just one view of it."

Today `.fmn` text is the only way in, and the compiler's private structs (`Doc`, `Bar`, `NoteEv`,
`DirEv`, `PlaceState`) are the only place a score exists between text and MusicXML. This design
makes that middle a public, typed model with several ways in and several ways out.

## Summary

- **One crate, `fm-score`, in copyist.** It holds the model, the `.fmn` parser and printer, the
  MusicXML reader and writer, the derivations (accidentals shown, beams, stems, span numbers,
  syllable begin/middle/end), the editing operations and the analysis tables. `fm-transcribe`
  stays as a thin face over it with the API it has now (`compile`, `Checker`, `replace_bars`).
- **The model says what the music is, not how it is drawn.** Written pitches, exact lengths as
  fractions, voices as sequences, spans as objects with a start id and an end id. What is drawn
  is derived. What an imported file drew differently is kept beside the note as a *given* hint.
- **Anything the model cannot say is sealed, not refused.** The file's own XML for it hangs on
  its note, its place in the bar, its barline or its measure, and is written back unchanged. The
  0.99% of catalogue bars the scan counts as locked become bars with a sealed mark on one note.
  A bar is closed to editing only when its measure cannot be read at all.
- **An untouched measure is the file's own bytes.** Every measure read from a file remembers
  where its bytes are. Writing copies them. Only a measure an edit reached is written anew.
- **An edit is an operation on the model.** It names notes by id, so a tie or a slur across a
  bar line is one operation, with no scratch score and no second compile. A boundary state (the
  `Carry`) says what a measure inherits; after an edit it is followed forward only as far as it
  changes anything. The 27.6% of bars with a span end or a word across a bar line need no
  special handling: the span is an object and the far end is not rewritten.
- **The compiler does not change by one byte on the way.** The refactor is seven steps, each
  proved by comparing every compiled file, and every refusal's words, over three corpora. The
  PDF reader's measure (99.80% of bars given as read right, 103 wrong, working set) is one of
  the checks.
- **The cost is higher and comes earlier than the current plan's.** About 19 days in copyist
  before the first edit lands, against about 8 for the bar converter and its word functions.
  Through "any score is editable" it is about 40 days against 32 to 34, and the current plan
  then still owes the `.fmn` work for the locked bars (15 to 18 days by the scan's sizes), has
  no answer to keeping an imported file's stems and beams, and has no analysis output.
- **Fermata's phases 1 (kept), 3 (reopened) and 4 (the same PDF again) are not affected** and
  can start now. One seam in phase 3 is named below.

Six questions at the end.

## What exists today

Read from the code.

| Thing | Where | What it is |
| --- | --- | --- |
| `Doc`, `Bar`, `NoteEv`, `DirEv`, `Item`, `Part`, `Time`, `Clef`, `Held<T>`, `Jump` | `lib.rs:85-660` | The parsed score. Private. `NoteEv` holds what the text said (pitches, value, marks, `slur_starts: u32`) and what was worked out (`beams`, `stem`, `accidentals`, `slur_start_nums`, `tie_stop`, `lyrics` with `syllabic`, `onset`) in one struct. |
| `Q` | `lib.rs:31` | An exact fraction of a quarter note. Already public. |
| `parse`, `parse_line`, `parse_music` | `lib.rs:823-2110` | Text to `Doc`. |
| `PlaceState`, `place_bars`, `finish_place` | `lib.rs:2185-2807` | One pass, bar by bar: the fill check, ties, slurs, hairpins, dashes, trills and ottavas paired, then accidentals, beams, stems, syllables. `PlaceState` is everything that crosses a bar line. It is `Clone`. |
| `number_spans` | `lib.rs:2809` | Slur, hairpin, dashes and trill numbers, given once every bar is paired. |
| `write`, `write_note`, `write_dir` | `lib.rs:4151-5100` | `Doc` to MusicXML. `<divisions>` is the least common multiple over the whole score (`lib.rs:4152`). |
| `Checker` | `checker.rs` | Compiles a text one system at a time by keeping a copy of `Doc` and `PlaceState` at the last whole bar. **The compiler can already start in the middle of a score**, given the state at a bar line. |
| `replace_bars`, `BarText` | `rewrite.rs` | A staff's lines of a bar replaced in the text. |
| 158 `bail!`/`anyhow!` sites | `lib.rs` | Refusals, as sentences. `fm-vector` reads some of them back as text to mend a reading (`read.rs:4034`, `4224-4290`, `dashes.rs:449`). |
| `fm-vector` | `write.rs`, `read.rs`, `audit.rs`, `dashes.rs`, `longbars.rs`, `review.rs` | The PDF reader writes `.fmn` text and has five scanners of its own over that text. It never holds a score. |
| `readback` | `crates/readback` | A small MusicXML parser for tests: sounding notes, pedals, repeats. `roxmltree`. |
| Tests | 79 in `fm-transcribe`, 340 in `fm-vector` | By `contains(...)` on the MusicXML. No golden files. `FMN_KEEP` writes every test's text and MusicXML to a folder (`lib.rs:5360`). |
| Fermata's `fm-musicxml` | 19,000 lines | A structure reader (`parse_str` to `fm_model::Score`), a note reader (`read_events` to `ScoreEvents`: 960 ticks a quarter, ties merged, sounding MIDI), and many text-to-text transforms for the engraver. Keeps none of the source. |
| Fermata's `bar_edit.rs` | 2,664 lines | The editor's model: a bar as `.fmn` lines. `Line::Voice { items }` or `Line::Kept(String)`; an `Item` keeps unknown marks as strings in `before` and `after`. Nine operations. It counts the fill itself. |

Two facts shape the design. `PlaceState` already is the boundary state a one-measure
regeneration needs. And `NoteEv` mixes said and derived, which is the one real untangling the
refactor has to do.

## 1. The model's shape

### The layers

| Layer | What is in it | Where it comes from | Printed in `.fmn` |
| --- | --- | --- | --- |
| **Said** | The music: pitches, lengths, voices, spans, words, marks, keys, times, clefs, repeats. Also deliberate overrides: a forced or bracketed accidental (`!`, `?`, `??`), a beam said by hand (`[ ]`). | The text, or the file | Always |
| **Derived** | Accidentals shown, beams, stems, tuplet brackets, span numbers, syllable begin/middle/end, MusicXML voice numbers, `<backup>` and `<forward>`, sounding pitch | Worked out from the said layer and the `Carry` | Never: it is not stored |
| **Given** | What an imported file drew where the derivation would draw otherwise: a stem, a beam group, a hidden tuplet bracket, a dynamic above the staff, `<sound dynamics>`, a note's `id`, the file's voice numbers, the file's span numbers | The MusicXML reader | Only on request |
| **Sealed** | The file's XML for what the model has no field for | The MusicXML reader | As a reference or inline (section 6) |
| **Source** | The byte range of each measure and of the header in the file read | The MusicXML reader | No |

The rule that keeps the model and `.fmn` together: **a field enters the said layer in the same
change that gives it `.fmn` syntax.** Until then the thing is sealed. This is the standing rule
("a limit of `.fmn` is work in `.fmn`") turned into the model's definition, and it is what lets
`parse(print(m)) == m` be stated at all.

### Time

- A length is a `Q`, an exact fraction of a quarter note. No ticks, no floats.
- **A voice is a sequence.** Each event has a length, and its onset in the measure is the sum of
  the lengths before it. The onset is cached on the event (`at`) and kept true by the operations.
  Time with nothing written is an event of its own (`Space`: `.fmn`'s `s`, MusicXML's
  `<forward>`), so a sequence has no holes.
- A written value (quarter, dotted eighth) is kept beside the length. They differ under a
  tuplet, for a two-note tremolo, and for a note that lasts a share of its value (`/8*2/3`).
- **Pitches are the written ones**: what is printed on the staff. Under an ottava and in a
  transposing part the sounding pitch is derived. This is `.fmn`'s rule; MusicXML's differs for
  ottavas (it stores the sounding pitch), and the reader converts. An ottava added or removed
  then rewrites no note, and a bar wholly under an ottava that began earlier reads as the page
  shows it (the scan's ottava finding).
- Each part's measure has its own length. A voice in 2/4 over a piano in 6/8 is two measures of
  different lengths in one bar, as the compiler writes it and as the catalogue's files hold it
  (`docs/local-time-signatures.md`).

### The types

```rust
pub struct Score {
    pub header: Header,           // title, creators, rights, source: what `.fmn`'s header says
    pub parts: Vec<Part>,
    pub bars: Vec<BarFrame>,      // one per bar, across the parts
    pub spans: Spans,             // every slur, tie, hairpin and line, by id
    source: Option<Source>,       // the file's text, when read from one
}

pub struct Part {
    pub id: PartId,               // "V", "P"
    pub name: String,
    pub staves: u8,
    pub sound: Sound,             // program, sound id, drums and their map
    pub lang: Option<String>,
    pub transpose: Option<Transpose>,   // written to sounding: diatonic, chromatic
    pub staff_details: Vec<StaffDetail>,  // lines, tablature tuning
    pub measures: Vec<Measure>,   // measures[i] is this part's share of bars[i]
    pub sealed: Vec<Sealed>,
}

/// What a bar is for every part: its number, its barlines, where a repeat sends the music.
pub struct BarFrame {
    pub label: String,            // "12"; a file's numbers may repeat, so a bar is its index
    pub kind: BarKind,            // Full | Pickup | Short | Free
    pub left: Barline,            // Plain | RepeatStart | ...
    pub right: Barline,           // Plain | Double | Final | RepeatEnd | ...
    pub ending: Option<Ending>,   // the volta it is in: its numbers
    pub jumps: Vec<Jump>,         // Segno, Coda, ToCoda, Fine, DalSegno(al), DaCapo(al)
    pub breaks: Break,            // none | system | page
    pub sealed: Vec<Sealed>,
}

pub struct Measure {
    pub changes: Vec<Change>,     // a key, a time, a clef, a tempo: at an onset, with its scope
    pub voices: BTreeMap<VoiceKey, Voice>,   // (staff, voice): `.fmn`'s P.1/2
    pub loose: Vec<Direction>,    // a direction at an onset where no voice has an event
    pub sealed: Vec<SealedAt>,    // the file's XML at an onset on a staff
    pub given: Option<Box<MeasureGiven>>,   // the file's voice numbers, its own barline, `implicit`
    src: Option<Range<u32>>,      // the measure's bytes in `source`
    stamp: u64,                   // its content as read; equal again after an undo
    carry_out: Carry,             // what it hands to the next measure
}

pub struct Voice { pub items: Vec<Item> }
pub enum Item { Event(Event), Dir(Direction) }   // a direction stands before its note, as in `.fmn`

pub struct Event {
    pub id: EventId,
    pub at: Q,                    // cached: the sum of the lengths before it
    pub len: Q,
    pub value: Value,             // base, dots, share
    pub kind: EventKind,          // Notes(Vec<Note>) | Rest | BarRest | Space
    pub tuplets: Vec<TupletIn>,   // outermost first: ratio, first and last of its group
    pub grace: Option<Grace>,     // slashed, after its note
    pub marks: Marks,             // articulations, ornaments, fermata, tremolo, fingering, technical
    pub on_staff: Option<u8>,     // drawn on another staff of the part
    pub size: Size,               // full | cue | silent cue
    pub beam: Option<BeamSaid>,   // `[ ]`
    pub lyrics: Vec<Syllable>,    // by verse
    pub given: Option<Box<Given>>,
    pub sealed: Vec<Sealed>,
}

pub struct Note {                 // one pitch of a chord
    pub step: Step, pub alter: i8, pub octave: i8,   // as written
    pub shown: Shown,             // Auto | Forced | Parens | Brackets
    pub head: Option<Head>,
    pub sealed: Vec<Sealed>,      // what one note of a chord has that the others have not
}

pub struct Syllable {
    pub verse: u8,
    pub text: String,
    pub continues: bool,          // a hyphen follows: the word goes on
    pub extends: bool,            // held over the notes that follow
    pub lang: Option<String>,
}

pub struct Direction {
    pub id: EventId,
    pub at: Q,
    pub staff: u8,
    pub kind: DirKind,            // Dynamic | Words{above} | Tempo | Rehearsal | Harmony | Figures | Pedal
    pub given: Option<Box<Given>>,
    pub sealed: Vec<Sealed>,
}
```

### Spans

Today a slur is a count on a note (`slur_starts: u32`) and the pairing lives in `PlaceState`
while the pass runs. In the model a span is an object.

```rust
pub struct Span {
    pub id: SpanId,
    pub kind: SpanKind,   // Slur | Tie | Hairpin(Cresc|Dim) | Dashes | Ottava(i8) | TrillLine
                          // | Glissando | Pedal
    pub start: Anchor,    // an event (and for a tie, which pitch of it), or a direction
    pub end: Option<Anchor>,   // none: it ends nowhere (a tie into a second ending, l.v.)
    pub given: Option<Box<SpanGiven>>,   // the file's number, placement
    pub sealed: Vec<Sealed>,             // line-type="dashed", bezier points
}
```

- `Spans` indexes them by start, by end, and by the bars they cover.
- A slur that overlaps another or leaves its voice is two spans with their own ends. The
  `.fmn` printer says them as named slurs (`(2 … )2`) where the plain rule would pair them
  otherwise.
- A tie with one end missing is `end: None`. The printer needs syntax for a tie in from nowhere;
  until `.fmn` has it, that end is sealed on its note (it is one of the scan's 23 categories).
- **A span's number is derived for a compiled score and given for a read one.** `number_spans`
  stays the rule for a score from `.fmn`. In a file, a span left alone keeps the number the file
  gave it, so its far end still matches, and a new span takes the lowest number no span over the
  same stretch of the part uses.

### Words

A syllable is on its event, by verse, with whether the word goes on (`continues`). **Begin,
middle, end and single are derived** from the syllable before it in the verse, which may be in an
earlier bar. That is all a word across a bar line needs. Which notes take a syllable (not a
rest, not a grace note, not a note reached only by a tie; a note a held tie lands on does) is
`place_lyrics`'s rule, kept as the rule of the `.fmn` parser and printer only: in the model the
syllable is simply on its note.

### Part-level things, repeats and jumps

- **Key, time, clef**: a `Change` in a measure, at an onset, with a scope (the score's, a
  part's, one staff's), as `Held<T>` resolves them today. The header's are the first bar's.
- **Transposition**: on the part. A change of instrument inside a piece is sealed until `.fmn`
  can say it.
- **Repeats, endings, jumps**: on the `BarFrame`, as `.fmn`'s `barline`, `ending` and `jump`
  lines. `Score::playback_order()` gives the bars as played (`readback`'s `expand.rs` moves here).
- A part whose measure disagrees with the frame in a file (its own barline style, a fermata over
  its barline) keeps the difference in `MeasureGiven` or sealed on the barline.

### Sealed

```rust
pub struct Sealed {
    pub slot: Slot,        // where the writer puts it back
    pub xml: Box<str>,     // the file's bytes for it
    pub what: &'static str // "non-arpeggiate bracket": said to the person, and counted
}
pub struct SealedAt { pub at: Q, pub staff: u8, pub voice: Option<u8>, pub seq: u16, pub sealed: Sealed }
```

| Where it hangs | What goes there | From the scan's 23 categories |
| --- | --- | --- |
| A note of a chord | a child or attribute of one `<note>` the chord's others lack | chord whose notes differ |
| An event | a child of `<note>`, `<notations>`, `<ornaments>`, `<technical>`, `<articulations>`; an attribute on an element the model writes | non-arpeggiate, notehead in parentheses, accidental on a trill, fingering other than 1 to 5, slide, arrowed arpeggio, unnamed head, ornament, technical mark, lyric on a rest or grace note, a tie's missing end |
| A span | attributes of its start and stop elements | dashed slur or tie |
| A place in the measure | a whole `<direction>`, `<harmony>`, `<sound>`, mid-bar `<barline>` | loose symbol, bracket line, metronome without a plain number, barline inside a bar, instrument change, second segno or coda, a chord diagram |
| A barline | a child of `<barline>`, its `<bar-style>` | invisible barline, dashed or dotted barline, fermata over a barline |
| A measure | `<print>` beyond a break, `<measure-style>`, `<staff-details>` after the first bar | (the scan's "kept by the splice") |
| A part, the score | `<defaults>`, `<credit>`, the `<part-list>`, `<identification>`: the header's bytes whole | |
| A whole measure | a measure that cannot be read (below) | more than four voices on a staff; a length that is not its value's and fits no rule |

A `Slot` is one of a short list of places in the writer's output (`NoteChild(after)`,
`Notations`, `Ornaments`, `Technical`, `Articulations`, `Attr(element, name)`, `BarlineChild`,
`MeasureStart`). The writer has a hook at each. MusicXML's child order is fixed by its schema, so
the list follows the schema.

**A measure sealed whole** is the last resort and the only thing still "locked". It is a measure
whose reading does not come back as the same facts (section 4, the check). It is written as its
bytes and never anew. Spans whose ends lie in it are still linked: the reader takes the starts
and stops it finds there, as stubs, so the bars around it are not locked with it.

## 2. Where it lives

**A new crate, `fm-score`, in copyist.** Not inside `fm-transcribe`:

- The reader, the operations and the tables are not a compiler. `fm-transcribe`'s name and its
  description ("the .fmn compiler") stop fitting on the day the MusicXML reader lands.
- `fm-vector` depends on `fm-transcribe`. It should be able to depend on the model without the
  facade, and the facade on the model without the PDF reader.
- A crate boundary forces the model's types to be public and whole.

| Module | Holds | Depends on |
| --- | --- | --- |
| `fm_score::model` | the types above, `Q`, `Carry` | nothing |
| `fm_score::fmn` | `parse`, `parse_bar` (in a context), `print`, `print_bar` | model |
| `fm_score::derive` | accidentals, beams, stems, numbers, syllabic; `Carry` in, `Carry` out | model |
| `fm_score::musicxml` | `write`, `write_measure`; `read` behind the feature `read` | model, derive; `roxmltree` for `read` |
| `fm_score::ops` | `Op`, `Edit`, `fill`, `words` | model, derive |
| `fm_score::table` | time slices, notes; `**kern`. Behind the feature `analysis` | model |

Errors are the crate's own type (`Refusal`: a kind, a bar, a voice, and `Display` giving today's
sentence), not `anyhow`. `serde` stays optional. `fm-transcribe` keeps `compile`, `Compiled`,
`Checker`, `replace_bars`, `BarText`, `is_chord_symbol` and `Q`, each a few lines over
`fm-score`, so `fm-vector`, the CLI and Fermata's `pdf_answer.rs` compile unchanged.

### How Fermata depends on it

- `Cargo.toml` gains `fm-score = { git = …copyist, rev = … }` beside the two it has
  (`Cargo.toml:66-71`), one `rev` for all three.
- `xtask`'s `LAYERS` gains `("fm-score", &[])` and `fm-transcribe` becomes `&["fm-score"]`.
  Those entries are not workspace members and are never checked (`layers()` walks members only);
  they are kept for the record. `WASM_CRATES` gains `fm-score`, so `cargo xtask ci` checks it for
  `wasm32-unknown-unknown`.
- **Who may use it:** the apps (`fermata-web`, `fermata-cli`) and `fm-ui-egui`, all in `APPS`
  and free of the layer rule. No library crate depends on it in this design. `fm-ui-egui` does
  not need to at first: the app hands it plain data, as `pdf-review-kept.md` already says.
- **Wasm size.** `fm-transcribe` is already in the page's wasm (11.0 MB raw as measured in
  `deploy.yml:171`), so the model, the parser, the derivations and the writer add nothing: they
  are the same code moved. New in the page: the reader, the printer and the operations.
  `roxmltree` is there already through `fm-musicxml`. My estimate is 150 to 300 KB raw, 60 to
  100 KB gzipped; it is not measured, and the deploy's size table (`deploy.yml:181-195`) will
  say at the first pin bump. The `analysis` feature stays off in the web build.

### Fermata's own `fm-musicxml`: converge, in two steps, later

Stay separate now. There will be three MusicXML readers for a while (`readback`, `fm-musicxml`,
`fm-score`). That is useful while the new one is being proved, because the other two are
independent witnesses.

1. **The two readers as views (after the catalogue round trip passes).** `read_events` and
   `parse_str` become functions of the model: `Score -> ScoreEvents`, `Score -> fm_model::Score`.
   The gate is a test over the catalogue: the events from the model equal the events
   `fm-musicxml` reads today. It needs `fm-musicxml: [fm-model, fm-score]` in `LAYERS`, which
   puts a private, pinned crate under Fermata's lower layers (question 5).
2. **The text-to-text transforms stay where they are.** `repair`, `clefs`, `closed`, `cues`,
   `fold`, `strip` prepare text for the engraver and need no model. `extract_line`, `only_voice`
   and `unroll` would be shorter as model operations, and can move one at a time when one next
   needs work. No date.

`readback` stays as it is: a second reader that shares no code with the writer is what a test of
the writer wants.

## 3. The refactor, without changing a byte

### What "the same" means

For every text in the corpora, before and after each step:

- if it compiled, the MusicXML is the same bytes;
- if it was refused, the refusal is the same sentence. This matters as much as the bytes:
  `fm-vector` mends readings from the words of a refusal, so a refusal reworded, or another of
  two faults reported first, changes what the reader reads;
- `Compiled`'s counts and warnings are the same.

### The corpora

| | What | Size | How it is made |
| --- | --- | --- | --- |
| A | **copyist's tests.** Every text any test compiles, in `fm-transcribe` and in `fm-vector`, with its MusicXML or its refusal | several hundred texts | `FMN_KEEP` today keeps only `fm-transcribe`'s own tests and only successes. Step 0 makes the hook a `keep` feature that also records refusals and is on for `fm-vector`'s tests. |
| B | **The working set's readings.** The 298 scores' PDFs read by the reader at the base commit: each `out/ID.fmn`, `ID.musicxml`, `ID.log`, and `score.tsv` | 298 scores, 51,160 bars | `measure.py read && measure.py score`. The copies in the session scratch folder are from 29 Nov and an older reader (280 texts; a stored MusicXML no longer matches its text), so step 0 makes them anew. Because the reader compiles every system as it goes and mends from refusals, **the same `out/*.fmn` after a step proves the refusals too**, on every path the reader takes. |
| C | **The catalogue by way of `.fmn`.** Each of the 1,458 catalogue scores read into the model and printed as `.fmn`, then compiled | 80,757 bars | Cannot exist before the reader and the printer do (steps beyond the refactor). From then on it is frozen and joins A and B for every later change. |

The kept-back sets are not looked into. Their readings may serve as texts to compile (question 6):
a byte comparison reads no bar. If one differs, the fault is reproduced in A or B before anyone
opens the file.

The check is one command, `cargo run -p fm-score --example same -- GOLDEN_DIR`, which compiles
every text and compares hashes, plus the two `measure.py` commands. A step is done when it
prints no difference and the working set scores 99.80% and 103 wrong.

### The steps

| # | Step | What moves | Proved on | Days |
| --- | --- | --- | --- | --- |
| 0 | **Freeze.** The `keep` hook, the `same` example, corpus B made anew, hashes stored outside the repo | nothing | | 1 |
| 1 | **Split `lib.rs` by moving.** `q.rs`, `types.rs`, `parse.rs`, `place/*.rs`, `write.rs`, `tables.rs`. No line changes meaning. | files | A, B | 0.5 |
| 2 | **Said apart from derived.** `NoteEv` loses `beams`, `stem`, `accidentals`, the span numbers, `tie_stop`, `held_stop`, the syllables' `syllabic`: they go to a `Derived` table beside the notes, filled by the same code in the same order. `write` reads both. | fields | A, B | 1.5 |
| 3 | **`fm-score` exists; the said types move there and become public.** `Doc` becomes `Score` plus what only the parser needs (each event's line in the text, for refusals). `fm-transcribe` uses them. | types | A, B | 1.5 |
| 4 | **Pairing becomes links.** Slurs, hairpins, dashes, trills, ottavas, glissandos and ties are `Span`s made as each bar is placed; syllables go onto their events. `PlaceState` becomes `Carry` (what is inherited) plus the builder's own book-keeping. The fill check and the pairing refusals are raised by `fmn::parse`, in the same words. | the middle of `place_bars` | A, B | 3 |
| 5 | **The writer in `fm-score`, a measure at a time.** `write` becomes header, then `write_measure(part, bar, &Carry)` for each. `number_spans` runs before it as now. | `write.rs` | A, B | 1 |
| 6 | **`fm-transcribe` is the face.** `compile` is `write(derive(parse(text)))`; `Checker` keeps a `Score` and a `Carry`; `fm-vector` is not touched. | glue | A, B, and the measure | 0.5 |

Nine days. Two cautions:

- **Step 4 keeps the order of the pass.** Today each bar is checked, paired and derived before
  the next is looked at, so the first refusal reported is the first bar's. Step 4 changes where
  results are kept, not when they are worked out: still one driver, bar by bar, calling pair then
  derive. Splitting it into "pair every bar, then derive every bar" would change which of two
  faults is reported and is not done unless it is shown that the derivations cannot refuse.
- **`<divisions>` stays the whole score's** for a score compiled from `.fmn`. The writer takes
  it as an argument. Writing into a file with its own divisions is section 5's business.

After step 6 nothing a user sees has changed, and the model is public.

## 4. The MusicXML reader

`fm_score::musicxml::read(text) -> Score`. `roxmltree`, as the other two readers.

### How it reads

1. **Places.** The header's byte range and every `<measure>`'s are recorded. Bars are by
   position, not by number (multi-section files repeat their numbers).
2. **A measure at a time,** with a cursor in the file's divisions. Each element and attribute is
   on one of three lists, as `pdf-review-kept.md` asks ("nothing is dropped unseen"):
   **known** (into the model), **layout** (positions, widths, fonts: not kept in the model; they
   survive in the measure's own bytes and are dropped only if the measure is written anew), or
   neither, which is **sealed** where it stands. Nothing is skipped silently: an element on no
   list is sealed with its name as the reason.
3. **Spans linked** by number in file order (MuseScore reuses a slur number across voices; the
   scan's first false positive).
4. **Given, as differences.** The derivations are run on what was read. Where the file agrees,
   nothing is stored. Where it shows an accidental the derivation would not, the note is
   `Forced` (or `Parens`, `Brackets`): that is said, and `.fmn` prints it as `!`. A stem, a beam
   group, a hidden bracket, a placement that differs is a `Given` hint.
5. **Faithful, not mended.** A wedge with no stop is a span with `end: None`. The reader does
   not repair. Since an untouched measure is written as its bytes, a repair on reading would
   either be lost or would change bytes nobody edited. Mending (`fm-musicxml`'s `mend_source`,
   `repair_ties`) is an operation someone asks for.

### The check that makes sealing safe

Before a measure is first written anew, it is written anew **unedited** and the facts of that
writing are compared with the facts of its bytes. If they differ, the reader has misread
something it thought it knew: the measure is sealed whole, reported, and the edit refused with
the reason. So a misreading costs one bar's editing and never the music. The app pays this once
per measure edited. The test bed pays it for every measure of the catalogue, which is how the
reader is developed.

### What it handles first

| Round | Reads | By |
| --- | --- | --- |
| 1 | **The compiler's own MusicXML**, whole: everything `write`, `write_note` and `write_dir` emit. Nothing sealed, nothing given. | the inverse of the writer, element by element |
| 2 | **MuseScore's, by the scan's "expressible" table from the top**: notes and rests, lyrics with verses and extenders, slurs (also voice to voice), two to four voices a staff, dynamics, whole-bar rests, hairpins, articulations, words, tuplets (nested too), hidden rests and `<forward>`, pedal with discontinue and resume, cross-staff notes, clefs in a bar, arpeggios, time and key, tempo, grace notes plain, slashed and after, fermatas (on whole-bar rests too), barlines, tremolos, breath marks, bars longer or shorter than their time, ottavas, a part's own time, headless and cue notes, pickups, repeats and endings, ornaments, trill lines, bracketed accidentals, fingering, jumps, rehearsal marks, figured bass, chord symbols | the table's 70 rows are the checklist; each row is a test |
| 2 | **The scan's "soft" table as given hints**: `<sound dynamics>`, a dynamic or hairpin above the staff, a hidden tuplet number, `<instrument>` on a note, a breath mark's shape, `stem none`, a direction's offset, a rest's height, a repeat's `times`, hidden time, key and clef signatures, a pedal drawn as a line | 23 rows |
| 2 | **The scan's 23 gap categories, sealed** as the table in section 1 says | 23 rows; 800 bars of 80,757 |
| 3 | **Dorico, Finale, Soundslice, capella** (the 17-file real set and Fermata's fixtures): chord diagrams sealed inside their `<harmony>`, chord kinds outside the table sealed, the quirks below | the real set's 7 categories |

### The stretched rests

`docs/local-time-signatures.md`, "Decided", is the reader's rule, word for word:

- It applies **only in a bar where parts or staves are in times of different lengths at once**.
- A whole bar's rest is `BarRest` in its part's own time, whatever `<duration>` says.
- A plain rest is read at its written value (`<type>`, dots, its tuplet's ratio), not its
  `<duration>`, and the cursor moves by the written value.
- Notes are read as they are.
- Elsewhere a length that is not its value's is kept, as a share of the value.

The measure keeps its bytes, so nothing changes in the file until someone edits that bar; then
it is written at the part's own length, as the note decides. The fact comparison leaves out the
two durations the rule sets aside. A `<forward>` inside such a bar has no rule yet ("Not yet
known" in that note): if the bar then does not fill its own time, the check above seals it whole.

### Exporter quirks

| Exporter | What it writes | The reader |
| --- | --- | --- |
| MuseScore | slur numbers reused across voices | pairs in file order |
| MuseScore | `<staves>` restated at a section's start | not a change |
| MuseScore | stretched rests under a local time | the rule above |
| MuseScore | a headless, stemless note for a tie into a second ending | `-head:none`, as said |
| MuseScore | a hidden tuplet with mis-sized lengths | a share of the value; if the bar does not fill, sealed whole |
| Dorico | `<tie>` beside `<tied>` with reused numbers, ties across voices, a start with no stop | links by pitch and staff as `repair_ties` does; an end with no partner is `end: None` |
| Dorico, capella | a tuplet with no `<time-modification>`; quarters that last three eighths | a share of the value |
| Soundslice | a wedge start with no stop | a span with no end |
| Soundslice | rhythm slashes as stemless pitched notes; `_` liaisons in lyrics | read as written; mending is a separate pass |
| Sibelius with Dolet, older exporters | UTF-16 with a BOM, ISO-8859-1 | decoded first (`fm-musicxml`'s `encoding::text` rule); the source kept is the decoded text |
| any | `.mxl` | unzipped; the source kept is the inner file |

### What it must round-trip

| | Requirement | On |
| --- | --- | --- |
| R1 | `write(read(x)) == x`, the same bytes | every file (it holds by construction: every measure is its bytes) |
| R2 | **`write(anew(read(x))) == x`, the same bytes**, where `anew` marks every measure to be written anew | every compiler-written file: corpora A and B. This is the real test of round 1. |
| R3 | `facts(write(anew(read(x)))) == facts(x)`, bar by bar | the catalogue, the real set, the fixtures. The facts are the scan's (`barfacts.py`): pitch, onset, length, value, ties, slurs, tuplets, articulations, fermatas, arpeggios, lyrics, dynamics, hairpins, pedal, ottava, clefs, time, barlines. `barfacts.py` stays the judge: it shares no code with the reader. |
| R4 | `facts(compile(print(read(x)))) == facts(x)` for every bar with nothing sealed | the catalogue. The scan's own caveat asked for this ("a full round trip of every clean bar through a real converter would be the stronger test"). |
| R5 | One note changed: every other measure is the same bytes, but a neighbour the edit reached | one edit per score of corpus B and of the catalogue |

Targets for the catalogue at the end of round 2: no bar fails R3; measures sealed whole under
0.1% of bars (the one candidate the scan counts, more than four voices on a staff, is 4 bars;
lengths that fit no rule it did not count apart); bars with something sealed about 1%, the
scan's 800.

## 5. Editing

### The operations

From `bar_edit.rs`'s `Op` (built), `pdf-bar-editor.md`'s phases 3 to 9 (planned) and
`pdf-review-kept.md` (ties and slurs across bar lines, the word fix, an answer's rewrite).

```rust
pub enum Op {
    // notes
    SetValue { ev: EventId, base: u32 },            ToggleDot { ev: EventId },
    Step { ev: EventId, note: Option<u8>, by: i32 }, Alter { ev: EventId, note: Option<u8>, by: i8 },
    Octave { ev: EventId, by: i8 },
    Insert { after: Place, what: New },             Delete { ev: EventId },
    AddNote { ev: EventId, pitch: Pitch },          RemoveNote { ev: EventId, note: u8 },
    Tuplet { first: EventId, last: EventId, ratio: (u32, u32) },   Untuplet { ev: EventId },
    ToVoice { ev: EventId, voice: VoiceKey },       OnStaff { ev: EventId, staff: Option<u8> },
    SetGrace { ev: EventId, grace: Option<Grace> }, SetSize { ev: EventId, size: Size },
    // joins
    Tie { ev: EventId, note: Option<u8>, on: bool },
    AddSpan { kind: SpanKind, from: Anchor, to: Anchor },
    MoveEnd { span: SpanId, which: End, to: Anchor },   RemoveSpan { span: SpanId },
    // marks and words
    Mark { ev: EventId, mark: MarkKind, on: bool },
    SetSyllable { ev: EventId, verse: u8, text: String },
    JoinSyllable { ev: EventId, verse: u8, continues: bool, extends: bool },
    SetWords { dir: EventId, text: String },
    AddDirection { at: Place, dir: DirKind },       RemoveDirection { dir: EventId },
    // a staff's bar as text: an answer to a question, "rest the bar", the editor's text tab
    ReplaceVoices { bar: usize, staff: StaffRef, fmn: String },
}

impl Score {
    pub fn edit(&mut self) -> Edit<'_>;             // a draft: operations, then commit or drop
}
impl Edit<'_> {
    pub fn apply(&mut self, op: Op) -> Result<Applied, Refusal>;
    pub fn fill(&self, bar: usize) -> Vec<VoiceFill>;
    pub fn reaches(&self) -> Vec<usize>;            // every bar the draft changes, for "Also changes bar 64"
    pub fn loses(&self) -> Vec<Lost>;               // sealed things and hints the draft would drop
    pub fn commit(self) -> Result<Vec<usize>, Refusal>;   // the bars to write anew
}
```

| The editor's | The operation |
| --- | --- |
| `Op::Length`, `Dot`, `Step`, `Alter`, `Delete`, `Insert`, `Tie`, `Triplet`, `OtherVoice` (built) | `SetValue`, `ToggleDot`, `Step`, `Alter`, `Delete`, `Insert`, `Tie`, `Tuplet`/`Untuplet`, `ToVoice` |
| "+ note", 8↑ 8↓, rest (phase 3) | `AddNote`, `Octave`, `Insert` |
| the ⋯ sheet's marks (phase 7) | `Mark` |
| tie, slur, grace notes, cue size, other staff, other tuplets (phase 7) | `Tie`, `AddSpan`, `SetGrace`, `SetSize`, `OnStaff`, `Tuplet` |
| tempo, dynamics, directions, dashes (phase 8) | `AddDirection`, `SetWords`, `AddSpan { Dashes }` |
| lyrics (phase 9), the quick word fix | `SetSyllable`, `JoinSyllable`, `SetWords` |
| a tie out of the bar, into it, off; a slur made, moved, removed over any bars | `Tie`, `AddSpan`, `MoveEnd`, `RemoveSpan`: one operation each, the far note named by id |
| an answer's `Choice::rewrite`, "rest the bar", "The bar as text" | `ReplaceVoices`, one per staff, in one draft |

**`ReplaceVoices` and the editor as it is.** `bar_edit.rs` works on a bar's `.fmn` lines today,
and it keeps working: `fmn::print_bar(score, bar)` gives it the text, and `ReplaceVoices` takes
the text back. The text is parsed in the bar's context (its `Carry`: the keys, times and clefs in
force, the ties and spans open), then **reconciled** with what was there: an event of the same
onset, pitches and length in the same voice is the same event and keeps its id, its hints and
what is sealed on it. Only an exact match keeps them. What is not matched is new, and what was
there and is gone is in `loses()`. So the text editor gains the model's properties without
changing, and it can move to operations by id one key at a time.

### The fill check, in words

One count and one wording, in `fm-score`:

```rust
pub struct VoiceFill { pub voice: VoiceRef, pub has: Q, pub wants: Q }
impl VoiceFill {
    pub fn sentence(&self, names: &Names) -> String;   // "The lower voice runs a quarter past the barline."
    pub fn short(&self) -> String;                     // "a quarter over", "a half short"
}
```

- `length_words`, `sentence`, `off` and `who` move from `bar_edit.rs` (`:720-853`) to `fm-score`
  as they are, with their tests ("a triplet eighth over").
- The compiler's refusal for the same fault (`bar 12: P.1/2 lasts 5/4, other voices 4/4`,
  `lib.rs:2428`) is the same `VoiceFill` formatted by the `.fmn` front end, unchanged.
- **An operation is never refused for the fill.** A draft may be short or over while it is being
  made. `commit` refuses a bar that does not fill, and the editor dims "Use this bar" by `fill()`
  as it does now by its own count.
- Other refusals carry their kind and their places, so the editor can point at a note, and
  `Display` gives the sentence: "bar 64's first note sings 'me'; a tied note sings nothing".

### Writing only what was touched

`derive` is a function of one part's measure and what it inherits:

```rust
/// What a measure inherits from those before it, and hands on.
pub struct Carry {
    pub key: PerStaff<Key>, pub time: PerStaff<Time>, pub clef: PerStaff<Clef>,
    pub ottava: PerStaff<i8>,                    // and per voice
    pub tied: Vec<(VoiceKey, Pitch, SpanId)>,    // ties out of the last notes
    pub open: Vec<(SpanId, u8)>,                 // spans running on, with their numbers
    pub verses: Vec<(VerseKey, bool, bool)>,     // the last syllable: its word goes on, it is held
    pub divisions: Option<u32>,                  // the file's, when writing into one
}
pub fn derive(m: &Measure, spans: &Spans, carry: &Carry) -> (Derived, Carry);
```

This is `PlaceState` less the pairing book-keeping, and `Checker` already shows the compiler runs
from one. After a draft commits:

1. The measures whose content changed are **touched**. Each is derived from the `carry_out` of
   the measure before it, and written by `write_measure`.
2. If a touched measure's `carry_out` differs from what it was, the next measure is derived
   twice, under the old carry and the new. If what would be written is the same, it stops there.
   If not, that measure is touched too, and the rule repeats.
3. Every other measure is copied from its bytes.
4. A measure whose `stamp` is again what it was when read (an edit undone) is copied from its
   bytes again.

How far step 2 goes: a tie made into the next bar reaches that bar (its first note gains the
tie's end and loses the accidental the tie hides). A word's hyphen changed reaches the bar with
the next syllable. A slur made from bar 3 to bar 6 touches 3 and 6; the carry through 4 and 5
changes (a span is open) but nothing written in them does, so they stay their bytes. A key
change would run to the next key change, which is right.

**Divisions.** A measure written into a file uses the file's `<divisions>`. Where a new length
is not a whole number of them (a triplet in a part that had none), the measure opens with its
own `<divisions>` and **closes by stating the old one again**, in an `<attributes>` after its
last note. `pdf-review-kept.md` has the next measure state the old one, which would write a
measure nobody edited. MusicXML allows `<attributes>` anywhere in a measure; whether Verovio and
MuseScore both take a closing one is to be tried in the first week (a risk below).

**The measure's tag** keeps its `number`, `implicit` and `id`, and loses its `width`, as
`pdf-review-kept.md` has it. `<print>`, `<barline>` and jump signs are the frame's or sealed on
the measure and are written back in their places.

### Given hints in an edited bar

This answers question 6 of `pdf-review-kept.md`: **an unchanged note in an edited bar keeps its
own engraving, except its position.**

| Hint | Kept in a measure written anew | Dropped |
| --- | --- | --- |
| stem direction | on every event not changed | when the event's pitch or voice changed, or the staff's number of voices did |
| beams | for a beam group none of whose events was added, removed or changed in length | otherwise the group is beamed by the rule |
| accidental shown | a courtesy accidental is said (`Forced`), so it stays | when the note's pitch changed. What an earlier note's change makes needed or needless is derived. |
| tuplet bracket and number hidden | while the tuplet's members are the same | |
| placement above or below; a fermata's shape; `<sound dynamics>` | on the item | when the item is removed |
| a note's `id`; the file's voice numbers; colour and font | on the item | |
| a rest's height | on a rest not changed | |
| `default-x`, `default-y`, `relative-*`, bezier points, the measure's `width` | never: they placed the old content | always |

### Spans and words across bar lines, with no scratch score

The current plan converts every bar to text, compiles the whole score twice and compares, so that
the compiler sees both ends of everything. Here:

- A span is an object. Writing a measure asks the table which spans start or end on each of its
  events and writes those marks with the span's number. The other end is in another measure,
  which is not written unless its own end moved.
- A hairpin, a line of dashes, an ottava or a trill line that runs through a bar leaves no mark
  in it. The 22,324 bars the scan counts (27.64%) are bars like any other.
- A bar wholly under an ottava knows it from its `Carry`, and writes MusicXML's sounding pitches
  from the written ones.
- A bar that starts in the middle of a word derives `middle` or `end` from the `Carry`'s verse
  state. The 14,652 such bars need no lead-in bar.
- An operation whose far end would be in a measure sealed whole is refused, in words. A span
  that merely passes over such a measure is unaffected.

## 6. `.fmn` as a view

### The printer

`fmn::print(score)` and `fmn::print_bar(score, bar)`. One normal form: lengths said once and
carried, `~` where a tie lands on its voice's next note and `~~` where it lands later, a slur
named only where the plain rule would pair it otherwise, pitches as written.

| Law | Holds? |
| --- | --- |
| `parse(print(m)) == m` on the said layer | **Yes**, and it is the printer's test: over corpora A and B, and over the catalogue for bars with nothing sealed (R4 is the same law seen from the MusicXML side). |
| `compile(print(parse(t))) == compile(t)`, the same bytes | Yes: corpora A and B. This is how the printer is proved before any reader exists. |
| `print(parse(t)) == t` | No. The text comes back in the normal form, its comments gone. |
| Ids | Equal up to renaming. Ids are given in reading order and are not kept between sessions; what Fermata stores for a half-edited bar stays the bar and its text. |
| Given hints | Not printed by default, so not kept. `print` with `given: true` prints those `.fmn` can say (`[ ]`). A stem has no `.fmn` word. |
| Source bytes | Not in the text. A score parsed from `.fmn` is written anew whole. |
| The header's sealed bytes, `<print>`, page layout | Not in the text. `.fmn`'s header carries its own twelve lines. |

### Sealed, in `.fmn`

Two forms, chosen by the caller:

- **By reference**, for a bar's text in the editor: `-x:17` after a note, `\x:17` at a place.
  The number names a sealed fragment of the score the text came from. `ReplaceVoices` resolves
  it; moving the token moves the fragment; deleting it is a loss the draft reports. A plain
  `compile` refuses it ("sealed fragment 17 has no score to come from").
- **Inline**, for a file: `-xml:"<notehead parentheses=\"yes\">normal</notehead>"`,
  `\xml:"<direction>…</direction>"`, using the `\"` escape `pdf-review-kept.md` already adds to
  quoted words. Ugly, whole, and it makes the first law hold for sealed things too. A measure
  sealed whole prints as one such line for its part. (Question 3.)

### The PDF reader

Now, nothing changes: `fm-vector` writes text, the text is parsed into the model, and the
model's writer is the compiler it always called. Its `Review` maps onto the model so:

| The reader's | On the model |
| --- | --- |
| `Reading::fmn` | `fmn::parse` gives the piece's `Score`. Fermata keeps the MusicXML as the master, as decided, and reads it into a `Score` when the piece opens. |
| `Choice::rewrite: Vec<BarText>` (an answer) | one draft: `ReplaceVoices` for each `BarText`, then `commit` |
| "the score already holds this reading" (`holds`, `choice_key`'s `reading`) | the rewrite parsed in the bar's context equals what the model holds. Today it is a comparison of text. |
| `Question::draft` (no reading fits) | the editor's seed, as text, as now |
| "Rest the bar" | `ReplaceVoices` with no lines |
| a refusal read back as text to mend a reading | `Refusal`'s kind and places, the sentence unchanged. Each site in `fm-vector` moves when it is next worked on, each proved by corpus B. |

**The reader building the model directly** is later and optional. It would replace `write.rs`
and the five text scanners (`audit.rs`, `dashes.rs`, `longbars.rs`, and those in `read.rs` and
`review.rs`) with questions asked of the model. The gate is corpus B: the same MusicXML and the
same measure. It buys no reading accuracy by itself, so it should wait until one of those
scanners needs real work.

## 7. Analysis output

### Two tables

`fm_score::table`, behind the feature `analysis`, and a `score-table` example binary.

**Slices** (wide, Humdrum-like): one row per onset at which any voice starts something, one
column per voice.

| Column | Holds |
| --- | --- |
| `score` | the file's name |
| `bar`, `label` | the bar's index and its printed number |
| `onset` | from the bar's start, in quarters, as a fraction (`3/2`) |
| `abs` | from the score's start as written (or as played, with `--unrolled`) |
| `beat` | the beat in the bar's time, from 1 |
| `time`, `key` | in force: `6/8`, `-3` |
| `next` | the time to the next slice |
| `bass`, `pcs` | the lowest sounding MIDI note and the set of pitch classes sounding, held notes included |
| one per voice, `P1.1/1` | at a start: `c4 e4 g4:4.` (pitches, value), `r:4`, a grace note with `g`; `~` first where the note is tied from the one before; `.` while a note sounds on; empty where the voice has nothing |
| optional | `P1.lyrics1` (the syllable), `P1.1.dyn` (dynamics and hairpins), `harm` (chord symbols) |

`--pitch written|sounding|midi` chooses the spelling. In a bar where parts are in times of their
own, onsets are each part's own quarters from the bar's start.

**Notes** (long): one row per note, for a data frame or DuckDB: `score, bar, onset, abs, part,
staff, voice, midi, step, alter, octave, len, value, dots, tuplet, tied_from, tied_to, slurred,
grace, syllable, dynamic`. The scan's Python (`barfacts.py`, `gaps.py`) rereads the XML for
exactly these.

TSV first; Parquet if wanted, behind its own feature.

A third, free: `score.sealed()` lists every sealed thing with its `what`. Run over the
catalogue it is the scan's gap table, kept current, and each row is an `.fmn` work item.

### `**kern`

Possible and not first. It is the slices table with other tokens (`4.c`, `[` `]` `_` for ties,
`*^` and `*v` where a staff's voices come and go, `**text` and `**dynam` spines). About 2 days
after the slices. One way only, and lossy (cross-staff notes, sealed things). It is worth it only
if Humdrum's tools or music21's reader are wanted on the catalogue (question 4).

### Speed

Not measured; targets, to be checked when the reader exists.

| | Target | Why it should hold |
| --- | --- | --- |
| The catalogue (1,458 scores, 80,757 bars, 1.2 million notes) read and both tables written | **under 10 s on one thread, under 2 s on eight** | about 7 ms a score. The largest readings (2,700 notes, 760 KB of MusicXML) compile in roughly 5 to 15 ms on top of process start, measured through the example binary and so only roughly. Analysis reads with `keep_source: false` and no hints. |
| A score read when a piece opens | under 30 ms natively for a four-page song | once per piece, not per edit |
| An edit: operation, derivation, the file written | under 5 ms | one or two measures derived; the rest is copying bytes |

The current plan converts and compiles the whole score twice for every edit.

## 8. Phases and costs

Days are one person's, rough, in the same coin as `pdf-review-kept.md`.

### The model's phases (copyist)

| # | Phase | Proved by | Days |
| --- | --- | --- | --- |
| M0 | Freeze: the `keep` hook, `same`, corpus B anew | | 1 |
| M1 | The model extracted: steps 1 to 3 of section 3 | A, B | 3.5 |
| M2 | Parser to model: step 4 | A, B | 3 |
| M3 | Model to writer, a measure at a time: steps 5 and 6 | A, B, the measure | 1.5 |
| M4 | The `.fmn` printer, a score and a bar | `compile(print(parse(t))) == compile(t)` on A, B | 2 |
| M5 | The MusicXML reader, round 1: the compiler's own | R1, R2 on A, B | 3.5 |
| M6 | Operations, drafts, `Carry` followed forward, the splice, `ReplaceVoices` with reconciling, fill in words, words | R5; the splice's tests from `pdf-review-kept.md` | 4.5 |
| M7 | The reader, rounds 2 and 3: MuseScore and the others, given hints, sealing, the stretched rests, the check | R3, R4 on the catalogue; corpus C frozen | 6 |
| M8 | The two tables and the binary | the notes table against `barfacts.py` | 1.5 |
| M9 | *Optional.* `**kern` | | 2 |

### Side by side

| What is delivered | Current plan (`pdf-review-kept.md`) | Days | With the model | Days |
| --- | --- | ---: | --- | ---: |
| Fermata 1, kept | as written | 1.5 | **the same, start now** | 1.5 |
| Fermata 3, reopened | as written | 2.5 | **the same, start now** (one seam, below) | 2.5 |
| Fermata 4, the same PDF again | as written | 1 | **the same, start now** | 1 |
| A bar out of a compiler-written score and back (phase 2, copyist) | `bar_text`, `put_bars`, `check_bars`, `settle_words`, `bar_alone`; a scratch score compiled twice | 6 to 6.5 | M0 to M6 less the word operations | 18.5 |
| The same, Fermata's side (phase 2) | `InApp` on the score | 1.5 | `InApp` holds a `Score`; answers are drafts | 1.5 |
| Fix bar N (phase 5) | | 1 | the same | 1 |
| Either side (phase 6) | several bars' texts per edit; `settle_words` | 3 | neighbours from the model; a tie across is one operation | 2 |
| The word (phase 7) | `\"`, `bar_words`, `set_word` (1.5); Fermata (2.5) | 4 | `SetSyllable`, `SetWords`, `words()` (0.5, in M6); `\"` is still wanted but no longer on this path; Fermata (2) | 2.5 |
| **Everything asked for now (1 to 7)** | | **20.5** | | **30.5** |
| The word from the score's popup (phase 9) | a `<text>` changed in place, by its own code | 1 | the same operation | 0.5 |
| Any score editable (phase 10), copyist | first run (1), converter widened (5 to 7), spans across a locked bar (2) | 8 to 10 | M7 | 6 |
| The same, Fermata's side | | 2.5 | the same | 2.5 |
| **Through any score** | | **32 to 34** | | **39.5** |
| The bars still locked (0.99%, 23 categories) | each an `.fmn` work item before its bars open: 14 small, 6 medium, 3 unnamed in the scan; at half a day and a day and a half, **15 to 18 days** | (15 to 18) | sealed on their notes; the same work items remain, by choice and in any order | 0 |
| An imported file's stems, beams and ids in an edited bar | lost (its question 6) | | kept | 0 |
| A table for corpus analysis | none | | M8 | 1.5 |
| Corrections carried to a new reading (phase 8) | | 2.5 | the same | 2.5 |

What the extra ten days before the first edit buy: no scratch score and no second compile; no
bar locked for what `.fmn` lacks; spans and words across bar lines as ordinary data; hints
kept; the printer, so `.fmn` is a view; the reader's second half at 6 days, not 8 to 10; and
nine of those days are a refactor with a yes-or-no check after each step, where the current
plan's six are new code whose proof is tests still to write.

What it costs: the first thing a user sees from editing comes about ten working days later.
Nothing that works today stops working meanwhile: the review before Done runs on the `.fmn` the
app holds, as now.

### What in `pdf-review-kept.md` changes

| Section | Change |
| --- | --- |
| "Decided" | Stands. The MusicXML is still the master; `.fmn` is still not kept. Add: the model is what an edit is made on. |
| "A bar out of the MusicXML, and back": the five functions | Replaced by `musicxml::read`, `Score::edit`, `Op`, `fmn::print_bar`, `musicxml::write`. `bar_alone` is `write` of one bar in its `Carry`. `Locked` remains only for a measure sealed whole. |
| "How it is done", steps 1 to 3 | Replaced by section 5 here: read once, operate, write the touched measures. Step 4 (nothing changed, nothing written) holds by the `stamp`. |
| "The splice's rules" | Stand as the writer's rules for a touched measure, but three: `<divisions>` is restated at the measure's own end; note ids and hints are kept on unchanged notes; "a span's end in a locked bar: refused" applies only to a measure sealed whole. |
| "What it must round-trip" | R1 to R5 here. "Anything on neither list locks the bar" becomes "is sealed where it stands". |
| "Flag to edit", item 5 (a locked bar) | The screen stays, for a measure sealed whole. New and small: a note with something sealed on it shows a mark, and a draft that would drop it says what ("this removes a non-arpeggiate bracket") before "Use this bar". |
| "The bars either side" | The surface stands. `ReviewAction::Write` and `Check` carry a draft, not a list of bars and texts; "Also changes bar 64" is `reaches()`. |
| "Quick word fix": `bar_words`, `set_word`, `Word { line, token }` | Replaced by `words(bar)` (each with its event's id) and `SetSyllable`, `SetWords`. While the editor is on text, `print_bar` gives the line and token for each. `\"` is still added to `.fmn`, as its own work item. |
| "How it goes in", the popup (phase 9) | The same operation. No separate code that edits `<text>` in place. |
| "Scores not read from a PDF" | "The converter, widened" is M7. "One thing a locked bar costs its neighbours" and its 2 days go. "A bar `.fmn` cannot say" becomes a sealed mark on a note. |
| "Module changes": copyist's row | `fm-score`, as section 2. `pdf_answer.rs`'s `apply` and `bar_score` become a draft and a one-bar write. |
| "Tests": the converter's | Stand, restated on operations. `a_locked_bar_says_why_and_offers_only_close` stays, for a measure sealed whole. |
| "Phases" | 2 is M0 to M6. 9 folds into 7. 10's copyist part is M7. |
| Question 6 | Answered: kept, except positions. |
| "What is kept, and where", "Lifecycle", "A newer reader", "Pieces imported before", "Failure cases" (all but the locked rows) | Unchanged. |

### What can start now

- **Phase 1 (kept)** and **phase 4 (the same PDF again)** touch the package, the store and
  intake. Nothing in them knows how a bar is edited.
- **Phase 3 (reopened)** can start, with one seam. After a reload the app no longer holds the
  working `.fmn`, so an answer given then has nothing to be applied to until a score can be
  edited (M6). Either the reopened review is read-only for answers until M6, or the working
  `.fmn` is kept in `PieceState` as a bridge and removed at M6 (question 2). Restoring the
  card, Done closing it, the worker's `hold`, the menu entries and half-edited bars do not wait.
- **M0** can start the same day; it changes no behaviour.

## 9. Risks

| Risk | What limits it |
| --- | --- |
| Step 4 changes which refusal comes first, and the reader's measure moves | The pass keeps its order. Corpus B's `out/*.fmn` shows any such change at once. |
| `fm-vector` depends on refusals' words | The words are frozen by corpora A and B. `Refusal`'s kinds let it stop depending on them, a site at a time. |
| A closing `<attributes><divisions>` is misread by Verovio or MuseScore | Tried in M0's week on five files with `tools/validate/trip.py` and Fermata's engraver. The fallback is one inserted line at the next measure's start, the rest of it its bytes. |
| The reader thinks it knows an element and misreads it | The check before a measure is first written anew, and R3 over 80,757 bars. A misreading seals a bar; it does not change music. |
| Reconciling a text edit pins a hint or a sealed thing to the wrong note | Only an exact match (voice, onset, pitches, length) keeps them. Otherwise the draft reports a loss. |
| A sealed fragment is written back in an order the schema forbids | Slots follow the schema's order; `tools/validate/xsdcheck.py` on every measure written anew in the test bed. |
| The model grows past `.fmn` | The rule of section 1: a field enters with its syntax. |
| Ten days more before the first edit | Phases 1, 3 and 4 fill them on Fermata's side. Each of M0 to M3 ends in a check that says yes or no. |
| Three MusicXML readers | Two are witnesses for the third. Convergence is section 2's two steps, after R3. |
| The estimates | M7 is the least certain: no file of another program has been through anything yet (as the current plan also says of its phase 10). |

## Questions for the user

1. **The order.** The model first means the first edit a user sees comes about ten working days
   later than with the bar converter, and the whole costs six to eight days more through "any
   score", before counting the 15 to 18 days of `.fmn` work the converter would still need for
   its locked bars. Is that the trade wanted, with Fermata's phases 1, 3 and 4 filling the wait?
   The alternative is to build the converter now and throw it away when the model lands.
2. **Phase 3's seam.** After a reload and before M6, should a reopened review take no answers,
   or should the working `.fmn` be kept in `PieceState` as a bridge to be removed?
3. **Sealed XML inside an `.fmn` file.** Is `\xml:"…"` acceptable as part of the language, so a
   whole imported score can be said in `.fmn` without loss? The other way is that `.fmn` shows
   only a reference and a score with sealed things has no complete `.fmn` form.
4. **`**kern`.** Is the slices table enough for the corpus work in mind, or are Humdrum's tools
   wanted (2 days more)?
5. **Fermata's reader.** May `fm-musicxml`, a lower-layer crate of Fermata, come to depend on
   `fm-score`, a private crate pinned by commit? That is what lets `read_events` become a view
   of the model. If not, the two readers stay apart and are only tested against each other.
6. **The kept-back sets as texts.** May their readings be compiled for the byte check, never
   opened, with any difference reproduced on the working set before it is looked at? Without
   them the check rests on the tests and the 298.
