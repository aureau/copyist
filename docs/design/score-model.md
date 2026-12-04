# The score model at the centre

A design, 2026-12-01, with the user's decisions of the same day worked in ("Decisions", at the
end). References are to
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
- **Anything the model cannot say is a gap, and a gap is work.** Nothing unknown is carried
  inside the model: no XML kept beside a note, no opaque fragment. What neither the model nor
  `.fmn` can say is implemented in both (the gap scan's table is the list). Until a gap is
  closed, the MusicXML reader marks the bar it is in as **not editable**, with a reason naming
  the gap. The bar's bytes are still the file's, so the file is written back whole. That is
  0.99% of the catalogue's bars today (800 of 80,757, in 23 categories).
- **An untouched measure is the file's own bytes.** Every measure read from a file remembers
  where its bytes are. Writing copies them. Only a measure an edit reached is written anew.
- **An edit is an operation on the model.** It names notes by id, so a tie or a slur across a
  bar line is one operation, with no scratch score and no second compile. A boundary state (the
  `Carry`) says what a measure inherits; after an edit it is followed forward only as far as it
  changes anything. The 27.6% of bars with a span end or a word across a bar line need no
  special handling: the span is an object and the far end is not rewritten.
- **The compiler does not change by one byte on the way.** The refactor is seven steps, each
  proved by comparing every compiled file, and every refusal's words, over frozen corpora. The
  PDF reader's measure (99.80% of bars given as read right, 103 wrong, working set) is one of
  the checks.
- **The cost is higher and comes earlier than the current plan's.** About 18.5 days in copyist
  before the first edit lands, against about 8 for the bar converter and its word functions.
  Through "any score is editable" it is about 38 days against 32 to 34. Both plans then owe the
  same `.fmn` work for the bars with a gap (15 to 18 days by the scan's sizes). The current plan
  also has no answer to keeping an imported file's stems and beams, and has no analysis output.
- **One MusicXML reader for the whole system, in copyist.** Fermata's player stops having its
  own: what it reads today (`fm-musicxml`'s `read_events` and `parse_str`) becomes a view of
  this model, and `fm-musicxml` shrinks to a thin adapter or goes. A phase of its own (MR,
  section 2 and section 8), after the reader exists; about 8 days.
- **Fermata's phases 1 (kept), 3 (reopened) and 4 (the same PDF again) are not affected** and
  can start now. Phase 3's reopened review takes no answers until a score can be edited (M6):
  there is no bridge.

The six questions this design asked are answered at the end. One is still open.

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
| **Source** | The byte range of each measure and of the header in the file read | The MusicXML reader | No |

The rule that keeps the model and `.fmn` together: **a field enters the said layer in the same
change that gives it `.fmn` syntax.** Until then the thing is a **gap**: it is in neither, and a
bar of a file that holds one is not editable ("Gaps", below). This is the standing rule ("a
limit of `.fmn` is work in `.fmn`") turned into the model's definition, and it is what lets
`parse(print(m)) == m` be stated at all. There is no layer for unknown content: the model never
holds XML.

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
}

pub struct Measure {
    pub changes: Vec<Change>,     // a key, a time, a clef, a tempo: at an onset, with its scope
    pub voices: BTreeMap<VoiceKey, Voice>,   // (staff, voice): `.fmn`'s P.1/2
    pub loose: Vec<Direction>,    // a direction at an onset where no voice has an event
    pub given: Option<Box<MeasureGiven>>,   // the file's voice numbers, its own barline, `implicit`
    pub closed: Option<Closed>,   // not editable: the gap (or the misreading) and where it is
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
}

pub struct Note {                 // one pitch of a chord
    pub step: Step, pub alter: i8, pub octave: i8,   // as written
    pub shown: Shown,             // Auto | Forced | Parens | Brackets
    pub head: Option<Head>,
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
}
```

- `Spans` indexes them by start, by end, and by the bars they cover.
- A slur that overlaps another or leaves its voice is two spans with their own ends. The
  `.fmn` printer says them as named slurs (`(2 … )2`) where the plain rule would pair them
  otherwise.
- A tie whose far end is missing is `end: None`. A tie in from nowhere has no `.fmn` syntax
  yet: it is one of the scan's 23 gaps, and until it is closed its bar is not editable.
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
- **Transposition**: on the part. A change of instrument inside a piece is a gap until `.fmn`
  and the model can say it.
- **Repeats, endings, jumps**: on the `BarFrame`, as `.fmn`'s `barline`, `ending` and `jump`
  lines. `Score::playback_order()` gives the bars as played (`readback`'s `expand.rs` moves here).
- A part whose measure disagrees with the frame in a file (its own barline style, a fermata over
  its barline) keeps a difference of drawing in `MeasureGiven`. A difference of content (a
  fermata over a barline, an invisible barline) is a gap.

### Gaps

A gap is something a file says that the model and `.fmn` have no word for. The rule (decided):
**a gap is implemented in `.fmn` and the model; it is never carried around opaquely.** There is
no sealed layer, no XML in the model, and no `\xml:"…"` in `.fmn`.

```rust
pub struct Closed {
    pub why: Why,            // Gap | Misread | Unreadable
    pub what: &'static str,  // "non-arpeggiate bracket": said to the person, and counted
    pub at: Option<(Q, u8)>, // where in the measure, when it has a place: onset, staff
}
```

- **Until a gap is closed, the bar it is in is not editable.** The MusicXML reader sets
  `closed` on the part's measure, with the gap's name. Every operation that would write that
  measure anew is refused with that reason ("bar 27 holds a non-arpeggiate bracket, which cannot
  be edited yet").
- **The bar is still read as far as it is known**, for the tables, for the playing order, and
  so that spans and words that cross it are linked: the bars around it are not closed with it.
- **Its bytes are the file's** (the source layer), so the file is written back whole and the
  gap is still in it. That is the file's own text copied, not content the model holds.
- **A file with a closed bar has no complete `.fmn` form.** `fmn::print` refuses it, naming the
  first gap. `fmn::print_bar` prints any bar that is not closed.
- `score.gaps()` lists every closed measure with its `what`. Run over the catalogue it is the
  scan's gap table, kept current: the to-do list.

The scan's 23 categories (`stats_catalogue.md`: 800 bars of 80,757, 0.99%) are that list, each a
work item in `.fmn` and the model together:

| Kind | Gaps (bars in the catalogue) |
| --- | --- |
| A note or chord | chord whose notes differ in head, size or staff (92); non-arpeggiate bracket (81); notehead in parentheses (52); accidental on a trill or mordent (28); lyric on a rest or grace note (21); fingering other than 1 to 5 (8); slide (8); arpeggio with an arrow (3); a head (2), an ornament (1), a technical mark (1) with no name in `.fmn` |
| A span | dashed slur or tie (57); tie with one end missing (55) |
| A place in the measure | loose symbol placed by hand (117); bracket line over the staff (51); metronome mark without a plain number (42); barline inside a bar (26); instrument change (24); second segno or coda (13) |
| A barline | invisible barline (63); fermata over a barline (61); dashed or dotted barline (8) |
| A whole measure | more than four voices on a staff (4) |

The scan's greedy order (its last table) is the order to close them in.

**Every element and attribute of a file is on one of four lists**, and nothing is on none:

| List | What happens to it | Examples |
| --- | --- | --- |
| **Known** | into the said layer | notes, spans, words, marks, breaks |
| **Given** | a typed hint beside the thing it draws, kept when its measure is written anew (section 5) | stems, beams, a shown accidental, placement, `<sound dynamics>`, a note's `id`, a staff hidden or resized from a bar on |
| **Layout** | not in the model. It lives in the measure's bytes and is dropped only when that measure is written anew | `default-x`, `relative-y`, fonts, bezier points, a measure's `width`, the margins and distances in `<print>`, `<measure-style>` for a multi-measure rest |
| **Gap** | the measure is closed | the table above, and any element or attribute on none of the other lists, with its name as the reason |

The given layer is typed, never text: a hint is a drawing choice for something the model says
(which way a stem goes), so it has a field. What has no field is a gap.

The header (`<work>`, `<identification>`, `<defaults>`, `<credit>`, the `<part-list>`) is read
for what the model's `Header` and `Part` say. Its bytes are the source's, and no operation in
this design writes the header anew, so nothing in it needs carrying.

**A measure that cannot be read at all**, or whose reading does not come back as the same facts
(section 4, the check), is closed the same way, with `Why::Unreadable` or `Why::Misread`. Spans
whose ends lie in a closed measure are still linked: the reader takes the starts and stops it
finds there, so the bars around it stay open.

### Doubts

A doubt is a reading the foreign reader kept but a person should confirm. Unlike a gap it closes
nothing: the bar plays, draws, prints and is written anew as any other. `Score::doubts()` lists
them as (part, bar, `Doubt`); a `Doubt` says what (`Doubted::SpanEnd { kind, missing, how, on }`:
the span's kind, the end the file leaves out, how it was read, the note, pitch or mark the end
the file has is on) and the line of the file's element (`xml_line`).

- **A span's end with no partner** in a file the compiler did not write is doubted: well-formed
  MusicXML pairs every start with a stop, so the exporter likely dropped one. It is read as
  before: said alone (`(:open`, `\!:end`, `~:open`, ...), or, for a slur whose start is followed
  by `continue`s and never stopped (Soundslice), ended on the last note carrying a `continue`
  of its own: an ordinary slur whose stop the file writes as a `continue`
  (`SpanGiven::stop_as_continue`). Its voice's notes are walked in order; a note's
  `continue`s of the number that the paired slurs open over it do not account for are the
  slurs never stopped still open over it, the latest started ending first where they are
  fewer (they nest), all of them where it has none (a rest is passed over). Every other
  `continue` is a note's hint (`Given::slur_continues`), written again when its measure is
  written anew (before, they were dropped and such measures closed as misread). A trill
  line's, a hairpin's, a line of dashes' or an ottava line's `continue` still closes its bar
  by name: neither the catalogue nor the open real files have one.
- **A tie's end alone** is doubted only where no convention explains it: a tie across a seam
  of the playing order (from the note ending the bar before a repeat back, an ending's last
  bar, a jump or the piece's end; onto the note starting the bar after one) and a tie left to
  ring (a start whose voice does not go on with its pitch) are not doubted.
- A file the compiler wrote (`COMPILER_MARK`) and a score from `.fmn` have no doubts: there the
  `.fmn` said the end alone.
- **An edit**: a doubt stays with its bar until what it names is edited. `commit` drops a
  doubt whose note or mark is gone, whose end is no longer said alone there, or whose span is
  gone or has other ends (`Doubt::holds`).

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
| `fm_score::table` | time slices, notes. Behind the feature `analysis` | model |
| `fm_score::sound` | what is heard: sounding pitch, ties merged, the playing order (for the player's view) | model |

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
- **Who may use it:** for editing, the apps (`fermata-web`, `fermata-cli`) and `fm-ui-egui`,
  all in `APPS` and free of the layer rule; `fm-ui-egui` does not need to at first, since the
  app hands it plain data, as `pdf-review-kept.md` already says. For reading, `fm-musicxml`
  (below), once the phase MR is done.
- **Wasm size.** `fm-transcribe` is already in the page's wasm (11.0 MB raw as measured in
  `deploy.yml:171`), so the model, the parser, the derivations and the writer add nothing: they
  are the same code moved. New in the page: the reader, the printer and the operations.
  `roxmltree` is there already through `fm-musicxml`. My estimate is 150 to 300 KB raw, 60 to
  100 KB gzipped; it is not measured, and the deploy's size table (`deploy.yml:181-195`) will
  say at the first pin bump. The `analysis` feature stays off in the web build.

### One reader: Fermata's `fm-musicxml` moves onto the model

Decided: **there is one MusicXML reader in the system, and it is this one, in copyist.**
Fermata's player stops having its own. Nothing in Fermata changes in this stage; this is the
plan for the phase (MR in section 8).

**What Fermata reads today** (`crates/fm-musicxml`, 14,260 lines, 204 tests; Fermata branch
`pdf-vector`):

| Piece | Lines | What it gives | Who calls it |
| --- | ---: | --- | --- |
| The structure reader: `parse_str`, `read_bytes`, `read_path`, `read_credits` (`lib.rs`) | 481 | `fm_model::Score { title, bars }`: each bar's label, pickup, time, measured length, repeats with their times, endings, segno, coda, to-coda, fine, da capo, dal segno, key, chord symbols (root, kind, bass), rehearsal mark. From the first part. | `fm-render` (the player), `fm-engrave` (bar order for unrolling), `fm-diction`, both apps, the CLI (about 41 calls) |
| The event reader: `read_events`, `parse_events` (`notes.rs`, `lyrics.rs`, `harmony.rs`, `feel.rs`) | 2,272 | `fm_model::ScoreEvents`, 960 ticks a quarter: parts (name, program, percussion); notes (part, staff, voice, bar, onset, length with ties merged, sounding MIDI pitch with the part's transposition, cents, chord, grace kind, five articulations, slurred, fermata, arpeggio, the note's `id`, its syllables by verse, tuplet, small, breath after); dynamics as velocities and hairpin starts and stops; tempos (with implied, returning, shown) and tempo words; pedal down and up; swing | `fm-render` (11 places), `fermata-renderer` (the worker), both apps, `fm-ui-egui`, `fm-engrave`'s line preview, the CLI (about 33 calls) |
| Bytes to text: `encoding::text`, `decode`, `unzip_mxl` | 190 | UTF-16, BOMs, `.mxl` | everywhere a file is opened |
| Text-to-text for the engraver: `repair`, `clefs`, `closed`, `cues`, `fold`, `strip`, `chords`, `chord_guess`, `ties`, `voices`, `source` (`mend_source`), `extract`, `voice_cut` (`only_voice`), `unroll` | 11,300 | MusicXML in, MusicXML out | `fm-engrave`, the CLI, `fm-ui-egui` |

Repeats and jumps are not in the events: notes are in written order, `fm_model::Score::
playback_order()` gives the bars as played, and `fm_perform::perform(&score, &events, &style)`
puts the two together. Ornaments are not played (a warning), and neither tremolos nor ottavas
are looked at. Fermatas, grace notes and swing are performed by `fm-perform`, not by the reader.

**What moves, and how.**

1. **The two readers become views of the model.** `fm-musicxml` keeps its names and signatures
   (`read_events`, `parse_events`, `parse_str`, `read_bytes`, `read_credits`, `Error`), so no
   caller changes, and their bodies become `events_of(&fm_score::musicxml::read(text)?)` and
   `structure_of(..)`. The two functions that turn a model `Score` into `ScoreEvents` and into
   `fm_model::Score` live in Fermata (the types are Fermata's). What they need that is a fact
   about the music (the sounding pitch, a tie chain's whole length, the playing order) is
   `fm_score::sound`, in copyist, so the tables of section 7 and the player agree by
   construction. About 2,750 lines of reader leave Fermata.
2. **Bytes to text** moves with the reader (`fm_score::musicxml::text`, the `.mxl` part behind a
   feature `mxl` so the model alone needs no `zip`). `fm-musicxml::encoding` forwards to it.
3. **The text-to-text transforms stay in Fermata** for now, as what is left of `fm-musicxml`:
   they prepare text for the engraver and read no score. They are not a second reader of the
   music, but each parses XML for itself, so "goes away entirely" is reached only as they
   become model operations (`extract_line`, `only_voice`, `unroll`, `repair_ties` and
   `mend_source` would be shorter as such), one at a time when one next needs work. No date.
   One seam is needed at once: `only_voice` uses the event reader's `Sources` (which bytes a
   note came from). The model's reader gives each event's byte range on request, beside each
   measure's.

**What the model must add to cover the player.** Most is already in the design; the list is
what the events view reads, so each is a field with `.fmn` syntax or a typed given hint, and
anything else is a gap by the same rule as everywhere (no sealed XML):

| The player's fact | In the model |
| --- | --- |
| Sounding pitch | derived: written pitch, the part's `transpose`, the ottava in force (`fm_score::sound`) |
| Cents (quarter tones) | `Note.alter` becomes a fraction of a semitone. `.fmn` has no quarter-tone accidental yet: a gap to close |
| A note's length with its ties merged | derived from the tie spans |
| Program, percussion, a drum's MIDI note | `Part.sound` (there). Several instruments in one part and `<instrument>` on a note: a given hint in M7's soft table |
| Repeats with their times, endings, jumps, the playing order | `BarFrame`, `Score::playback_order()` (there). A repeat's `times`: `.fmn` says it already or it is a gap |
| A bar's measured length, pickup | derived from the measure; `BarKind` |
| Tempo: beats a minute, implied by words, "a tempo", shown or sound only | `DirKind::Tempo` with the number; `<sound tempo>` with nothing printed is a given hint on its place. The words-to-tempo table stays Fermata's |
| Dynamics as velocity; `<sound dynamics>` | `DirKind::Dynamic`; the velocity table stays Fermata's (`velocity_for_mark`); `<sound dynamics>` is a given hint (already listed) |
| Hairpins, pedal down and up | spans (there) |
| Swing | from the words (there) or from `<sound><swing>`: a given hint; the rule (`feel.rs`) stays Fermata's |
| Articulations, slurred, fermata, arpeggio, breath, grace kind, tuplet, small, the note's `id`, syllables by verse | `Marks`, spans, `Grace`, `Size`, `Given.id`, `Syllable` (there). "Small" also means a parenthesised head today: a gap in the table of section 1 |
| Chord symbols as root, kind, bass; rehearsal marks; keys | `DirKind::Harmony`, `Rehearsal`, `Change` (there); the chord parser (`harmony.rs`) stays Fermata's view of the symbol's text |
| Title, composer, lyricist | `Header` |

Two things the player needs that editing does not:

- **A bar closed to editing is still played.** `closed` stops operations, never the views. The
  reader takes every measure's notes, lengths and marks as far as it knows them, and the
  events view reads closed measures like any other. This is stronger than "read as far as it
  is known" for analysis: for the player it is the gate below.
- **Mending is a view's choice.** The old reader mends as it reads (ties across voices, a
  wedge with no stop). The model's reader is faithful (section 4); the events view applies the
  same mending to what it hears, and the model is not changed by it.

**How it is proved that the player hears the same.** Before the old reader is deleted, both
run side by side in Fermata's tests (the old one kept as a `legacy` module):

- `events_of(read(x)) == legacy::read_events(x)` and `structure_of(read(x)) ==
  legacy::parse_str(x)`, field for field, for every file of Fermata's fixtures (126 files in
  `fixtures/`), the 1,458 catalogue scores, the real set, and corpora A and B (the compiler's
  own output). Warnings are compared as a set of kinds, not as words.
- Every difference is one of two things: the model's reader is wrong (it is fixed), or the old
  reader was (it is listed with its file and bar, the user agrees, and the expected events
  change with it). No third kind is accepted.
- Fermata's own tests that hear a score (`fixtures/golden`, `fm-perform`'s and `fm-render`'s,
  the CLI's `transcribed.rs` and `ties.rs`) pass unchanged.
- Only then are `notes.rs`, `lyrics.rs` and the reading half of `lib.rs` deleted.

**Layers and wasm in `cargo xtask ci`.**

- Root `Cargo.toml`: `fm-score = { git = …copyist, rev = … }` beside `fm-transcribe` and
  `fm-vector`, one `rev` for all three.
- `LAYERS`: `("fm-score", &[])`; `("fm-musicxml", &["fm-model", "fm-score"])`;
  `("fm-transcribe", &["fm-score"])`. `layers()` checks every dependency whose name starts
  with `fm-`, so the entry is needed. `fm-model` stays free of it: the events and structure
  types remain Fermata's. Everything above `fm-musicxml` (`fm-engrave`, `fm-diction`,
  `fm-render`, `fm-engine`) then has a private, pinned crate beneath it; that is the price of
  one reader, and it was the open question.
- `WASM_CRATES` gains `fm-score`. It must build for `wasm32-unknown-unknown` alone and inside
  the worker (`fermata-renderer` calls `read_events`): no threads, no files, `roxmltree` only,
  `zip` only behind `mxl` (the list's own comment records that `zip`'s `flate2` backend once
  failed to build in a worker).
- **Size.** The worker and the worklet gain the model and its reader and lose the old reader
  (2,750 lines); the page already carries both sides. `fm-score`'s parser, printer, writer and
  operations must not be pulled into the worker: the adapter depends on `fm-score` with only
  the `read` feature, and the views use nothing else. My estimate is within 100 KB raw either
  way for the worker; it is not measured, and the deploy's size table (`deploy.yml:181-195`,
  not a gate) will say at the pin bump that makes the switch.

`readback` stays as it is in copyist: a second reader that shares no code with the writer is
what a test of the writer wants. It is a test tool, not a reader of the system.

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
| K | **The kept-back sets' readings** (held, fresh, fresh2, real): the same as B, by the same reader, never opened and never scored for a step | 786 PDFs | `measure.py read`. Compared by hash only. |
| C | **The catalogue by way of `.fmn`.** Each catalogue score with no closed bar read into the model and printed as `.fmn`, then compiled | 1,129 of the 1,458 scores today | Cannot exist before the reader and the printer do (steps beyond the refactor). From then on it is frozen and joins A and B for every later change. |

The kept-back sets are compiled and read for the byte check and may be measured (decided), and
nothing is tuned on them. If one differs after a step, the difference is first reproduced in A
or B; nobody opens a kept-back file to find it.

The check is one command, `python tools/same/same.py GOLDEN_DIR`, which answers `SAME` or
`DIFFERENT`: it runs the tests with the `keep` hook, reads every set's PDFs again with the
reader as built, compiles every frozen text, compares all of it with the frozen hashes, and
scores the working set. A step is done when it prints `SAME` (the working set at 99.80% of the
bars given as read right, 103 wrong) and `cargo test` is green.

### The steps

| # | Step | What moves | Proved on | Days |
| --- | --- | --- | --- | --- |
| 0 | **Freeze.** The `keep` hook, the `same` check, corpora B and K made anew, hashes stored outside the repo | nothing | | 1 |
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
   neither, which is a **gap**: the measure is closed to editing, with the element's name as
   the reason (section 1, "Gaps"). Nothing is skipped silently and nothing unknown is kept in
   the model. A closed measure is still read as far as it is known.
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

### The check that makes writing a measure anew safe

Before a measure is first written anew, it is written anew **unedited** and the facts of that
writing are compared with the facts of its bytes. If they differ, the reader has misread
something it thought it knew: the measure is closed (`Why::Misread`), reported, and the edit
refused with the reason. So a misreading costs one bar's editing and never the music. The app pays this once
per measure edited. The test bed pays it for every measure of the catalogue, which is how the
reader is developed.

### What it handles first

| Round | Reads | By |
| --- | --- | --- |
| 1 | **The compiler's own MusicXML**, whole: everything `write`, `write_note` and `write_dir` emit. No gap, nothing given. | the inverse of the writer, element by element |
| 2 | **MuseScore's, by the scan's "expressible" table from the top**: notes and rests, lyrics with verses and extenders, slurs (also voice to voice), two to four voices a staff, dynamics, whole-bar rests, hairpins, articulations, words, tuplets (nested too), hidden rests and `<forward>`, pedal with discontinue and resume, cross-staff notes, clefs in a bar, arpeggios, time and key, tempo, grace notes plain, slashed and after, fermatas (on whole-bar rests too), barlines, tremolos, breath marks, bars longer or shorter than their time, ottavas, a part's own time, headless and cue notes, pickups, repeats and endings, ornaments, trill lines, bracketed accidentals, fingering, jumps, rehearsal marks, figured bass, chord symbols | the table's 70 rows are the checklist; each row is a test |
| 2 | **The scan's "soft" table as given hints**: `<sound dynamics>`, a dynamic or hairpin above the staff, a hidden tuplet number, `<instrument>` on a note, a breath mark's shape, `stem none`, a direction's offset, a rest's height, a repeat's `times`, hidden time, key and clef signatures, a pedal drawn as a line | 23 rows |
| 2 | **The scan's 23 gap categories, each recognised and named**, its measure closed. As each gap is closed in `.fmn` and the model, its row moves to the first list | 23 rows; 800 bars of 80,757 |
| 3 | **Dorico, Finale, Soundslice, capella** (the 17-file real set and Fermata's fixtures): chord diagrams and chord kinds outside the table as gaps, the quirks below | the real set's 7 categories |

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
known" in that note): if the bar then does not fill its own time, the check above closes it.

### Exporter quirks

| Exporter | What it writes | The reader |
| --- | --- | --- |
| MuseScore | slur numbers reused across voices | pairs in file order |
| MuseScore | `<staves>` restated at a section's start | not a change |
| MuseScore | stretched rests under a local time | the rule above |
| MuseScore | a headless, stemless note for a tie into a second ending | `-head:none`, as said |
| MuseScore | a hidden tuplet with mis-sized lengths | a share of the value; if the bar does not fill, closed |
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
| R4 | `facts(compile(print(read(x)))) == facts(x)` for every bar that is not closed | the catalogue. The scan's own caveat asked for this ("a full round trip of every clean bar through a real converter would be the stronger test"). |
| R5 | One note changed: every other measure is the same bytes, but a neighbour the edit reached | one edit per score of corpus B and of the catalogue |

Targets for the catalogue at the end of round 2: no open bar fails R3 or R4; bars closed for a
gap are the scan's 800 (about 1%), each with its category's name, and `score.gaps()` over the
catalogue reproduces the scan's table; bars closed as misread or unreadable under 0.1%. From
there the closed share only falls, a gap at a time.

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
    pub fn loses(&self) -> Vec<Lost>;               // given hints the draft would drop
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
onset, pitches and length in the same voice is the same event and keeps its id and its hints.
Only an exact match keeps them. What is not matched is new, and what was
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
`pdf-review-kept.md` has it. Barlines, breaks and jump signs are the frame's and are written
back in their places. The margins and distances in a `<print>` are layout and are dropped with
the positions.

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
- An operation whose far end would be in a closed measure is refused, in words, with the
  measure's reason. A span that merely passes over such a measure is unaffected.

## 6. `.fmn` as a view

### The printer

`fmn::print(score)` and `fmn::print_bar(score, bar)`. One normal form: lengths said once and
carried, `~` where a tie lands on its voice's next note and `~~` where it lands later, a slur
named only where the plain rule would pair it otherwise, pitches as written.

| Law | Holds? |
| --- | --- |
| `parse(print(m)) == m` on the said layer | **Yes**, and it is the printer's test: over corpora A and B, and over the catalogue for bars that are not closed (R4 is the same law seen from the MusicXML side). |
| `compile(print(parse(t))) == compile(t)`, the same bytes | Yes: corpora A and B. This is how the printer is proved before any reader exists. |
| `print(parse(t)) == t` | No. The text comes back in the normal form, its comments gone. |
| Ids | Equal up to renaming. Ids are given in reading order and are not kept between sessions; what Fermata stores for a half-edited bar stays the bar and its text. |
| Given hints | Not printed by default, so not kept. `print` with `given: true` prints those `.fmn` can say (`[ ]`). A stem has no `.fmn` word. |
| Source bytes | Not in the text. A score parsed from `.fmn` is written anew whole. |
| The header's bytes, `<print>`, page layout | Not in the text. `.fmn`'s header carries its own twelve lines. |

### What `.fmn` cannot say yet

Nothing stands in for it. There is no `\xml:"…"` and no reference to a fragment: `.fmn` says
music or it says nothing.

- `print_bar` of a closed bar is refused with the bar's reason; the editor shows the locked
  screen `pdf-review-kept.md` already has.
- `print` of a score with a closed bar is refused, naming the first. So an imported score has a
  complete `.fmn` form exactly when it has no gap: 1,129 of the catalogue's 1,458 today, and
  more with each gap closed.
- Closing a gap is one change in three places: the `.fmn` syntax and its parser, the model's
  field, and the reader's and writer's handling of the element, with the gap's catalogue bars
  as the test (they open, and R3 and R4 hold for them).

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

**Slices** (wide): one row per onset at which any voice starts something, one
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

A third, free: `score.gaps()` lists every closed measure with its `what`. Run over the
catalogue it is the scan's gap table, kept current, and each row is a work item in `.fmn` and
the model.

`**kern` and Humdrum output are not built (decided). The slices table is the corpus output.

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
| M0 | Freeze: the `keep` hook, `same`, corpora B and K anew | | 1 |
| M1 | The model extracted: steps 1 to 3 of section 3 | A, B | 3.5 |
| M2 | Parser to model: step 4 | A, B | 3 |
| M3 | Model to writer, a measure at a time: steps 5 and 6 | A, B, the measure | 1.5 |
| M4 | The `.fmn` printer, a score and a bar | `compile(print(parse(t))) == compile(t)` on A, B | 2 |
| M5 | The MusicXML reader, round 1: the compiler's own | R1, R2 on A, B | 3.5 |
| M6 | Operations, drafts, `Carry` followed forward, the splice, `ReplaceVoices` with reconciling, fill in words, words | R5; the splice's tests from `pdf-review-kept.md` | 4 |
| M7 | The reader, rounds 2 and 3: MuseScore and the others, given hints, gaps named and their bars closed, the stretched rests, the check | R3, R4 on the catalogue; `gaps()` equal to the scan's table; corpus C frozen | 5 |
| M8 | The two tables and the binary | the notes table against `barfacts.py` | 1.5 |
| MR | **One reader.** Fermata's player and structure reader as views of the model; `fm-musicxml` an adapter over `fm-score`. Starts after M5 (on the compiler's own output), complete after M7 | the same events and structure as the old reader over Fermata's fixtures, the catalogue, the real set, A and B; Fermata's own tests | 8 |

M6 is half a day less and M7 a day less than first written: with no sealed layer there are no
slots in the writer, no sealed syntax in `.fmn`, and nothing sealed to reconcile or to report as
lost. (M9, `**kern`, is dropped.)

MR in parts:

| | Part | After | Days |
| --- | --- | --- | ---: |
| MR1 | `fm_score::sound` (sounding pitch, ties merged, playing order) and the two views in Fermata, on the compiler's own MusicXML; the side-by-side test with the `legacy` module, over corpora A and B | M5 | 2 |
| MR2 | What the player needs beyond M7's lists: quarter-tone `alter`, tempo's implied, returning and unprinted forms, swing from `<sound>`, a repeat's times, several instruments in a part; each a field with syntax, a given hint, or a named gap | M7 | 1.5 |
| MR3 | The side-by-side test over Fermata's fixtures, the catalogue and the real set; every difference fixed or listed and agreed | M7 | 3 |
| MR4 | Bytes to text moved; `only_voice`'s seam; `LAYERS`, `WASM_CRATES`, the worker's build and the size read off the deploy table; the old reader deleted | MR3 | 1.5 |

MR3 is the uncertain one, as M7 is: no file has been through both readers yet.

### Side by side

| What is delivered | Current plan (`pdf-review-kept.md`) | Days | With the model | Days |
| --- | --- | ---: | --- | ---: |
| Fermata 1, kept | as written | 1.5 | **the same, start now** | 1.5 |
| Fermata 3, reopened | as written | 2.5 | **the same, start now** (one seam, below) | 2.5 |
| Fermata 4, the same PDF again | as written | 1 | **the same, start now** | 1 |
| A bar out of a compiler-written score and back (phase 2, copyist) | `bar_text`, `put_bars`, `check_bars`, `settle_words`, `bar_alone`; a scratch score compiled twice | 6 to 6.5 | M0 to M6 less the word operations | 18 |
| The same, Fermata's side (phase 2) | `InApp` on the score | 1.5 | `InApp` holds a `Score`; answers are drafts | 1.5 |
| Fix bar N (phase 5) | | 1 | the same | 1 |
| Either side (phase 6) | several bars' texts per edit; `settle_words` | 3 | neighbours from the model; a tie across is one operation | 2 |
| The word (phase 7) | `\"`, `bar_words`, `set_word` (1.5); Fermata (2.5) | 4 | `SetSyllable`, `SetWords`, `words()` (0.5, in M6); `\"` is still wanted but no longer on this path; Fermata (2) | 2.5 |
| **Everything asked for now (1 to 7)** | | **20.5** | | **30** |
| The word from the score's popup (phase 9) | a `<text>` changed in place, by its own code | 1 | the same operation | 0.5 |
| Any score editable (phase 10), copyist | first run (1), converter widened (5 to 7), spans across a locked bar (2) | 8 to 10 | M7 | 5 |
| The same, Fermata's side | | 2.5 | the same | 2.5 |
| **Through any score** | | **32 to 34** | | **38** |
| The bars still locked (0.99%, 23 categories) | each an `.fmn` work item before its bars open: 14 small, 6 medium, 3 unnamed in the scan; at half a day and a day and a half, **15 to 18 days** | (15 to 18) | the same: closed until its gap is implemented in `.fmn` and the model, in the scan's greedy order | (15 to 18) |
| An imported file's stems, beams and ids in an edited bar | lost (its question 6) | | kept | 0 |
| A table for corpus analysis | none | | M8 | 1.5 |
| One MusicXML reader for the player and the editor | two readers (three with the converter's) | | MR | 8 |
| Corrections carried to a new reading (phase 8) | | 2.5 | the same | 2.5 |

What the extra ten days before the first edit buy: no scratch score and no second compile;
spans and words across bar lines as ordinary data; hints kept; the printer, so `.fmn` is a view;
the reader's second half at 5 days, not 8 to 10; and nine of those days are a refactor with a
yes-or-no check after each step, where the current plan's six are new code whose proof is tests
still to write. It does not open the bars with a gap: those cost the same in either plan.

What it costs: the first thing a user sees from editing comes about ten working days later.
Nothing that works today stops working meanwhile: the review before Done runs on the `.fmn` the
app holds, as now.

### What in `pdf-review-kept.md` changes

| Section | Change |
| --- | --- |
| "Decided" | Stands. The MusicXML is still the master; `.fmn` is still not kept. Add: the model is what an edit is made on. |
| "A bar out of the MusicXML, and back": the five functions | Replaced by `musicxml::read`, `Score::edit`, `Op`, `fmn::print_bar`, `musicxml::write`. `bar_alone` is `write` of one bar in its `Carry`. `Locked` remains, as a measure's `closed` with its reason. |
| "How it is done", steps 1 to 3 | Replaced by section 5 here: read once, operate, write the touched measures. Step 4 (nothing changed, nothing written) holds by the `stamp`. |
| "The splice's rules" | Stand as the writer's rules for a touched measure, but three: `<divisions>` is restated at the measure's own end; note ids and hints are kept on unchanged notes; "a span's end in a locked bar: refused" stands, for a closed measure. |
| "What it must round-trip" | R1 to R5 here. "Anything on neither list locks the bar" stands: it is a gap, and the bar is closed with the gap's name. |
| "Flag to edit", item 5 (a locked bar) | Stands. The reason shown is the gap's name. A draft that would drop a given hint says so before "Use this bar". |
| "The bars either side" | The surface stands. `ReviewAction::Write` and `Check` carry a draft, not a list of bars and texts; "Also changes bar 64" is `reaches()`. |
| "Quick word fix": `bar_words`, `set_word`, `Word { line, token }` | Replaced by `words(bar)` (each with its event's id) and `SetSyllable`, `SetWords`. While the editor is on text, `print_bar` gives the line and token for each. `\"` is still added to `.fmn`, as its own work item. |
| "How it goes in", the popup (phase 9) | The same operation. No separate code that edits `<text>` in place. |
| "Scores not read from a PDF" | "The converter, widened" is M7. "One thing a locked bar costs its neighbours" and its 2 days go (spans are linked through a closed measure). "A bar `.fmn` cannot say" stands: closed, with its reason, until the gap is implemented. |
| "Module changes": copyist's row | `fm-score`, as section 2. `pdf_answer.rs`'s `apply` and `bar_score` become a draft and a one-bar write. |
| "Tests": the converter's | Stand, restated on operations. `a_locked_bar_says_why_and_offers_only_close` stays. |
| "Phases" | 2 is M0 to M6. 9 folds into 7. 10's copyist part is M7. |
| Question 6 | Answered: kept, except positions. |
| "What is kept, and where", "Lifecycle", "A newer reader", "Pieces imported before", "Failure cases" (all but the locked rows) | Unchanged. |

### What can start now

- **Phase 1 (kept)** and **phase 4 (the same PDF again)** touch the package, the store and
  intake. Nothing in them knows how a bar is edited.
- **Phase 3 (reopened)** can start. After a reload the app no longer holds the working `.fmn`,
  so an answer given then has nothing to be applied to until a score can be edited (M6).
  Decided: **no bridge.** Until M6 a reopened review shows its questions and takes no answers.
  There are no users yet to miss it. Restoring the card, Done closing it, the worker's `hold`,
  the menu entries and half-edited bars do not wait.
- **M0** can start the same day; it changes no behaviour.

## 9. Risks

| Risk | What limits it |
| --- | --- |
| Step 4 changes which refusal comes first, and the reader's measure moves | The pass keeps its order. Corpus B's `out/*.fmn` shows any such change at once. |
| `fm-vector` depends on refusals' words | The words are frozen by corpora A and B. `Refusal`'s kinds let it stop depending on them, a site at a time. |
| A closing `<attributes><divisions>` is misread by Verovio or MuseScore | Tried in M0 on five of the working set's compiled files, the fourth measure of each part put in three times the divisions and closed with the old value. **Verovio 6.2.0** (Fermata's engraver): the MIDI and the timemap are the same bytes as the original's for all five. Its MEI marks that measure `metcon="false"`, and in one file a `<forward>` that was the measure's last thing lost its spaces once the closing `<attributes>` stood after it: put the closing `<attributes>` before a trailing `<forward>`, and look at one such measure engraved before M6 relies on it. **MuseScore: not tried**, none is installed on this machine now. The fallback stands: one inserted line at the next measure's start, the rest of it its bytes. |
| The reader thinks it knows an element and misreads it | The check before a measure is first written anew, and R3 over 80,757 bars. A misreading closes a bar; it does not change music. |
| Reconciling a text edit pins a hint to the wrong note | Only an exact match (voice, onset, pitches, length) keeps them. Otherwise the draft reports a loss. |
| A measure written anew breaks the schema's order | `tools/validate/xsdcheck.py` on every measure written anew in the test bed. |
| The player hears something else after MR | The side-by-side test over every fixture and the catalogue before the old reader is deleted; a closed bar is still read for the views. |
| A private, pinned crate under Fermata's lower layers | Accepted with one reader. `fm-model` stays free of it; one `rev` pins all three copyist crates. |
| The model grows past `.fmn` | The rule of section 1: a field enters with its syntax. |
| Ten days more before the first edit | Phases 1, 3 and 4 fill them on Fermata's side. Each of M0 to M3 ends in a check that says yes or no. |
| Two readers of the system until MR is done (and `readback`, a test tool) | The old one is the witness for the new, then deleted. |
| The estimates | M7 is the least certain: no file of another program has been through anything yet (as the current plan also says of its phase 10). |

## Decisions

The six questions this design asked, as the user answered them on 2026-12-01.

1. **The order: the model first.** Nothing is built for the bar converter.
2. **Phase 3's seam: no bridge.** A reopened review takes no answers until M6. There are no
   users yet.
3. **No sealed XML.** No `\xml:"…"` in `.fmn` and no sealed layer in the model. Whatever the
   model or `.fmn` cannot say is a gap to implement in both, never something carried opaquely;
   the gap scan's table is the to-do list. Until a gap is closed the reader marks its bar as not
   editable, with a reason naming the gap. The given hints stay: they are drawing choices for
   things the model does say.
4. **No `**kern` and no Humdrum.** The slices table (M8) stays.
5. **One MusicXML reader, in copyist.** Fermata's player reads through the model; `fm-musicxml`
   becomes an adapter over `fm-score` or goes (section 2, phase MR). What Fermata's reader
   handles and the model cannot is a gap, by the rule of 3. Nothing in Fermata changes before
   the reader exists.
6. **The kept-back sets may be compiled and read for the byte check and for measurement.**
   Nothing is tuned on them, and a difference they show is reproduced on the working set before
   anyone looks at it.

## Built so far: M0 to M7, MR and stage 2

Branch `score-model`, 2026-12-01. Every step ended with `python tools/same/same.py GOLDEN`
saying `SAME` and the tests green.

| | What is there |
| --- | --- |
| M0 | `tools/same/same.py`: the check. The feature `keep` of `fm-transcribe` records every text given to `compile` and every question put to a `Checker`, by the text's hash, with the hash of what came of it (the old `FMN_KEEP` names files by a counter shared between the tests' threads, so its names change from run to run). Frozen at 62756bc, outside the repo: 296 records from the tests (corpus A), 1,362 texts compiled, 1,084 PDFs read in five sets (B, the working set, and K, the four kept-back). The working set's measure: 99.80% of the bars given as read right, 103 wrong of 50,673; 50,570 of 51,160 staves' bars right. The whole check takes under three minutes. |
| M1 | `lib.rs` split by moving; what is worked out for a note (`Derived`) apart from what is said of it; the crate `fm-score` with the types public. |
| M2 | `Score::spans`: every slur, tie, hairpin, line of dashes, trill line, glissando and ottava line is one object with two ends, made as each bar is placed; numbers are the spans'. Syllables are on their notes; begin, middle and end are worked out. `PlaceState` is the `Carry` and the placing's own book-keeping. |
| M3 | The parser and the placing (`fm_score::fmn`), the derivations (`fm_score::derive`) and the writer (`fm_score::musicxml`, with `write_measure`) are in `fm-score`. `fm-transcribe` is `compile` over `fmn::parse` and `musicxml::write`, the `Checker`, `replace_bars` and the `keep` hook. `fm-vector` is not touched. |
| The shape | `Score.bars` are `BarFrame`s; each part has its `measures`, a measure its voices by (staff, voice). A note is named by its `EventId` (its slot in the score's arena of notes, never reused), a mark by its `MarkId`: both survive an insert. The words' tokens are the parser's (`fmn::Words`), the text's line numbers a side table (`Score.text`). Placing no longer changes what the text said: a note under an ottava keeps its written pitch, `\loco` stays `\loco`, a line of dashes' number and side and a staff's implied rest are derived (`Derived`, `derived_marks`, `Measure.implied`), a grace note's tie that lands nowhere stays said. `said::dump` is the said layer as one text. Deriving is a pass of its own (`derive_bar`, `derive_all`, `derive_from`) from what a bar inherits, the `Carry`, stored after every bar. Refusals are `Refusal`: a kind, a bar, a voice, a line, a note, and the sentence as it always was; `anyhow` is out of `fm-score`. |
| M4 | `fmn::print`, `print_bar`, `print_staff`: one normal form, slurs from the spans (named only where the plain rule would pair them otherwise), words from the syllables. `print_check`: every frozen text that compiles (1,249) printed compiles to the same bytes, says the same (`said::dump`), and prints the same again. |
| M5, round 1 | `musicxml::source` (a file cut into header, parts and measures, each measure's piece one `write_measure` output), `musicxml::xml` (every element the writer emits as typed data; anything not taken is refused with its path), `musicxml::read` (the model, spans linked from the file, then derived; where the file shows an accidental or a beam the rule would not, it was said: `!`, `?`, `[ ]`), `musicxml::splice` (`write`: an untouched measure is its bytes; `write_anew`; `check_measure`). `read_check`: R1, R2 measure by measure and `check_measure` on all 1,249, and every read score is sayable: printed as `.fmn` and compiled it is the same file. |
| M6 | `ops`: `Score::edit()` gives a draft (`apply`, `fill`, `reaches`, `loses`, `commit`); the 26 operations of section 5, by id; `ReplaceVoices` parses a staff's lines of a bar in its context and reconciles (an exact match keeps its id and its spans). `commit` checks the fill (in words: `fill::VoiceFill`), derives from the changed bars as far as the `Carry` changes, numbers new spans without renumbering the file's, and marks for writing anew exactly the measures whose text differs; one that is its file's bytes again is un-marked. A measure whose lengths need finer divisions than its file opens stating its own and closes stating the file's again, before a trailing `<forward>`; the reader keeps a running value. `edit_check`: on every frozen text, edits made and undone (a step, a tie across a bar line, a syllable, `ReplaceVoices` of a bar as printed, one that needs finer divisions): only the listed measures differ, the file reads back to the draft, the undo gives the original bytes. |
| M7 | `read` takes any partwise file: the strict reader first (now over the lenient XML layer, `read::whole`, one XML layer for both), then `musicxml::foreign` over `xml::read_lenient`. What `.fmn` and the model cannot say closes its measure (`Closed{why: Gap \| Misread \| Unreadable}`) with a reason naming the gap; nothing is sealed as XML. The given layer (`Given`, `MeasureGiven`, `SpanGiven`) holds what is only drawn otherwise. About thirty pieces of `.fmn` syntax were added, each new syntax only (every frozen text compiles to the same bytes) and in `docs/transcribing.md`: lone and open span ends (`~:open`, `~:end`, `\<:open`, `\>:open`, `\!:alone`, `(>`), unisons (`~=`), stated tempos and their forms (`4..=132!`, `(4=72)!`, `4=/4.!`, `4=_!`), `\dyn:"..."`, `\sym:`/`-sym:`, `\chordtext:`, text escapes, `key none` and modes, `R/1*1/4`, barline styles and fermatas, ornament accidentals, `-cue:*`, `-head:paren`, per-pitch drawing in chords, `-nonarp`, `-acc:none`, `~g`, `ser,_` extenders, `KEY:+` metadata lines. Catalogue (1,458 files, `tools/same/facts_check.py`): all read, none refused; 80,757 bars, closed for a gap 238 (0.29%; 3,360 or 4.16% after round 2), misread 2, unreadable 4; R1 0 failing, R3 0 differing, R4 982 differing all only where a hint draws otherwise. |
| MR | `fm_score::sound` (sounding pitch, tie chains, playing order with the repeats and endings as the file asks, swing), `Source::note_trace` (each note's byte range), `program_stated`, `file_part_id`; `fm-score` built for `wasm32-unknown-unknown`. In Fermata (`score-reader`): `fm-musicxml/src/view.rs` builds Fermata's views from the model, `side_by_side.rs` compares them with the legacy reader, naming each of the legacy reader's faults it explains. Every public name now goes through the model (`parse_events`, `read_events`, `read_credits`, `only_voice`, `closed_choir`, `parse_str`, `read_bytes`, `read_path`); the legacy reader is private, kept only for the side by side. |

The whole check now also runs the laws: `xml_check`, `derive_check`, `print_check`, `read_check`,
`edit_check` (beside `same.py`, each over the same frozen texts; a kept-back set is reported by
counts and file names only).

Stage 2 (2026-12-02 and 03, on `main`). Not every merge was green on its own: `fmn/consistent`
failed one test until `fmn/tidy` fixed it, and `fmn/tidy` and `fix/slur-stops` left one `edit_check`
failure (a bar of lone glissando and trill ends replaced by itself) until `fix/replace-lone`. The
stage ends with the whole check identical to the frozen one: `SAME`, working set 99.80% right
(103 wrong of 50,673).

- **Laws.** `same.py` now also runs `foreign_check`, a catalogue `facts_check` against
  `tools/same/baseline.tsv` (the closed counts may not rise above it; R1 0, R3 0), `read_fuzz` and
  `ops_fuzz` (short fixed-seed runs). R4 is judged per open bar, with the scores that have closed
  measures included.
- **Crash safety.** No input panics the reading: bounds sit in the lenient layer and in the
  foreign reader (nesting depth 256, a `.mxl` of 256 MB, a measure of 1,024 items or 256 KB, 256
  parts, lengths to 4,096 quarters and 1/2^24). `read_fuzz`: 330,000 mutated inputs over three
  seeds, clean. Operations refuse and never panic (`whole()` is an invariant); `ops_fuzz`: about
  372,000 attempts over 1,937 scores, clean. `Q` arithmetic is checked. `read_reporting` returns a
  `ReadReport`: which reader read the file, so a compiler-marked file the strict reader refused
  is visible.
- **The given layer audited.** Content is said in `.fmn`; drawing and encoding choices stay
  hints; content with no syntax yet closes its bar by name. New forms, each new syntax only and in
  `docs/transcribing.md`: a barline inside a bar (`\barline:dotted`), a hidden rest that carries a
  mark (`r/2-hidden-fermata`, `R-hidden-fermata`), ending options (`hidden`, `hook`, `open`,
  `again`, `over=V,P`, a printed text), bracket lines (`--:dashed:up`), fretboard diagrams
  (`\frame:`), curly apostrophes kept (`s\’io`), blanks and any character by code point
  (`\u{20}`, also in metadata). One rule says a span's end alone for every kind of span: `:open`
  after a start whose end is not written, `:end` after an end whose start is not (`(:open`,
  `):end`, `~:end`, `-gliss:open`, `-trstart:open`, `\8va:open`, `\loco:end`, `\<:open`,
  `\!:end`, `--:open`, `\--:end`); lines of dashes take a name (`--2`, `\--2`). A closed measure
  prints as rests. The lift pass existed for one merge and is gone.
- **The closed-bar figure restated.** Catalogue 1,458 files, 80,757 bars. Closed for a gap: 238
  (0.29%) before; 959 after content hints close their bars; 977 after slur stops and uneven
  bars close by name; 952 (1.18%) after lone span ends are said. Misread 0, unreadable 3. What
  closes them, by the last count of reasons: a breath of a shape other than the comma 266 bars,
  sounds with nothing printed 176, notations not printed 142, a repeat played other times 78, a
  note's own loudness 27, a tempo mark not played 21, uneven voices 14, and the rest under ten
  each.
- **Part order.** A score's parts are in the `<part-list>`'s order. The `Source` keeps each part's
  written place, so the file is written back as written. A part id that is not listed, or listed
  twice, keeps written order; a listed part with no `<part>` is passed over.
- **`held/0008` holds** in `foreign_check`: a compiler-written part in its own time moves by
  value.

Stage 3 (2026-12-03, on `main`). Six decisions of the user's and a seventh added to them. Each
merge was checked whole on `main`; every one ended `SAME` with the working set at 99.80% right (103
wrong of 50,673) and every law holding. Two were not `SAME` before golden was touched, by design:
`s3/dyn` said `DIFFERENT` for its 8 new test texts alone until they were frozen additively, and the
apostrophe commit for the 2 texts it changes until the one re-freeze.

| merge | what | check on `main` |
| --- | --- | --- |
| `s3/validate` (3474f61) | `tools/validate/check.py` | SAME |
| `s3/doubt` (ed98376) | slur `continue`, doubts | SAME; doubted bars 228 |
| `s3/dyn` (15d2e82) | loudness said | DIFFERENT (8 new texts only), SAME after the additive freeze |
| `s3/faults` (fff7399, f5e1920) | `docs/exporter-faults.md` | SAME |
| apostrophes (d68aebc) | a bare `’` stays | DIFFERENT (2 texts only), SAME after the re-freeze |
| the real set split, this write-up | `realopen`, `realheld` | SAME |

- **Loudness is said.** MusicXML's `<sound dynamics>` was a hint left open by exception
  (`MarkGiven.sound_dynamics`, gone; `SoundGiven::Dynamics`, gone). Now each printed dynamic has
  its own loudness, from one table (`tables::LOUDNESS`: MuseScore's velocity over 90 in percent to
  two decimals, `p` 54.44, `mf` 88.89, `f` 106.67; the catalogue's commonest value where it is
  another); a file's value equal to it is derived, neither stored nor written. Another value is
  said on the dynamic (`\mf:72`, `\dyn:"più f":100`), and a loudness with nothing printed is a
  mark of its own (`\loud:72`). The value is a decimal kept as written (`Loudness`), never
  compared as a float. In a direction of several dynamics the file's one value belongs to the
  first that has a loudness of its own. `fm_score::sound::loudness_marks` and `loudness_at` answer
  the loudness in force in a part (by staff until stage 4). Catalogue: of 29,169 directions that state a loudness, 26,699
  (91.5%) are derived; the bars that need the syntax went from 19,753 (every bar with the hint) to
  2,120; none closes because a value cannot be said; the standalone form opens no catalogue bar
  (the 176 bars of "sound with nothing printed" are all tempo or swing). Finale writes another
  table, so its values are said. Three entries rest on few values (`pf` 100, `s` 106.67, `sfpp`
  42.22) and `n` 0 on none.
- **An apostrophe stays as written.** A bare `’` or `ʼ` in a lyrics line is no longer written
  straight; `\’` is still read. Golden was re-frozen once: 2 frozen texts changed, both tests'
  texts, 3 characters, each checked against the old compiler's output to differ in apostrophes
  only. The estimate before was 51 texts, every frozen text holding a `’`; the other 49 hold it
  where it already stayed (in the working set always a title), because the PDF reader writes a lyric's apostrophe straight
  itself (`fm-vector`'s `lyrics.rs`). Whether the PDF reader should keep the printed `’` is a
  separate decision: it would change readings.
- **A slur never stopped ends on its last `continue`**, and **doubts**: the section "Doubts"
  above. The reader's best reading is kept and the bar flagged, never closed. Counted (bars
  doubted): catalogue 228 of 80,757 (0.28%; MuseScore 4.5.2 63 of 75,302, MuseScore Studio 4.6.x
  165 of 5,455, almost all hairpins), the working set's truth files 23 of 15,725, the open real
  files 1 of 247 (r11, Soundslice's slur), the held real files 9 of 668 (counts only). Slur
  `continue`s are kept as a note's hint, so their measures are no longer closed as misread (open
  real files 26 to 4, held 96 to 52). The catalogue's closed bars are unchanged: gap 952, misread
  0, unreadable 3. What each exporter writes, by pattern, is in `docs/exporter-faults.md`.
  Fermata does not show doubts yet.
- **The validator agrees with the compiler** on a span's end said alone: with `--fmn`,
  `tools/validate/check.py` accepts a lone end of any kind exactly where the `.fmn` says it (per
  part, bar, kind and side), calls one the text does not say an error as before, and one the text
  says that the file lacks an error too. It now pairs brackets and trill lines as well.
- **Golden's `real` set is `realopen` and `realheld`** (`docs/quality.md`): the five open files'
  PDFs are open too; the 12 held are compiled and measured only; a set of kind `open` is named with
  its reasons by the laws and not scored. No file of either is committed.
- **Fermata** (`score-reader`): `ENGRAVING_VERSION` 34 and `fm_diction::VERSION` 13, for the parts'
  order; the view reads loudness from the model, and the side by side's `slur-never-closed` covers
  a slur ended on its last `continue`. `cargo xtask ci` on this `main`: `ci: ok`.

### Where the code differs from this design

- **Notes are in an arena, not in their voices.** `Score.notes` holds every note; a voice's line
  is `Item::Note(EventId)` and `Item::Dir(DirEv)`. The design's `Event` owned by its `Voice` with
  an `id` field is the same thing seen from the voice; the arena makes an id's note one lookup
  and let the compiler's passes stay as they were. A deleted note's slot stays, unused.
- **Keys, times, clefs and tempo are on the `BarFrame`** with their scope (the score's, a
  part's, a staff's), as `.fmn`'s bar lines say them, not `Change`s in each part's measure.
- **The `Carry` is stored per bar across all parts** (`Score.carries`), not per part's measure:
  deriving a bar is cheap, and which measures are written anew is decided by comparing what
  would be written, part by part.
- **`.fmn`'s counters stay on the notes beside the spans** (`Pitch.tie`/`held`, the slur counts,
  `gliss_start`, the trill-line flags). The spans are what is written and printed for slurs; the
  flags are read for ties, glissandos and trill lines, and they say three things no span does (a
  grace note's tie that lands nowhere, a second tie into a note, a glissando that never pairs).
  Every operation keeps the two telling the same story. Removing the counters is still owed.
- **The text's line numbers are still on the score** (`Score.text`), as the `.fmn` counterpart
  of the source layer: the writer's one refusal with a line needs them.
- **Given hints exist (M7)** and are audited (stage 2): only drawing and encoding choices stay
  hints; `loses()` for hints in an edited bar is still to check against the catalogue's R4 rows.
- **`read` no longer refuses a file whole** for what it cannot say: the strict reader runs on the
  lenient XML layer, and a file it refuses goes to `musicxml::foreign`, which closes the measures
  it cannot say. `read_reporting` says which reader read it. Parts are in the part list's order
  and written back as written.
- **Side tables on `Score` for said things built outside the parser**: `brackets`, `fretboards`,
  `lone_marks`, `lone_notes`, `dash_names`. The foreign reader and the operations fill them; the
  printer and the writer read them.
- **A note with neither duration nor type** is a gap, heard as a quarter. **Repeat times not
  stated** are played as the endings ask. **A single-staff jump on a part other than the first**
  is a gap.
- **The check before a measure is first written anew compares bytes**, not facts: right for the
  compiler's dialect, where R2 holds. M7 compares facts.
- **A measure has no `stamp`.** "Its content is again what was read" is decided by writing it
  and comparing with its bytes.
- **The reader and the splice have their own small error types** (`ReadError`, `SpliceError`,
  `xml::Unread`), not `Refusal` kinds.
- **What the file cannot say is read in its plainest form**: no `!` where the rule shows the
  accidental anyway, the staff's ottava unless two overlap, `R` implied on an empty staff, part
  ids `P1..Pn`. An edit can therefore leave a `!` said that a fresh reading would not say; both
  write the same bytes. The same holds for a beam said by hand that an edit made the rule's own
  (`edit_check` counts both by name: `forced`, `beams`).
- **Operations not built**: making a held tie (`~~`) or a tie into another voice, editing a
  grace note after its note, a mark word that brings several marks (`turnsharp`).
  `ReplaceVoices` pairs slurs inside its bar latest-open-first, not by `pair_slurs`' rule across
  voices.
- **A closing `<attributes>` was not shown to an engraver here.** No MuseScore, no Verovio and
  no schema file on this machine: the law checked is the reader's own (every length the same,
  the file's divisions in force again after the measure).
- **A glissando out of a grace note** is still flagged by one rule and paired by another.
- **The check is Python tools** over examples of `fm-transcribe` and `fm-score`.

### What is still owed after stage 3

- **Content hints that still open or close bars for want of syntax:**
  - `sound_dynamics` is said now (stage 3): a dynamic's loudness equal to its own (a table,
    MuseScore's) is derived, another is `\mf:72`, one alone `\loud:72`; `fm_score::sound`
    answers the loudness in force. Fermata's view reads the said loudness and the table.
  - Breath and caesura shapes, sounds with nothing printed (tempo, swing), notations not
    printed, repeat times, a note's own loudness, a tempo mark not played, a syllable not printed,
    quarter-tones, niente, grace timing, an ending left open.
- **Not yet said or not yet read:**
  - A chord symbol of kind `other` closes its bar (10 rows in the open real files, 18 in the kept
    ones).
  - A slur from a grace note to another voice's grace note at the same time.
  - A hairpin with its ends on two staves (7 bars).
  - A word that runs into a closed measure: the syllable after it prints as "middle" (88 R4
    rows).
  - Drum instrument ids for a drum part written out of list order.
- **Syntax decisions:**
  - The tie-spelling proposal (`~:held`, `~:respelt`, `~:grace` beside `~~`, `~=`, `~g`) is not
    implemented.
  - `\!:alone` and the other old spellings are kept; to deprecate.
  - A slur's `continue` hints stay on their notes when an edit removes the slur.
- **Decided 3 Dec (stage 4):**
  - `ʼ` (U+02BC) stays exactly as written wherever it appears, never folded.
  - The PDF reader keeps a printed `’` (and `ʼ`) in a lyric; a left quote or a grave accent
    standing for an apostrophe is still `'`. Golden's readings re-frozen for it (apostrophes
    only); the working set's measure unchanged (it compares apostrophes as one).
  - A slur stopped with `continue` (no stop) stays an ordinary slur in `.fmn`, `(` to `)`, with
    the span's hint (`SpanGiven::stop_as_continue`) and a typed doubt on its bar
    (`ReadAs::EndedOnContinue`): no new syntax.
  - The loudness table's thin entries are accepted as they are (`pf` 100, `s` 106.67, `sfpp`
    42.22, `n` 0; the evidence in `tables::LOUDNESS`'s comment).
  - A loudness is its part's, as MusicXML's `<sound>` is: `loudness_at(score, part, bar, at)`.
  - No performer-version bump beyond Fermata's unlanded 5 to 6.
  - MuseScore's hairpin stop written again after its hairpin closed is read with no doubt; a stop
    whose number matches no start is still doubted (`docs/exporter-faults.md`). Catalogue doubted
    bars 228 to 191.
- **R4 on the catalogue:** 579 files differ, 517 only where a hint draws otherwise; unprintable 0,
  refused 0.
- **Fermata shows no doubt yet**: `Score::doubts()` is there to wire. Its view takes a dynamic's
  loudness from the model (said, or the table's) where the mark gives Fermata no level, as it took
  the file's before; `sound::loudness_at` itself is not used there.
- **Delete Fermata's legacy reader** (about 5,600 lines with the side by side): it stays as the
  witness until the real set is clean.
- **The push and the repin**: `main` is ahead of the pushed 6c882c8 and is not pushed. Push, then
  in Fermata drop the local-only `[patch]` commit, pin `fm-score`, `fm-transcribe` and `fm-vector`
  to one `rev`, refresh the lock.
- **The wasm workers' name section**: stripping it takes the render worker from 6.05 MB to
  3.87 MB raw (1.58 to 1.35 MB gzipped).
- **`fm-vector`** can move its sites from refusals' words to `Refusal`'s kinds, one at a time.
- `check_measure` by facts, the engraver's view of a closing `<attributes>`, removing `.fmn`'s
  counters beside the spans: as before.
