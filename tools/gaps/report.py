"""Writes report.md from stats_*.json and gaps_*.json. python -I report.py"""
import collections, json, os, sys
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
from merge import group

S = {c: json.load(open(os.path.join(here, f"stats_{c}.json"), encoding="utf-8")) for c in ("catalogue", "real", "fixtures")}


def pct(a, b, d=2):
    return f"{100 * a / b:.{d}f}%" if b else "-"


def fine(corpus, keys):
    """(bars, scores) holding any of the ungrouped categories `keys`, and bars of spans other than ties, slurs and words."""
    scores = json.load(open(os.path.join(here, f"gaps_{corpus}.json"), encoding="utf-8"))
    bars = scs = spans = spans_or_locked = 0
    for name, nparts, rows in scores:
        hit, sp, lk = set(), set(), set()
        for pi, mi, num, feats in rows:
            if any(k in feats for k in keys):
                hit.add(mi)
            if any(k.startswith("C:") and not k.startswith(("C:slur", "C:tie", "C:word")) for k in feats):
                sp.add(mi)
            if any(k.startswith("G:") for k in feats):
                lk.add(mi)
        bars += len(hit)
        scs += bool(hit)
        spans += len(sp)
        spans_or_locked += len(sp | lk)
    return bars, scs, spans, spans_or_locked


L = []
W = L.append
cat = S["catalogue"]
nb, ns, npm = cat["bars"], cat["scores"], cat["part_measures"]
_, _, spans, spans_or_locked = fine("catalogue", [])

W("# What .fmn cannot write: a scan of our MusicXML\n")
W("Measured 2026-12-01 against copyist main 44efb75 (`crates/fm-transcribe/src/lib.rs`, `docs/transcribing.md`, "
  "`tools/measure/marks.py`), with doubtful cases settled by compiling probes. Read only; nothing committed.\n")
W("## Summary\n")
W("A **bar** is one measure across all parts (what the splice edits); a **part-measure** is one part's measure. "
  "A bar is **locked** when any part's measure in it holds something fmn cannot write with the same meaning.\n")
W("| | catalogue (main set) | real (Dorico, capella, web) | pdf-vector fixtures |")
W("|---|---:|---:|---:|")
W("| scores | " + " | ".join(str(S[c]["scores"]) for c in S) + " |")
W("| bars | " + " | ".join(str(S[c]["bars"]) for c in S) + " |")
W("| part-measures | " + " | ".join(str(S[c]["part_measures"]) for c in S) + " |")
W("| **bars locked (any gap)** | " + " | ".join(f"**{S[c]['locked_bars']} ({pct(S[c]['locked_bars'], S[c]['bars'])})**" for c in S) + " |")
W("| part-measures locked | " + " | ".join(f"{S[c]['locked_part_measures']} ({pct(S[c]['locked_part_measures'], S[c]['part_measures'])})" for c in S) + " |")
W("| **scores with no locked bar** | " + " | ".join(f"**{S[c]['clean_scores']} ({pct(S[c]['clean_scores'], S[c]['scores'], 1)})**" for c in S) + " |")
for label, key in (("scores with at most 5% of bars locked (incl. none)", ("0", "<=5%")),
                   ("scores with more than 20% locked", ("<=50%", ">50%"))):
    W(f"| {label} | " + " | ".join(str(sum(S[c]["score_locked_hist"].get(k, 0) for k in key)) for c in S) + " |")
W("| gap categories found | " + " | ".join(str(len(S[c]["gap_order"])) for c in S) + " |")
W("")
W(f"**How bad:** in the catalogue 95.5% of bars are editable as fmn stands, but the locked 4.5% are spread thin: "
  f"60% of scores have at least one locked bar. The gaps are a long tail of small things, not one big hole: no category "
  f"locks more than 0.9% of bars, and {len(cat['gap_order'])} categories were found in all. "
  f"The five fixes that pay most take the catalogue from {pct(cat['locked_bars'], nb)} to "
  f"{pct(cat['greedy'][4][1], nb)} of bars locked and from {pct(cat['clean_scores'], ns, 0)} to "
  f"{pct(cat['greedy'][4][2], ns, 0)} of scores fully editable; ten take it to {pct(cat['greedy'][9][1], nb)} and "
  f"{pct(cat['greedy'][9][2], ns, 0)}.\n")
W("**A second finding, outside the fmn language itself:** a bar compiled alone needs more carried across its "
  "barlines than ties and slurs. The compiler refuses a hairpin, a line of dashes or an ottava left open, and it "
  "decides a syllable's begin/middle/end from the hyphens it sees. In the catalogue "
  f"{spans} bars ({pct(spans, nb)}) hold one end of a hairpin, dashes line, ottava, trill line or glissando whose other end "
  f"is in another bar, and {cat['categories']['C:word carried over the barline (the bar' + chr(39) + 's first syllable is a middle or an end)']['bars']} bars (18.1%) start in the middle of a word. "
  "These are not counted as locked above (the fmn can say them; the one-bar splice must carry them, as it does ties "
  f"and slurs). If only ties and slurs were carried, {spans_or_locked} bars ({pct(spans_or_locked, nb)}) would be locked or "
  f"miscompiled by spans alone, {cat['locked_or_carry']} ({pct(cat['locked_or_carry'], nb)}) counting words too. See \"Carried across barlines\".\n")

W("## Gap categories, catalogue, by bars locked\n")
W("\"Alone\" is the bars this category locks with no other gap in them (what fixing it alone unlocks). "
  "Fix size is my estimate from the compiler's source: S a token or attribute, M a new span or a change to a rule, L a design question.\n")
FIX = {
    "local time signature": ("L", "fmn has `time P 6/8`, but writes each part's bars at their own length; MuseScore keeps one length and scales the notes. A spliced bar would not match its neighbours. Confined to a few scores (a voice in 2/4 over a piano in 6/8, and the like)"),
    "headless note": ("S", "MuseScore's hidden-head, stemless note (a tie drawn into a second ending, a held-over arpeggio). `-head:none`"),
    "cue note": ("S", "`-cue` writes `<type size=\"cue\">` only; MuseScore's small silent note is `<cue/>`. One more mark"),
    "fermata on a whole-bar rest": ("S", "a compiler slip: `R-fermata` parses and the fermata is dropped without a word. In the catalogue, the fix that frees most scores"),
    "notehead filled or hollow": ("S", "a hollow head on a short note or a filled one on a long (a held note inside an arpeggio). `-head:` has shapes only"),
    "pedal mark left open": ("S", "`<pedal type=\"discontinue\"/\"resume\">`: a pedal with no star, or taken up again. fmn has start, change, stop"),
    "trill line": ("M", "`<wavy-line>` start and stop after `-tr`: a new span"),
    "slur that overlaps": ("M", "`)` ends its voice's innermost slur, else the last opened in another voice; a slur that crosses another or leaves its voice past one is paired wrongly. Needs a way to name the slur"),
    "accidental in square brackets": ("S", "editorial accidental; fmn has `?` (parentheses) only"),
    "loose symbol": ("M", "glyphs dropped on by hand in MuseScore (pedal signs, time-signature digits, clefs, accidentals as symbols): 60 kinds. A pass-through mark would cover them"),
    "chord whose notes differ": ("M", "head, small size and staff are a whole chord's in fmn; here one note of the chord is small (an ossia note), headed otherwise, or on the other staff"),
    "non-arpeggiate bracket": ("S", "the square bracket: play together, or with one hand"),
    "note whose length": ("M", "outside local times: a hidden tuplet MuseScore mis-sizes, a tuplet exported without its ratio. The file is at fault, not fmn; the bar still cannot be rebuilt as it stands"),
    "invisible barline": ("S", "`bar-style none` (a bar split across a system)"),
    "fermata over a barline": ("S", "`barline` line has no fermata"),
    "dashed slur or tie": ("S", "an editorial or second-verse slur"),
    "tie with one end missing": ("M", "a tie into a second ending or out before a repeat; the compiler refuses a tie that lands nowhere, and has no tie-in"),
    "notehead in parentheses": ("S", "an optional note"),
    "bracket line over the staff": ("M", "a text line with a solid or dotted bracket, not dashes"),
    "metronome mark without a plain number": ("S", "`ca. 72`, an empty number, note = note"),
    "accidental on a trill or mordent": ("S", "only a turn takes one today"),
    "barline inside a bar": ("S", "a dotted line mid-bar"),
    "instrument change": ("M", "`<sound><instrument-change>`"),
    "lyric on a rest": ("S", "a syllable under a (hidden) rest or a grace note"),
    "second segno or coda": ("S", "MuseScore's varsegno and codab; fmn has one of each"),
    "dashed or dotted barline": ("S", "`barline` knows final, double, repeats"),
    "fingering other": ("S", "0, a substitution, two on a note"),
    "slide": ("S", "a straight portamento line (`<slide>`), beside `-gliss`"),
    "more than four voices": ("M", ""),
    "arpeggio with an arrow": ("S", ""),
    "chord diagram": ("M", "`<frame>` inside `<harmony>`"),
    "chord symbol of a kind": ("S", "kind `other` and kinds outside the compiler's table"),
    "hidden note": ("S", ""),
}


def fix_of(name):
    for k, v in FIX.items():
        if name.startswith(k):
            return v
    return ("", "")


def gap_table(c, limit=None):
    st = S[c]
    W("| # | gap | instances | part-measures | % part-measures | bars locked | % bars | alone | scores | % scores | fix | note | example |")
    W("|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|:-:|---|---|")
    for i, k in enumerate(st["gap_order"][:limit], 1):
        v = st["categories"][k]
        size, note = fix_of(k[2:])
        W(f"| {i} | {k[2:]} | {v['instances']} | {v['part_measures']} | {pct(v['part_measures'], st['part_measures'])} | {v['bars']} | {pct(v['bars'], st['bars'])} | {v['only']} | "
          f"{v['scores']} | {pct(v['scores'], st['scores'], 1)} | {size} | {note} | {v['examples'][0] if v['examples'] else ''} |")
    W("")


gap_table("catalogue")
W("Part-measure percentages are of " + str(npm) + " part-measures; the largest is "
  + pct(max(v["part_measures"] for k, v in cat["categories"].items() if k.startswith("G:")), npm) + ".\n")

W("## The curve: what fixing the top categories buys (catalogue)\n")
W("Fixing in order of bars locked (the table above), and in the greedy order (each step the fix that unlocks the most bars given what is already fixed). "
  "The two orders agree but for neighbouring steps.\n")
W("| categories fixed | bars still locked | % of bars | scores fully editable | % of scores | greedy: bars still locked | greedy: scores fully editable |")
W("|---:|---:|---:|---:|---:|---:|---:|")
curve = {k: (lb, cs) for k, lb, cs in cat["curve"]}
greedy = {i + 1: (lb, cs) for i, (c_, lb, cs) in enumerate(cat["greedy"])}
greedy[0] = curve[0]
for k in (0, 1, 3, 5, 10, 15, 20, len(cat["gap_order"])):
    lb, cs = curve[k]
    g = greedy.get(k)
    W(f"| {k} | {lb} | {pct(lb, nb)} | {cs} | {pct(cs, ns, 1)} | " + (f"{g[0]} ({pct(g[0], nb)}) | {g[1]} ({pct(g[1], ns, 1)})" if g else "0 | " + str(ns)) + " |")
W("")
W("Greedy order of the first ten: " + "; ".join(f"{i}. {c_[2:].split(' (')[0]}" for i, (c_, lb, cs) in enumerate(cat["greedy"][:10], 1)) + ".\n")
W("Bars and scores pull apart: the local time signatures lock the most bars but sit in "
  + str(cat["categories"]["G:local time signature (parts or staves in times of different lengths at once)"]["scores"])
  + " scores, so fixing them frees almost no whole score; "
  "the fermata on a whole-bar rest locks fewer bars but is in a quarter of all scores (the piano's last bar under the voice's held note, typically), "
  "so that one-line fix alone takes the fully editable scores from 583 to "
  + str(next(cs for c_, lb, cs in [(None, None, None)] + [tuple(x) for x in cat["greedy"]] if c_ and c_.startswith("G:fermata on a whole"))) + " in the greedy order.\n")

W("## Carried across barlines (not fmn gaps; needs of a one-bar compile)\n")
W("Counted for a bar only where one end of the span is in the bar and the other in another bar (a bar wholly under a hairpin holds no mark of it and compiles alone). "
  "Ties and slurs are the ones the splice already carries.\n")
W("| what crosses | instances | part-measures | bars | % bars | scores | % scores |")
W("|---|---:|---:|---:|---:|---:|---:|")
for k, v in sorted(((k, v) for k, v in cat["categories"].items() if k.startswith("C:")), key=lambda kv: -kv[1]["bars"]):
    W(f"| {k[2:]} | {v['instances']} | {v['part_measures']} | {v['bars']} | {pct(v['bars'], nb)} | {v['scores']} | {pct(v['scores'], ns, 1)} |")
W("")
W("- The compiler refuses an unclosed hairpin, dashes line, ottava or slur, and a tie that lands nowhere (probes `hairpin_open`, `slur_open`, `tie_dangling`), so each needs its open end said to it, as ties and slurs are.\n"
  "- An ottava matters twice: fmn's pitches under `\\8va` are the printed ones and the MusicXML's the sounding ones (the reference's \"written as they sound\" reads the other way; the compiler's test says \"printed c5 under 8va sounds c6\"). "
  "A bar wholly under an ottava that began earlier round-trips only if its notes are written at sounding pitch with no `\\8va`, which is not what the page shows.\n"
  "- A word: the compiler makes the bar's first syllable `begin` or `single` where the original has `middle` or `end`; a melisma continuing into the bar cannot open with `_` (\"`_` with no syllable before it\"), though `*` compiles to the same MusicXML.\n")

W("## Soft: details inside recompiled content that fmn does not write (judged not locking)\n")
W("Appearance and playback details that sit inside notes, directions and attributes the compiler rewrites. I did not count them as gaps: the music's meaning survives. "
  "They are lost on a recompiled bar unless the splice carries them over from the original by matching notes and marks.\n")
W("| detail | instances | bars | % bars | scores | % scores |")
W("|---|---:|---:|---:|---:|---:|")
for k, v in sorted(((k, v) for k, v in cat["categories"].items() if k.startswith("S:")), key=lambda kv: -kv[1]["bars"]):
    W(f"| {k[2:]} | {v['instances']} | {v['bars']} | {pct(v['bars'], nb)} | {v['scores']} | {pct(v['scores'], ns, 1)} |")
W("")
W("The two large ones: `<sound dynamics>` (a playing loudness MuseScore writes beside every dynamic; the compiler writes none) and the placement of dynamics and hairpins, "
  "which the compiler always writes `below` while a voice's are printed above. Both are mechanical to carry or to regenerate. Also in this class but not countable from the XML alone: "
  "stem directions, beam breaks other than by the beat or `[ ]`, courtesy accidentals (expressible with `!` and `?`, and needed in two of five bars I rebuilt by hand), "
  "words' italics (the compiler writes all words italic, tempo words bold).\n")

W("## Kept by the splice (layout)\n")
W("| what | instances | bars | % bars | scores |")
W("|---|---:|---:|---:|---:|")
for k, v in sorted(((k, v) for k, v in cat["categories"].items() if k.startswith("K:")), key=lambda kv: -kv[1]["bars"]):
    W(f"| {k[2:]} | {v['instances'] or '-'} | {v['bars']} | {pct(v['bars'], nb)} | {v['scores']} |")
W("")
W("`default-x`/`default-y`, `relative-*`, colours, fonts, `placement`, `orientation` and bezier attributes are counted together as \"position and appearance attributes\". "
  "The score header (`<defaults>`, `<credit>`, `<part-list>`, `<identification>`) is outside the measures and was not scanned.\n")

# the checklist
X = cat["categories"]


def cnt(key):
    v = X.get(key)
    return f"{v['bars']} bars, {v['scores']} scores" if v else "none found"


def fcnt(*keys):
    b, s, _, _ = fine("catalogue", list(keys))
    return f"{b} bars, {s} scores" if b else "none found"


W("## The checklist: what fmn does with each feature asked about\n")
W("Counts are the catalogue's. \"Probe\" means I compiled it (`probe/`).\n")
W("| feature | fmn | where it works | where it does not |")
W("|---|---|---|---|")
rows = [
    ("Tuplets", "yes, any ratio, nested (probe)", f"{cnt('X:tuplet')}; nested {cnt('X:nested tuplet')}", f"across a barline: {fcnt('G:tuplet across a barline')}; hidden number or bracket is soft ({cnt('S:tuplet number and bracket hidden (notations print-object=no)')})"),
    ("Cross-staff notes", "yes, per note or whole chord (`@2`)", cnt("X:cross-staff voice (notes drawn on the other staff)"), f"a chord with notes on both staves: {fcnt('G:chord with notes on two staves')} (`<c3 e4@1>` is refused, probe)"),
    ("Ottavas", "8va, 8vb, 15ma, 15mb, staff's or one voice's", cnt("X:ottava line"), "22: none found. Pitches in fmn are the printed ones (see above)"),
    ("Repeats and endings", "repeat start and end, endings with plain numbers", f"repeats {cnt('X:repeat barline')}; endings {cnt('X:ending (volta)')}", f"`times` is derived, not said ({cnt('S:repeat' + chr(39) + 's times said (the compiler derives it from the endings)')}, soft); hidden ending brackets {cnt('S:hidden ending bracket')} (soft)"),
    ("D.C., D.S., Fine, To Coda", "ten jumps, one segno, one coda, fixed wording", cnt("X:jump (D.C., D.S., Fine, To Coda, segno, coda)"), f"a second segno or coda: {cnt('G:second segno or coda (variant sign)')}"),
    ("Tremolos", "1 to 4 strokes, on a note or between two", f"single {cnt('X:tremolo on one note')}; two-note {cnt('X:tremolo between two notes')}", "unmeasured, on a grace note: none found"),
    ("Chord symbols", "partial: 26 kinds, added and altered degrees, a bass", cnt("X:chord symbol"), "kind `other`, chord diagrams: none here; 28 and 121 bars in the real set"),
    ("Pedal", "down, change, up (each mark alone)", cnt("X:pedal"), f"left open or resumed: {cnt('G:pedal mark left open or taken up again (discontinue/resume)')}; line or signs is soft"),
    ("Figured bass", "yes, with prefixes, suffixes, extenders", cnt("X:figured bass"), "extender start/stop said as continue (soft, 1 bar)"),
    ("Multiple verses", "yes, each with its language", cnt("X:two or more verses"), f"lyric on a rest or grace note: {cnt('G:lyric on a rest or a grace note')}. A syllable on a tied-into note needs `~~`, not `~` (probe)"),
    ("Grace notes", "plain, slashed, after the note; grace chords (probe)", f"plain {cnt('X:grace note')}; slashed {cnt('X:grace note, slashed')}", "grace rest, tremolo on a grace: none found"),
    ("Percussion, unpitched", "yes, under a percussion clef, with a drum map", "none in the catalogue", ""),
    ("Tablature", "yes (tab clef, tuning, string and fret)", "none in the catalogue", ""),
    ("Multi-measure rests", "not in fmn; a layout of whole-bar rests", f"{cnt('K:multi-measure rest (a layout of whole-bar rests)')} (kept by splice)", ""),
    ("Clef change inside a bar", "yes (`\\clef:bass`), also after the last note", cnt("X:clef change inside a bar"), "hidden clef is soft (5 bars)"),
    ("Key change inside a bar", "yes (`\\key:2`)", cnt("X:key change inside a bar"), "non-fifths keys: none found"),
    ("Time change inside a bar", "no (a bar's own line only)", "", "none found"),
    ("Parts in different times", "yes in fmn, but written otherwise than MuseScore writes it", "", cnt("G:local time signature (parts or staves in times of different lengths at once)")),
    ("Pickups, irregular bars", "`pickup`, `short`, `free`", f"implicit {cnt('X:pickup or other implicit bar')}; irregular and not marked {cnt('X:bar longer or shorter than its time, not marked implicit')}", "`short` and `free` do not write `implicit=\"yes\"` (a measure attribute; the splice keeps it)"),
    ("Harmonics", "natural, artificial", "none in the catalogue", ""),
    ("Fingering", "1 to 5, one a note", cnt("X:fingering"), f"0, substitutions, two on a note: {cnt('G:fingering other than one of 1 to 5')}"),
    ("Arpeggios", "the plain wavy line", cnt("X:arpeggio"), f"with an arrow: {cnt('G:arpeggio with an arrow (up/down)')}; the bracket: {cnt('G:non-arpeggiate bracket')}"),
    ("Hidden rests", "yes: `s` (a `<forward>`; inside a tuplet a hidden rest)", f"hidden rests {cnt('X:hidden rest (written as s)')}; forwards {cnt('X:time with nothing written (<forward>, written as s)')}", ""),
    ("Hidden notes", "no", "", "none in the catalogue (MuseScore writes them headless instead: next row); 1 in the real set"),
    ("Notehead shapes", "x, diamond, triangle, slash, square, cross, circle-x; a whole chord's", cnt("X:notehead shape"), f"none: {cnt('G:headless note (notehead none)')}; parentheses: {cnt('G:notehead in parentheses')}; filled/hollow: {cnt('G:notehead filled or hollow against its value')}; one note of a chord: {fcnt('G:chord with mixed noteheads')}"),
    ("Small notes", "`-cue` (size only), a whole chord's", cnt("X:small (cue-size) note"), f"silent cue notes: {cnt('G:cue note (<cue/>: small and not played)')}; one small note in a chord: {fcnt('G:chord with a small note among full-size ones')}"),
    ("Voices on a staff", "up to four; staves may differ", f"two or more {cnt('X:two or more voices on a staff')}; staves differing {cnt('X:staves with different numbers of voices')}", f"more than four: {cnt('G:more than four voices on a staff')}"),
    ("Two parts sharing a staff", "not a thing MusicXML's parts do; in these files it is voices on a staff", "", ""),
    ("Slurs", "nested, and from one voice to another", f"{cnt('X:slur')}; between voices {cnt('X:slur from one voice to another')}", f"overlapping or past another voice's: {cnt('G:slur that overlaps another or passes between voices, where fmn would pair it otherwise')}; dashed: {cnt('G:dashed slur or tie')}"),
    ("Ties", "to the next note, over other notes (`~~`), into another voice, l.v.", cnt("C:tie with one end in another bar") + " cross a barline", f"one end missing: {cnt('G:tie with one end missing (into a second ending, before a repeat, onto another spelling)')}"),
    ("Fermatas", "above, below, angled, square; on notes and rests", cnt("X:fermata"), f"on a whole-bar rest: {cnt('G:fermata on a whole-bar rest')}; over a barline: {cnt('G:fermata over a barline')}"),
    ("Ornaments", "trill, turn (with accidentals), mordents, shake, schleifer, haydn", f"trill {cnt('X:ornament: trill-mark')}; turn {cnt('X:ornament: turn')}", f"trill line: {cnt('G:trill line (wavy line)')}; accidental on a trill: {cnt('G:accidental on a trill or mordent')}"),
    ("Barlines", "final, double, repeats", f"double {cnt('X:double barline')}; final {cnt('X:final barline')}", f"invisible: {cnt('G:invisible barline (bar-style none)')}; dashed or dotted: {cnt('G:dashed or dotted barline')}; inside a bar: {cnt('G:barline inside a bar')}"),
]
for r in rows:
    W("| " + " | ".join(r) + " |")
W("")

for c, title in (("real", "The real set (17 exports: Dorico, Finale, Soundslice, capella) for contrast"), ("fixtures", "The pdf-vector fixtures (80 files) for contrast")):
    st = S[c]
    W(f"## {title}\n")
    W(f"{st['locked_bars']} of {st['bars']} bars locked ({pct(st['locked_bars'], st['bars'])}); {st['clean_scores']} of {st['scores']} scores with none.\n")
    gap_table(c)
    if c == "real":
        W("Unlike the catalogue, the real set's locks are few kinds in few files: Soundslice lead sheets with a fretboard diagram on every chord (2 files, 121 bars) and chord symbols of kind `other` (4 files), "
          "and note lengths that disagree with their written values (3 files: Dorico tuplets exported without `<time-modification>`, capella's quarters of three eighths). "
          "None of the catalogue's MuseScore-isms (headless notes, `<cue/>`, loose symbols) appear, bar one cue note. With the top 3 fixed, " + str(dict((k, lb) for k, lb, cs in st["curve"])[3]) + " bars stay locked. "
          "Seventeen files are too few for the percentages to mean much.\n")
    else:
        W("The fixtures are mostly MuseScore exports of the same kind as the catalogue plus small engraving tests, and show the catalogue's categories in miniature; "
          "one file (`choral/bizet-le-grillon-ossia-solo.mxl`, an ossia in cue notes) holds half the locked bars.\n")

W("## Method\n")
W("1. **Inventory** (`inventory.py` -> `inv_*.tsv`): every element path inside `<measure>`, every attribute, and the values that change meaning (`type`, `notehead`, `bar-style`, `tremolo`, `ending`, `print-object`, `sound` attributes ...), "
  "with instances, part-measures, bars and scores: 1,129 keys in the catalogue.\n"
  "2. **What fmn writes**: read from the compiler (`parse_line`, `parse_music`, `write`, `write_dir`, `write_note`, `harmony_xml`, `figure_xml`, the clef, jump and mark tables), not from the reference alone; about 60 probes compiled where the two could differ.\n"
  "3. **Classify** (`gaps.py` -> `gaps_*.json`): every element and meaning-bearing attribute of every measure gets a class: gap, soft, kept by splice, expressible, carried. Anything no rule names is reported as unknown; the final run has none in any of the three sets. "
  "Besides per-element rules there are checks that need context: slurs paired as MusicXML numbers them and then tried against fmn's `)` rule in time order; each tie matched to the note it lands on (at its end or later, as `~~` allows); voices per staff; chords whose notes differ; "
  "lengths against written values; times in force across parts; spans with an end in another bar.\n"
  "4. **Count** (`analyse.py` -> `stats_*.json`, `stats_*.md`; names grouped by `merge.py`): bars are aligned across parts by position (measure numbers repeat in multi-section files).\n"
  "5. `report.py` writes this file. `stats_catalogue.md` has every table in full, including the 61 expressible features counted.\n")

W("## Sanity checks\n")
W("**Flagged bars read by eye in the XML (29 across 19 categories):** headless note, cue note, fermata on a whole-bar rest, hollow notehead, pedal discontinue and resume, non-arpeggiate, invisible barline, mid-bar barline, bracket line, dashed slur, "
  "parenthesised notehead, metronome without a number, loose symbols (2), lyric on a hidden rest, chord with a cue note, fermata over a barline, local time signature (4 scores), tie into nothing (2), slur pairing (5). All real, after these corrections:\n")
W("- *False positives found and removed.* (1) Slur pairing, three rounds: MuseScore reuses slur numbers across voices, so pairing must follow file order; slurs that start on one note, or end on one note, are interchangeable under fmn's rule. "
  "The first cut flagged 12% of bars; the final rule flags 0.18%, and the five I read are true (a slur leaving its voice while another is open). "
  "(2) `<staves>` restated at a section's start was read as a change of staves (34 bars; now none). (3) A tie held over intervening notes was read as dangling; fmn's `~~` writes it (650 bars down to 55). "
  "(4) A hidden tuplet bracket on a hidden rest was counted as a loss.\n"
  "- *False negatives found and added.* (1) `R-fermata`: the reference lists fermatas, the parser accepts it, and the writer drops it silently; only the probe showed it. "
  "(2) Ties with a missing end and (3) slur pairing: neither is an element fmn lacks, both are refused or re-paired by the compiler. (4) Local time signatures, found through note lengths that disagreed with their values. "
  "(5) The carried spans and words, found when a rebuilt bar's first syllable came back `begin` for `middle`.\n")
W("**Clean bars rebuilt by hand (5, sampled at random from clean bars with 11 or more feature kinds):** `clean/a.fmn` to `e.fmn`, each compiled and compared fact by fact with the original bar (`barfacts.py cmp`: pitch, onset, length, value, ties, slurs, tuplets, articulations, fermatas, arpeggios, lyrics, dynamics, hairpins, pedal, ottava, clefs, time, barlines). "
  "They cover two verses, a triplet with a rest, an arpeggiated chord under an ottava with a hairpin, a clef change inside a bar, cross-staff notes, a held tie into a chord, two fermatas at once, a time change, a double and a final barline, hidden rests, a breath mark. "
  "**All five compile to the same facts.** What it took, each a lesson above: a lead-in bar so the first syllable is `end` or `middle`; printed pitches under `\\8va`; `!` for two courtesy accidentals; `~~` where a syllable's extender runs onto a tied note. "
  "No gap was missed in these five; five bars cannot rule out rarer ones.\n")

W("## Caveats\n")
W("- **\"Locked\" is by the fmn language and compiler at 44efb75**, not by any MusicXML-to-fmn converter: a converter may fail on bars counted clean here (the checks above are what stands in for one). A full round trip of every clean bar through a real converter would be the stronger test.\n"
  "- **Judgement calls, all reversible in `gaps.py`:** counted as gaps though mostly notational: dashed slurs, bracketed accidentals, hollow noteheads, loose symbols (together about 0.7% of bars). "
  "Counted as soft though visible: hidden time, key and clef signatures, breath-mark shapes, pedal as a line, a direction's offset, an ending's closing hook. Moving all soft items but the two large ones to gaps would add under 1% of bars.\n"
  "- **Jumps** are judged by their `<sound>` attributes; where in the bar a segno or Fine stands was not checked (fmn puts signs at the start, words at the end).\n"
  "- **Accidentals, beams and stems** are the compiler's own; whether its accidentals match the engraved ones bar for bar was not measured (they did in three of five rebuilt bars without help, in all five with `!`).\n"
  "- **Direction timing**: a direction between two notes of every voice needs a spacer voice (`s`); with four voices a staff this was taken as always possible.\n"
  "- **The local-time count** takes every bar where parts are in times of different lengths; fmn can say such music, and the lock is that its MusicXML for it differs from MuseScore's.\n"
  "- **Text** (words, lyrics) was not checked for characters the format's quoting cannot carry.\n"
  "- The real set is 17 files; its percentages are anecdotes.\n")

W("## Files\n")
W("All under this folder: `inventory.py`, `gaps.py`, `merge.py`, `analyse.py`, `report.py`, `mxlio.py` (reading), `show.py`, `slurdbg.py`, `barfacts.py` (looking and comparing), `patch1.py`-`patch5.py` (the rule changes as they were made; already applied), "
  "`inv_*.tsv`, `gaps_*.json`, `stats_*.json`, `stats_*.md`, `probe/` (compiler probes), `clean/` (the five rebuilt bars). Rerun: `python -I inventory.py catalogue inv_catalogue.tsv; python -I gaps.py catalogue gaps_catalogue.json; python -I analyse.py catalogue; python -I report.py`.\n")

open(os.path.join(here, "report.md"), "w", encoding="utf-8").write("\n".join(L))
print("written", len(L), "lines")
