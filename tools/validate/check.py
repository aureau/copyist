r"""A structural check of MusicXML 4.0 as the .fmn compiler writes it (no XSD validator at hand):

  python -I tools/validate/check.py FILE.musicxml|FOLDER ... [--fmn] [--all]

For every file: the order and the names of the elements the schema fixes (within <note>,
<direction>, <attributes>, <barline> and the rest), the values it lists, each bar's arithmetic
(<backup>, <forward>, a voice never running over itself, the bar as long as its time), each
length against its <type>, dots and <time-modification>, and every start with its stop: ties,
slurs, hairpins, tuplets, ottavas, dashes and brackets, glissandos, trill lines, beams, two-note
tremolos, endings.

Prints `FILE: kind: message` a finding and a count by kind at the end; exit 1 if any is an error.
A line starting `note` is something legal that a reading program may still stumble on (a stop
written before its start, a bar longer or shorter than its time). `--fmn` reads the `.fmn` beside
each file for the bars it says are `pickup`, `short` or `free`, whose lengths are then not held
against the time, and for the span ends it says alone. `--all` prints every finding, not the first
five of a kind in a file.

A span's end said alone in the `.fmn` (`:open` after a start whose end is not written, `:end` after
an end whose start is not: `(:open`, `):end`, `~:open`, `~:end`, `-gliss:open`, `-gliss:end`,
`-trstart:open`, `-trstop:end`, `\<:open`, `\>:open`, `\!:end` (old `\!:alone`), `--:open`, `\--:end`,
`\8va:open` and the other ottavas, `\loco:end`) is in the MusicXML a start with no stop or a stop with
no start. With `--fmn` such an end is no error where the `.fmn` says it, counted by part, bar, kind
and role (start or stop): one more than it says stays an error ("the .fmn does not say it alone"), and
one it says that the MusicXML does not have is an error (`lone end`). Without a `.fmn` to read it is
an error, said to be legitimate if the `.fmn` says it alone. Only a voice's line of the `.fmn` is read,
not a lyrics line, a comment, metadata or what is inside quotes.
"""
import collections, glob, os, re, sys
from fractions import Fraction as F

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mx  # noqa: E402

# Children in the schema's order; a tuple is a choice (one rank). `*` after a parent: any order.
ORDER = {
    "score-partwise": ["work", "movement-number", "movement-title", "identification", "defaults", "credit",
                       "part-list", "part"],
    "work": ["work-number", "work-title", "opus"],
    "identification": ["creator", "rights", "encoding", "source", "relation", "miscellaneous"],
    "credit": ["credit-type", "link", "bookmark", ("credit-image", "credit-words", "credit-symbol")],
    "score-part": ["identification", "part-link", "part-name", "part-name-display", "part-abbreviation",
                   "part-abbreviation-display", "group", "score-instrument", "player",
                   ("midi-device", "midi-instrument")],
    "score-instrument": ["instrument-name", "instrument-abbreviation", "instrument-sound",
                         ("solo", "ensemble"), "virtual-instrument"],
    "midi-instrument": ["midi-channel", "midi-name", "midi-bank", "midi-program", "midi-unpitched", "volume",
                        "pan", "elevation"],
    "attributes": ["footnote", "level", "divisions", "key", "time", "staves", "part-symbol", "instruments",
                   "clef", "staff-details", "transpose", "for-part", "directive", "measure-style"],
    "key": ["cancel", "fifths", "mode", "key-octave"],
    "clef": ["sign", "line", "clef-octave-change"],
    "staff-details": ["staff-type", "staff-lines", "line-detail", "staff-tuning", "capo", "staff-size"],
    "staff-tuning": ["tuning-step", "tuning-alter", "tuning-octave"],
    "transpose": ["diatonic", "chromatic", "octave-change", "double"],
    "pitch": ["step", "alter", "octave"],
    "unpitched": ["display-step", "display-octave"],
    "rest": ["display-step", "display-octave"],
    "time-modification": ["actual-notes", "normal-notes", "normal-type", "normal-dot"],
    "note": ["grace", "cue", "chord", ("pitch", "unpitched", "rest"), "duration", "tie", "instrument",
             "footnote", "level", "voice", "type", "dot", "accidental", "time-modification", "stem",
             "notehead", "notehead-text", "staff", "beam", "notations", "lyric", "play", "listen"],
    "direction": ["direction-type", "offset", "footnote", "level", "voice", "staff", "sound", "listening"],
    "forward": ["duration", "footnote", "level", "voice", "staff"],
    "backup": ["duration", "footnote", "level"],
    "barline": ["bar-style", "footnote", "level", "wavy-line", "segno", "coda", "fermata", "ending", "repeat"],
    "metronome": ["beat-unit", "beat-unit-dot", "beat-unit-tied", "per-minute"],
    "harmony": [("root", "numeral", "function"), "kind", "inversion", "bass", "degree", "frame", "offset",
                "footnote", "level", "staff"],
    "root": ["root-step", "root-alter"],
    "bass": ["bass-separator", "bass-step", "bass-alter"],
    "degree": ["degree-value", "degree-alter", "degree-type"],
    "figured-bass": ["figure", "duration", "footnote", "level"],
    "figure": ["prefix", "figure-number", "suffix", "extend", "footnote", "level"],
    "tuplet": ["tuplet-actual", "tuplet-normal"],
    "tuplet-actual": ["tuplet-number", "tuplet-type", "tuplet-dot"],
    "tuplet-normal": ["tuplet-number", "tuplet-type", "tuplet-dot"],
    "harmonic": [("natural", "artificial"), ("base-pitch", "touching-pitch", "sounding-pitch")],
    "part-list": [("part-group", "score-part")],
    "part": ["measure"],
    "time": [("beats", "beat-type", "senza-misura"), "interchangeable"],
}
ARTICULATIONS = set("accent strong-accent staccato tenuto detached-legato staccatissimo spiccato scoop plop doit "
                    "falloff breath-mark caesura stress unstress soft-accent other-articulation".split())
ORNAMENTS = set("trill-mark turn delayed-turn inverted-turn delayed-inverted-turn vertical-turn "
                "inverted-vertical-turn shake wavy-line mordent inverted-mordent schleifer tremolo haydn "
                "other-ornament accidental-mark".split())
TECHNICAL = set("up-bow down-bow harmonic open-string thumb-position fingering pluck double-tongue "
                "triple-tongue stopped snap-pizzicato fret string hammer-on pull-off bend tap heel toe "
                "fingernails hole arrow handbell brass-bend flip smear open half-muted harmon-mute golpe "
                "other-technical".split())
DYNAMICS = set("p pp ppp pppp ppppp pppppp f ff fff ffff fffff ffffff mp mf sf sfp sfpp fp rf rfz sfz sffz fz n "
               "pf sfzp other-dynamics".split())
ANY = {
    "measure": set("note backup forward direction attributes harmony figured-bass print sound listening barline "
                   "grouping link bookmark".split()),
    "notations": set("footnote level tied slur tuplet glissando slide ornaments technical articulations dynamics "
                     "fermata arpeggiate non-arpeggiate accidental-mark other-notation".split()),
    "articulations": ARTICULATIONS, "ornaments": ORNAMENTS, "technical": TECHNICAL, "dynamics": DYNAMICS,
    "encoding": set("encoding-date encoder software encoding-description supports".split()),
    "direction-type": set("rehearsal segno coda words symbol wedge dynamics dashes bracket pedal metronome "
                          "octave-shift harp-pedals damp damp-all eyeglasses string-mute scordatura image "
                          "principal-voice percussion accordion-registration staff-divide other-direction".split()),
    "lyric": set("syllabic text elision extend laughing humming end-line end-paragraph footnote level".split()),
}
ONCE = {
    "note": set("grace cue chord pitch unpitched rest duration voice type accidental time-modification stem "
                "notehead staff".split()),
    "attributes": {"divisions", "staves"},
    "direction": {"offset", "voice", "staff", "sound"},
    "barline": {"bar-style", "ending", "repeat", "segno", "coda"},
    "forward": {"duration", "voice", "staff"}, "backup": {"duration"},
    "pitch": {"step", "alter", "octave"}, "clef": {"sign", "line", "clef-octave-change"},
    "key": {"fifths", "mode"}, "score-part": {"part-name"},
    "time-modification": {"actual-notes", "normal-notes"},
}
NEEDS = {
    "pitch": ["step", "octave"], "unpitched": [], "clef": ["sign"], "key": ["fifths"],
    "backup": ["duration"], "forward": ["duration"], "direction": ["direction-type"],
    "score-part": ["part-name"], "time-modification": ["actual-notes", "normal-notes"],
    "transpose": ["chromatic"], "root": ["root-step"], "bass": ["bass-step"], "harmony": ["kind"],
    "degree": ["degree-value", "degree-alter", "degree-type"], "figured-bass": ["figure"],
    "metronome": ["beat-unit", "per-minute"], "score-partwise": ["part-list", "part"],
    "staff-tuning": ["tuning-step", "tuning-octave"], "midi-instrument": [],
    "score-instrument": ["instrument-name"], "tuplet-actual": [], "identification": [],
}
ATTRS = {  # element: {attribute: allowed values or None for any}; a `!` first: required
    "tie": {"!type": {"start", "stop", "let-ring"}},
    "tied": {"!type": {"start", "stop", "continue", "let-ring"}},
    "slur": {"!type": {"start", "stop", "continue"}},
    "tuplet": {"!type": {"start", "stop"}, "bracket": {"yes", "no"}},
    "wedge": {"!type": {"crescendo", "diminuendo", "stop", "continue"}},
    "dashes": {"!type": {"start", "stop", "continue"}},
    "octave-shift": {"!type": {"up", "down", "stop", "continue"}, "size": {"8", "15", "22"}},
    "pedal": {"!type": {"start", "stop", "sostenuto", "change", "continue", "discontinue", "resume"},
              "line": {"yes", "no"}},
    "glissando": {"!type": {"start", "stop"}},
    "repeat": {"!direction": {"forward", "backward"}},
    "ending": {"!type": {"start", "stop", "discontinue"}, "!number": None},
    "tremolo": {"type": {"single", "start", "stop", "unmeasured"}},
    "fermata": {"type": {"upright", "inverted"}},
    "barline": {"location": {"left", "right", "middle"}},
    "measure": {"!number": None, "implicit": {"yes", "no"}},
    "part": {"!id": None}, "score-part": {"!id": None},
    "supports": {"!element": None, "!type": {"yes", "no"}},
    "grace": {"slash": {"yes", "no"}},
    "accidental": {"parentheses": {"yes", "no"}, "cautionary": {"yes", "no"}, "editorial": {"yes", "no"}},
    "direction": {"placement": {"above", "below"}},
    "rest": {"measure": {"yes", "no"}},
    "time": {"symbol": {"common", "cut", "single-number", "note", "dotted-note", "normal"}},
    "instrument": {"!id": None}, "midi-instrument": {"!id": None}, "score-instrument": {"!id": None},
    "print": {"new-system": {"yes", "no"}, "new-page": {"yes", "no"}},
    "extend": {"type": {"start", "stop", "continue"}},
    "accidental-mark": {"placement": {"above", "below"}},
    "staff-tuning": {"!line": None},
}
TEXT = {
    "type": set(mx.TYPES), "step": set("ABCDEFG"), "display-step": set("ABCDEFG"),
    "syllabic": {"single", "begin", "end", "middle"}, "stem": {"up", "down", "none", "double"},
    "beam": {"begin", "continue", "end", "forward hook", "backward hook"},
    "bar-style": set("regular dotted dashed heavy light-light light-heavy heavy-light heavy-heavy tick short "
                     "none".split()),
    "sign": {"G", "F", "C", "percussion", "TAB", "jianpu", "none"},
    "mode": set("major minor dorian phrygian lydian mixolydian aeolian ionian locrian none".split()),
    "accidental": set("sharp natural flat double-sharp sharp-sharp flat-flat natural-sharp natural-flat "
                      "quarter-flat quarter-sharp three-quarters-flat three-quarters-sharp".split()),
    "accidental-mark": {"sharp", "natural", "flat", "double-sharp", "flat-flat"},
    "notehead": set("slash triangle diamond square cross x circle-x inverted triangle arrow down arrow up circled "
                    "slashed back slashed normal cluster circle dot left triangle rectangle none do re mi fa "
                    "fa up so la ti other".split()) | {"inverted triangle", "arrow down", "arrow up",
                                                       "back slashed", "left triangle", "fa up", "circle dot"},
    "beat-unit": set(mx.TYPES), "normal-type": set(mx.TYPES), "tuplet-type": set(mx.TYPES),
    "degree-type": {"add", "alter", "subtract"},
    "credit-type": None, "root-step": set("ABCDEFG"), "bass-step": set("ABCDEFG"),
    "tuning-step": set("ABCDEFG"),
    "prefix": None, "suffix": None,
    "fermata": {"", "normal", "angled", "square", "double-angled", "double-square", "double-dot", "half-curve",
                "curlew"},
    "kind": set("major minor augmented diminished dominant major-seventh minor-seventh diminished-seventh "
                "augmented-seventh half-diminished major-minor major-sixth minor-sixth dominant-ninth major-ninth "
                "minor-ninth dominant-11th major-11th minor-11th dominant-13th major-13th minor-13th "
                "suspended-second suspended-fourth Neapolitan Italian French German pedal power Tristan other "
                "none".split()),
}
INTS = {"divisions": (1, None), "duration": (1, None), "octave": (0, 9), "fifths": (-7, 7), "staff": (1, None),
        "voice": (1, None), "staves": (1, None), "actual-notes": (1, None), "normal-notes": (1, None),
        "line": (1, 6), "clef-octave-change": (-2, 2), "beat-type": (1, 256), "midi-channel": (1, 16),
        "midi-program": (1, 128), "midi-unpitched": (1, 128), "display-octave": (0, 9), "tremolo": (0, 8),
        "staff-lines": (0, None), "diatonic": (None, None), "chromatic": (None, None),
        "octave-change": (None, None), "degree-value": (1, None), "tuning-octave": (0, 9),
        "string": (1, None), "fret": (0, None), "tuplet-number": (1, None)}
ACC = {"sharp": 1, "flat": -1, "natural": 0, "double-sharp": 2, "sharp-sharp": 2, "flat-flat": -2}
FLAGS = {"eighth": 1, "16th": 2, "32nd": 3, "64th": 4, "128th": 5, "256th": 6}
SHARPS = "FCGDAEB"


class Report:
    def __init__(self, name):
        self.name, self.found = name, []

    def err(self, kind, msg):
        self.found.append(("error", kind, msg))

    def note(self, kind, msg):
        self.found.append(("note", kind, msg))


def rank_of(parent):
    r = {}
    for i, c in enumerate(ORDER[parent]):
        for n in (c if isinstance(c, tuple) else (c,)):
            r[n] = i
    return r


RANKS = {p: rank_of(p) for p in ORDER}


def shape(root, rep):
    """Names, order, required children and attributes, listed values."""
    def walk(el, path):
        tag = el.tag
        kids = [c.tag for c in el]
        if tag in RANKS:
            r, last = RANKS[tag], -1
            for c in kids:
                if c not in r:
                    rep.err("unknown child", f"<{c}> in <{tag}> ({path})")
                    continue
                if r[c] < last:
                    rep.err("order", f"<{c}> after {[k for k in kids if r.get(k, -1) == last][0]!r} in <{tag}> "
                                     f"({path}): children {kids}")
                last = max(last, r[c])
        elif tag in ANY:
            for c in kids:
                if c not in ANY[tag]:
                    rep.err("unknown child", f"<{c}> in <{tag}> ({path})")
        for c in ONCE.get(tag, ()):
            if kids.count(c) > 1:
                rep.err("repeated child", f"{kids.count(c)} <{c}> in <{tag}> ({path})")
        for c in NEEDS.get(tag, ()):
            if c not in kids:
                rep.err("missing child", f"<{tag}> without <{c}> ({path})")
        for a, vals in ATTRS.get(tag, {}).items():
            need, a = a.startswith("!"), a.lstrip("!")
            v = el.get(a)
            if v is None:
                if need:
                    rep.err("missing attribute", f"<{tag}> without {a}= ({path})")
            elif vals is not None and v not in vals:
                rep.err("value", f"<{tag} {a}={v!r}> ({path})")
        text = (el.text or "").strip()
        if tag in TEXT and TEXT[tag] is not None and not len(el) and text not in TEXT[tag]:
            rep.err("value", f"<{tag}>{text}</{tag}> ({path})")
        if tag in INTS and not len(el) and not (tag == "line" and "clef" not in path) \
                and not (tag == "staff" and path.endswith("staff-details")):
            lo, hi = INTS[tag]
            try:
                v = int(text)
                if lo is not None and v < lo or hi is not None and v > hi:
                    rep.err("value", f"<{tag}>{text}</{tag}> ({path})")
            except ValueError:
                rep.err("value", f"<{tag}>{text!r}</{tag}> is not a whole number ({path})")
        if tag in ("words", "rehearsal", "credit-words", "part-name", "text", "per-minute", "instrument-name") \
                and not text and tag != "part-name":
            rep.note("empty text", f"<{tag}/> ({path})")
        if tag == "direction-type":
            kinds = set(kids)
            if not kids:
                rep.err("missing child", f"an empty <direction-type> ({path})")
            elif len(kinds) > 1 and not kinds <= {"words", "symbol"}:
                rep.err("order", f"<direction-type> with {sorted(kinds)} together ({path})")
        if tag == "time" and "senza-misura" not in kids and kids.count("beats") != kids.count("beat-type"):
            rep.err("missing child", f"<time> with {kids} ({path})")
        if tag == "lyric":
            seq = [k for k in kids if k in ("syllabic", "text", "elision", "extend")]
            if not re.fullmatch(r"((syllabic )?text( (elision )?(syllabic )?text)*( extend)?|extend)",
                                " ".join(seq)):
                rep.err("order", f"<lyric> with {kids} ({path})")
        for c in el:
            walk(c, path if tag in ("score-partwise", "part-list") else f"{path}/{tag}" if path else tag)

    if root.tag != "score-partwise":
        rep.err("value", f"the root is <{root.tag}>")
        return
    for c in root:
        if c.tag == "part":
            for m in c:
                walk(m, f"part {c.get('id')} bar {m.get('number')}")
        else:
            walk(c, "")
    kids = [c.tag for c in root]
    last = -1
    for c in kids:
        if c not in RANKS["score-partwise"]:
            rep.err("unknown child", f"<{c}> in <score-partwise>")
        elif RANKS["score-partwise"][c] < last:
            rep.err("order", f"<{c}> out of order in <score-partwise>")
        else:
            last = RANKS["score-partwise"][c]
    for c in NEEDS["score-partwise"]:
        if c not in kids:
            rep.err("missing child", f"<score-partwise> without <{c}>")


def time_of(t):
    """A <time>'s bar length in quarters; None where it has none (senza misura)."""
    if t.find("senza-misura") is not None:
        return None
    total = F(0)
    for b, bt in zip(t.findall("beats"), t.findall("beat-type")):
        try:
            total += F(sum(int(x) for x in b.text.split("+")) * 4, int(bt.text))
        except (ValueError, ZeroDivisionError, AttributeError):
            return None
    return total


def check_part(part, pid, rep, irregular, instruments, shares=False, lone=None):
    errs = []
    bars = mx.bars_of(part, errs, f"part {pid}")
    for e in errs:
        rep.err("arithmetic", e)
    staves = 1
    times = {}          # staff (0: the part's) -> bar length
    keys = {}
    ties_all = []       # (start/stop, pitch, (bar, at), voice, where, where it ends)
    slurs, wedges, dashes, shifts, gliss, trems = {}, {}, {}, {}, {}, {}
    ending = None
    spans = []          # (time key, kind, id, start/stop, where, bar's number)
    seen_divisions = False
    lyric_state = {}
    for bi, b in enumerate(bars):
        w = f"part {pid} bar {b.number}"
        voices = collections.defaultdict(list)
        beams = {}
        tuplets = {}
        prev_note = {}
        for e in b.events:
            el = e.el
            if e.tag == "attributes":
                if el.find("divisions") is not None:
                    seen_divisions = True
                if el.find("staves") is not None:
                    staves = int(el.findtext("staves"))
                for t in el.findall("time"):
                    n = int(t.get("number") or 0)
                    if n == 0:
                        times = {}
                    times[n] = time_of(t)
                for k in el.findall("key"):
                    n = int(k.get("number") or 0)
                    if n == 0:
                        keys = {}
                    keys[n] = int(k.findtext("fifths") or 0)
                for tag in ("key", "time", "clef", "staff-details"):
                    for c in el.findall(tag):
                        n = c.get("number")
                        if n is not None and not 1 <= int(n) <= staves:
                            rep.err("staff", f"{w}: <{tag} number={n}> in a part of {staves}")
                        if e.at != 0 and tag == "time":
                            rep.err("attributes", f"{w}: a <time> inside the bar, at {e.at}")
                continue
            if e.tag in ("note", "forward", "direction", "harmony"):
                st = el.findtext("staff")
                if st is not None and not 1 <= int(st) <= staves:
                    rep.err("staff", f"{w}: <staff>{st}</staff> in a part of {staves}")
                if st is None and staves > 1 and e.tag in ("note", "forward"):
                    rep.err("staff", f"{w}: a <{e.tag}> with no <staff> in a part of {staves}")
            if e.tag in ("note", "backup", "forward") and el.find("duration") is not None and not seen_divisions:
                rep.err("arithmetic", f"{w}: a duration before any <divisions>")
            if e.tag == "direction":
                for dt in el.findall("direction-type"):
                    for c in dt:
                        n = c.get("number") or "1"
                        st = e.staff
                        key = (bi, e.at, e.k)
                        if c.tag == "wedge":
                            spans.append((key, "wedge", (n,), "stop" if c.get("type") == "stop" else "start", w, b.number))
                        elif c.tag == "dashes":
                            spans.append((key, "dashes", (n,), c.get("type"), w, b.number))
                        elif c.tag == "bracket":
                            spans.append((key, "bracket", (n,), c.get("type"), w, b.number))
                        elif c.tag == "octave-shift":
                            spans.append((key, "octave-shift", (n,),
                                          "stop" if c.get("type") == "stop" else "start", w, b.number))
                continue
            if e.tag == "barline":
                en = el.find("ending")
                if en is not None:
                    if en.get("type") == "start":
                        if ending is not None:
                            rep.err("ending", f"{w}: ending {en.get('number')} starts inside ending {ending}")
                        ending = en.get("number")
                    else:
                        if ending != en.get("number"):
                            rep.err("ending", f"{w}: ending {en.get('number')} stops, {ending} is open")
                        ending = None
                if el.get("location") == "left" and e.at != 0:
                    rep.err("barline", f"{w}: a left barline at {e.at}")
                continue
            if e.tag == "forward":
                voices[e.voice].append((e.at, e.at + e.dur, "forward"))
                continue
            if e.tag != "note":
                continue
            # a note
            kids = [c.tag for c in el]
            grace, chord, rest = e.grace, e.chord, el.find("rest") is not None
            if not any(k in kids for k in ("pitch", "unpitched", "rest")):
                rep.err("missing child", f"{w}: a note with no pitch, unpitched or rest")
            if grace and "duration" in kids:
                rep.err("grace", f"{w}: a grace note with a <duration>")
            if not grace and "duration" not in kids:
                rep.err("missing child", f"{w}: a note with no <duration>")
            if "voice" not in kids:
                rep.err("voice", f"{w}: a note with no <voice>")
            if el.find("unpitched") is not None and "accidental" in kids:
                rep.err("unpitched", f"{w}: an unpitched note with an accidental")
            if rest and ("accidental" in kids or "stem" in kids or "tie" in kids or "notehead" in kids):
                rep.err("rest", f"{w}: a rest with {[k for k in kids if k in ('accidental', 'stem', 'tie', 'notehead')]}")
            vkey = e.voice
            if chord:
                p = prev_note.get("last")
                if p is None or p.find("rest") is not None:
                    rep.err("chord", f"{w}: a <chord/> note with no note before it")
                else:
                    for tag in ("duration", "voice", "type"):
                        if p.findtext(tag) != el.findtext(tag):
                            rep.err("chord", f"{w}: a chord's notes differ in <{tag}>")
                    if len(p.findall("dot")) != len(el.findall("dot")):
                        rep.err("chord", f"{w}: a chord's notes differ in dots")
                    if (p.find("grace") is None) != (not grace):
                        rep.err("chord", f"{w}: a chord of a grace note and a note")
            else:
                prev_note["last"] = el
                if not grace:
                    voices[vkey].append((e.at, e.at + e.dur, "rest" if rest else "note"))
            # the voice's staff: MuseScore's numbering, 1 to 4 on the first staff, 5 to 8 on the second
            if e.voice and e.voice.isdigit() and staves > 1:
                home = (int(e.voice) - 1) // 4 + 1
                if home != e.staff:
                    rep.note("cross-staff", f"{w}: voice {e.voice} on staff {e.staff}")
            # the length against the type
            wr = mx.written(el)
            if wr is not None and not grace and el.find("rest") is None or wr is not None and rest and not grace:
                if wr != e.dur and not (rest and el.find("rest").get("measure") == "yes"):
                    # (a note the .fmn says lasts a share of its value, `/8*2/3`, is meant so)
                    (rep.note if shares else rep.err)("length", f"{w}: a note of <duration> {e.dur} quarters written "
                                      f"{el.findtext('type')}{'.' * len(el.findall('dot'))}"
                                      f"{' in a tuplet' if el.find('time-modification') is not None else ''} "
                                      f"({wr})")
            if wr is None and not rest:
                rep.err("missing child", f"{w}: a note with no <type>")
            # the accidental against the pitch
            acc, pit = el.findtext("accidental"), mx.pitch_of(el)
            if acc in ACC and pit and pit[0] != "X" and ACC[acc] != pit[1]:
                rep.err("accidental", f"{w}: <accidental>{acc}</accidental> on {pit}")
            # ties
            ties = {t.get("type") for t in el.findall("tie")}
            tieds = {t.get("type") for n in el.findall("notations") for t in n.findall("tied")} - {"let-ring"}
            # (a cue note does not sound: it has a tie's curve and no <tie>)
            if ties - {"let-ring"} != tieds and not (el.find("cue") is not None and not ties):
                rep.err("tie", f"{w}: <tie> {sorted(ties)} with <tied> {sorted(tieds)} on {pit}")
            if "stop" in ties:
                ties_all.append(("stop", pit, (bi, e.at), e.voice, w, None))
            if "start" in ties:
                ties_all.append(("start", pit, (bi, e.at), e.voice, w, [bi, e.at + e.dur]))
            # beams
            if not chord:
                bs = {int(x.get("number") or 1): x.text for x in el.findall("beam")}
                typ = el.findtext("type")
                if bs and len(bs) > FLAGS.get(typ, 0):
                    rep.err("beam", f"{w}: {len(bs)} beams on a {typ}")
                if bs and sorted(bs) != list(range(1, len(bs) + 1)):
                    rep.err("beam", f"{w}: beams numbered {sorted(bs)}")
                if not rest or bs:
                    vb = beams.setdefault((e.voice, grace), {})
                    for lvl in set(bs) | set(vb):
                        t = bs.get(lvl)
                        if t == "begin":
                            if vb.get(lvl):
                                rep.err("beam", f"{w}: beam {lvl} begins while open (voice {e.voice})")
                            vb[lvl] = True
                        elif t in ("continue", "end"):
                            if not vb.get(lvl):
                                rep.err("beam", f"{w}: beam {lvl} {t} with none open (voice {e.voice})")
                            vb[lvl] = t == "continue"
                        elif t in ("forward hook", "backward hook"):
                            if vb.get(lvl):
                                rep.err("beam", f"{w}: a hook on beam {lvl} while it is open")
                            if not vb.get(1) and bs.get(1) not in ("begin", "continue", "end"):
                                rep.err("beam", f"{w}: a hook with no beam")
                        elif t is None and vb.get(lvl):
                            if lvl == 1:
                                rep.err("beam", f"{w}: beam 1 left open over a note without it (voice {e.voice})")
                            vb[lvl] = False
            elif el.find("beam") is not None:
                rep.note("beam on a chord's note", f"{w}")
            # notations
            tm = el.find("time-modification")
            for no in el.findall("notations"):
                for c in no:
                    n = c.get("number") or "1"
                    key = (bi, e.at, e.k)
                    if c.tag == "slur":
                        spans.append((key, "slur", (n,), c.get("type"), w, b.number))
                    elif c.tag == "glissando":
                        spans.append((key, "glissando", (n,), c.get("type"), w, b.number))
                    elif c.tag == "tuplet":
                        tv = tuplets.setdefault(e.voice, {})
                        if c.get("type") == "start":
                            if n in tv:
                                rep.err("tuplet", f"{w}: tuplet {n} starts while open (voice {e.voice})")
                            tv[n] = True
                            if tm is None:
                                rep.err("tuplet", f"{w}: a tuplet starts on a note with no <time-modification>")
                        else:
                            if n not in tv:
                                rep.err("tuplet", f"{w}: tuplet {n} stops with none open (voice {e.voice})")
                            tv.pop(n, None)
                    elif c.tag == "ornaments":
                        for t in c.findall("tremolo"):
                            if t.get("type") in ("start", "stop"):
                                spans.append((key, "tremolo", (e.voice,), t.get("type"), w, b.number))
                        for t in c.findall("wavy-line"):
                            if t.get("type") in ("start", "stop"):
                                spans.append((key, "trill line", (t.get("number") or "1",), t.get("type"), w,
                                              b.number))
            if not chord and not grace:
                if tm is not None and not tuplets.get(e.voice) and not any(
                        t.get("type") == "stop" for no in el.findall("notations") for t in no.findall("tuplet")) \
                        and not any(t.get("type") in ("start", "stop") for no in el.findall("notations")
                                    for o in no.findall("ornaments") for t in o.findall("tremolo")):
                    rep.note("tuplet", f"{w}: a <time-modification> outside any <tuplet> (voice {e.voice})")
                if tm is None and tuplets.get(e.voice):
                    rep.err("tuplet", f"{w}: a note without <time-modification> inside a tuplet (voice {e.voice})")
            # instruments
            for i in el.findall("instrument"):
                if i.get("id") not in instruments:
                    rep.err("instrument", f"{w}: <instrument id={i.get('id')!r}> is no score-instrument")
            # lyrics
            for ly in el.findall("lyric"):
                v = ly.get("number") or "1"
                syl = [s.text for s in ly.findall("syllabic")]
                if syl:
                    was = lyric_state.get(v)
                    first = syl[0]
                    if was in ("begin", "middle") and first in ("single", "begin"):
                        rep.note("syllabic", f"{w}: verse {v}: {first} after {was}")
                    if was in ("end", "single", None) and first in ("middle", "end"):
                        rep.note("syllabic", f"{w}: verse {v}: {first} after {was}")
                    lyric_state[v] = syl[-1]
        # the bar's end
        for (v, g), vb in beams.items():
            for lvl, o in vb.items():
                if o:
                    rep.err("beam", f"{w}: beam {lvl} of voice {v} open at the bar's end")
        for v, tv in tuplets.items():
            for n in tv:
                rep.err("tuplet", f"{w}: tuplet {n} of voice {v} open at the bar's end")
        # each voice: nothing over itself; the bar as long as its time
        for v, runs in voices.items():
            runs.sort(key=lambda r: (r[0], r[1]))
            for a, c in zip(runs, runs[1:]):
                if c[0] < a[1]:
                    rep.err("arithmetic", f"{w}: voice {v} has a {c[2]} at {c[0]} before its {a[2]} from {a[0]} ends ({a[1]})")
        want = {n: t for n, t in times.items()}
        marked = (pid, b.number) in irregular or b.number in irregular
        lengths = {}
        for e in b.events:
            if e.tag == "note" and not e.grace or e.tag == "forward":
                home = (int(e.voice) - 1) // 4 + 1 if e.voice and e.voice.isdigit() and staves > 1 else 1
                lengths[home] = max(lengths.get(home, F(0)), e.at + e.dur)
        for st in sorted(lengths):
            t = want.get(st, want.get(0))
            if t is None:
                continue
            if lengths[st] != t:
                kind = "bar length (marked)" if marked or b.implicit else "bar length"
                (rep.note if marked or b.implicit else rep.err)(
                    kind, f"{w}: staff {st} holds {lengths[st]} quarters, its time {t}")
        if len({lengths[s] for s in lengths}) > 1:
            rep.note("staves of unlike length", f"{w}: {dict((s, str(l)) for s, l in lengths.items())}")
        for e in b.events:
            if e.tag == "note" and e.el.find("rest") is not None and e.el.find("rest").get("measure") == "yes":
                home = (int(e.voice) - 1) // 4 + 1 if e.voice and e.voice.isdigit() and staves > 1 else 1
                if e.at != 0 or e.dur != lengths.get(home):
                    rep.err("rest", f"{w}: a whole bar's rest from {e.at} for {e.dur} in a bar of {lengths.get(home)}")
        # a tie out of the bar's end lands at the next bar's start
        for t in ties_all:
            if t[0] == "start" and t[5][0] == bi and t[5][1] >= b.length:
                t[5][0], t[5][1] = bi + 1, F(0)
    for t in ties_all:
        if t[0] == "start":
            t[5][:] = [tuple(t[5])]
    ties_all = [t if t[0] == "stop" else (t[0], t[1], t[2], t[3], t[4], t[5][0]) for t in ties_all]
    if ending is not None:
        rep.err("ending", f"part {pid}: ending {ending} never stops")
    # starts and stops in time order; at one moment in the order written, but a start of a number
    # that is open first takes a stop written later at that moment (another voice's), and a stop
    # of nothing open waits for the moment's starts (a slur from a grace note to its note).
    # What is left over, a stop with no start and a start with no stop, is `residue`: each is
    # an error unless the .fmn says that end alone (see `settle`)
    moments = collections.defaultdict(list)
    for sp in spans:
        moments[(sp[0][0], sp[0][1])].append(sp)
    open_ = collections.defaultdict(list)   # (kind, id) -> [[bar, where, error if it began on an open one]]
    residue = []        # [kind, "start"|"stop", bar, [messages], group of a start]

    def close(k):
        e = open_[k].pop()
        if e[2]:
            rep.err(k[0], e[2])

    for m in sorted(moments):
        here = sorted(moments[m], key=lambda sp: sp[0][2])
        done, late = set(), []
        for i, (key, kind, ident, what, w, bar) in enumerate(here):
            k = (kind, ident)
            if i in done:
                continue
            if what == "stop":
                if open_[k]:
                    close(k)
                else:
                    late.append((kind, ident, w, bar))
            elif what == "start":
                pending = None
                if open_[k]:
                    j = next((j for j in range(i + 1, len(here)) if j not in done and here[j][3] == "stop"
                              and (here[j][1], here[j][2]) == k), None)
                    if j is None:
                        pending = f"{w}: {kind} {'/'.join(map(str, ident))} starts while one of its number is open"
                    else:
                        done.add(j)
                        close(k)
                open_[k].append([bar, w, pending])
        for kind, ident, w, bar in late:
            if open_[(kind, ident)]:
                close((kind, ident))
            else:
                residue.append([kind, "stop", bar,
                                [f"{w}: {kind} {'/'.join(map(str, ident))} stops and none is open"], None])
    for (kind, ident), es in open_.items():
        for bar, w, pending in es:
            residue.append([kind, "start", bar, [pending] if pending else [], (kind, ident)])
    # the same in the order written: a stop before its start is legal, and a risk
    opened = collections.Counter()
    for key, kind, ident, what, w, _ in sorted(spans, key=lambda sp: (sp[0][0], sp[0][2])):
        if what == "start":
            opened[(kind, ident)] += 1
        elif what == "stop":
            if opened[(kind, ident)]:
                opened[(kind, ident)] -= 1
            else:
                rep.note(f"{kind} stop written before its start", f"{w}: {kind} {'/'.join(map(str, ident))}")
    # ties: each stop takes the start of its pitch that ends where it stands, else an earlier one
    # still open (a tie held over the notes between)
    starts = collections.defaultdict(list)
    for t in ties_all:
        if t[0] == "start":
            starts[t[1]].append(t)
    used = set()
    for t in sorted((t for t in ties_all if t[0] == "stop"), key=lambda t: t[2]):
        _, pit, at, voice, w, _ = t
        cands = [c for c in starts[pit] if id(c) not in used and c[5] <= at]
        exact = [c for c in cands if c[5] == at]
        if not cands:
            residue.append(["tie", "stop", bars[at[0]].number, [f"{w}: a tie stops on {pit} and none is open"], None])
            continue
        c = (exact or cands[-1:])[0]
        used.add(id(c))
        if not exact:
            rep.note("held tie", f"{w}: a tie lands on {pit} later than its note ends ({c[4]})")
        elif c[3] != voice:
            rep.note("tie across voices", f"{w}: a tie from voice {c[3]} lands on {pit} in voice {voice}")
    for pit, cs in starts.items():
        for c in cs:
            if id(c) not in used:
                residue.append(["tie", "start", bars[c[2][0]].number,
                                [f"{c[4]}: a tie from {pit} that lands on no note"], None])
    settle(rep, pid, residue, lone)
    return bars


# How the .fmn says an end alone, by what is left over in the MusicXML: (kind, "start"|"stop").
SAID_ALONE = {
    ("tie", "start"): "~:open", ("tie", "stop"): "~:end",
    ("slur", "start"): "(:open", ("slur", "stop"): "):end",
    ("glissando", "start"): "-gliss:open", ("glissando", "stop"): "-gliss:end",
    ("trill line", "start"): "-trstart:open", ("trill line", "stop"): "-trstop:end",
    ("wedge", "start"): "\\<:open or \\>:open", ("wedge", "stop"): "\\!:end",
    ("dashes", "start"): "--:open", ("dashes", "stop"): "\\--:end",
    ("bracket", "start"): "--:open:solid:down (a bracket)", ("bracket", "stop"): "\\--:end:up (a bracket)",
    ("octave-shift", "start"): "\\8va:open (or \\15ma, \\8vb, \\15mb)",
    ("octave-shift", "stop"): "\\loco:end",
}


def settle(rep, pid, residue, lone):
    """What is left over of the starts and stops in a part: each is an error, unless the .fmn says
    that end alone, in that bar of that part (`lone`: (bar, kind, "start"|"stop") -> how many
    the .fmn says; None where there is no .fmn to read). The .fmn's ends that the MusicXML does not
    have are errors as well: the two must agree."""
    left = collections.Counter(lone) if lone is not None else None
    groups = collections.defaultdict(list)      # the starts of a number left open, in the order found
    for kind, role, bar, msgs, group in residue:
        said = SAID_ALONE.get((kind, role), "")
        if left is not None and left[(bar, kind, role)] > 0:
            left[(bar, kind, role)] -= 1
            continue
        hint = (f" (the .fmn does not say it alone: `{said}`)" if left is not None
                else f" (legitimate if the .fmn says it alone: `{said}`; --fmn reads it there)")
        if group is None:
            rep.err(kind, msgs[0] + hint)
        else:
            groups[group].append((msgs, hint))
    for (kind, ident), items in groups.items():
        for msgs, hint in items:
            for m in msgs:
                rep.err(kind, m)
        hint = items[0][1]
        rep.err(kind, f"part {pid}: {kind} {'/'.join(map(str, ident))} never stops{hint}")
    for (bar, kind, role), n in sorted(left.items()) if left is not None else ():
        if n > 0:
            rep.err("lone end", f"part {pid} bar {bar}: the .fmn says {n} {kind} {role} alone "
                                f"(`{SAID_ALONE.get((kind, role), '')}`), the MusicXML has none of it")


QUOTED = re.compile(r'"(?:\\"|[^"])*"')
VOICE_LINE = re.compile(r"([^\s.:/]+)(?:\.\d+)?(?:/\d+)?:(?:\s+(.*))?$")
CHORD = re.compile(r"(?<![\\\w])<(?=[a-gr])([^<>]*)>(\S*)")
ALONE_MARKS = [  # (pattern, kind, role): each is one of a note's or a direction's marks
    (re.compile(r"\(:open"), "slur", "start"), (re.compile(r"\):end"), "slur", "stop"),
    (re.compile(r"-gliss:open"), "glissando", "start"), (re.compile(r"-gliss:end"), "glissando", "stop"),
    (re.compile(r"-trstart:open"), "trill line", "start"), (re.compile(r"-trstop:end"), "trill line", "stop"),
    (re.compile(r"(?<!\S)\\[<>]:open(?!\S)"), "wedge", "start"),
    (re.compile(r"(?<!\S)\\!:(?:end|alone)(?!\S)"), "wedge", "stop"),
    (re.compile(r"(?<!\S)[_^]\"\"--:open(?=\s|$)"), "dashes", "start"),
    (re.compile(r"(?<!\S)\\--:end(?=\s|$)"), "dashes", "stop"),
    # (drawn as a bracket: `--:open:solid:down`, `\--:end:up`)
    (re.compile(r"(?<!\S)[_^]\"\"--:open(?=:)"), "bracket", "start"),
    (re.compile(r"(?<!\S)\\--:end(?=:)"), "bracket", "stop"),
    (re.compile(r"(?<!\S)\\(?:8va|15ma|8vb|15mb)(?::voice)?:open(?!\S)"), "octave-shift", "start"),
    (re.compile(r"(?<!\S)\\loco:end(?!\S)"), "octave-shift", "stop"),
]
TIE_MARKS = [(re.compile(r"~:open"), "start"), (re.compile(r"~:end"), "stop")]


def strip_comment(line):
    """The line without its comment: `#` at its start or after a space, not inside quotes."""
    quoted, prev = False, " "
    for i, c in enumerate(line):
        if c == '"' and quoted and prev == "\\":
            pass
        elif c == '"':
            quoted = not quoted
        elif c == "#" and not quoted and prev.isspace():
            return line[:i]
        prev = c
    return line


def fmn_lone_ends(text):
    """The ends of spans a .fmn says alone (`(:open`, `):end`, `~:open`, `~:end`, `-gliss:open`,
    `-gliss:end`, `-trstart:open`, `-trstop:end`, `\\<:open`, `\\>:open`, `\\!:end` and its old
    spelling `\\!:alone`, `--:open` after words, `\\--:end`, `\\8va:open` and the other ottavas,
    `\\loco:end`), counted by part in the order the .fmn declares them, bar, kind and role:
    [{(bar, kind, role): n}, ...]. Only a voice's line is read (`P.1/2: ...`), and not what is
    inside quotes (`_"cresc."--:open` keeps its dashes), a lyrics line, a comment or the metadata."""
    parts, counts, bar = [], [], None
    for raw in text.splitlines():
        line = strip_comment(raw).strip()
        word = line.split(None, 1)
        if not word:
            continue
        if word[0] == "part" and len(word) > 1 and bar is None:
            parts.append(word[1].split(None, 1)[0])
            counts.append(collections.Counter())
            continue
        if word[0] == "bar" and len(word) > 1:
            bar = word[1].split(None, 1)[0]
            continue
        m = VOICE_LINE.fullmatch(line)
        if bar is None or not m or m.group(1) not in parts:
            continue
        mine = counts[parts.index(m.group(1))]
        body = QUOTED.sub('""', m.group(2) or "")
        # a chord's suffix, `<c4 g4>/4~:open`, is on each of its notes
        def chord(c):
            n = len(c.group(1).split())
            for pat, role in TIE_MARKS:
                mine[(bar, "tie", role)] += len(pat.findall(c.group(1))) + n * len(pat.findall(c.group(2)))
            return " " + re.sub("~:(open|end)", "", c.group(2)) + " "
        body = CHORD.sub(chord, body)
        for pat, role in TIE_MARKS:
            mine[(bar, "tie", role)] += len(pat.findall(body))
        for pat, kind, role in ALONE_MARKS:
            mine[(bar, kind, role)] += len(pat.findall(body))
    return {p: +c for p, c in zip(parts, counts)}, parts


def check(path, fmn=False):
    rep = Report(path)
    try:
        root = mx.parse(path)
    except Exception as e:  # not well-formed
        rep.err("xml", str(e))
        return rep
    shape(root, rep)
    irregular = set()
    shares = False
    lone = None         # the .fmn's lone ends, by part in order: None with no .fmn to read
    done_parts = []
    if fmn:
        f = os.path.splitext(path)[0] + ".fmn"
        if os.path.exists(f):
            with open(f, encoding="utf-8") as fh:
                text = fh.read()
            by_part, order = fmn_lone_ends(text)
            lone = [by_part[p] for p in order]
            for line in text.splitlines():
                # a voice's line with a length that is a share of its value (`c5/8*2/3`)
                if re.match(r"\S+:\s", line) and re.search(r"/\d+\.*\*\d", line.split("#")[0]):
                    shares = True
                m = re.match(r"bar (\S+)\s+(.*)", line)
                if m and re.search(r"\b(pickup|short|free)\b", m.group(2).split("#")[0]):
                    irregular.add(m.group(1))
    ids = [p.get("id") for p in root.findall("part-list/score-part")]
    parts = root.findall("part")
    if ids != [p.get("id") for p in parts]:
        rep.err("parts", f"the part-list names {ids}, the parts are {[p.get('id') for p in parts]}")
    numbers = None
    for sp, part in zip(root.findall("part-list/score-part"), parts):
        instruments = {i.get("id") for i in sp.findall("score-instrument")}
        for mi in sp.findall("midi-instrument"):
            if mi.get("id") not in instruments:
                rep.err("instrument", f"<midi-instrument id={mi.get('id')!r}> is no score-instrument")
        bars = check_part(part, part.get("id"), rep, irregular, instruments, shares,
                          None if lone is None else lone[len(done_parts)] if len(done_parts) < len(lone) else {})
        done_parts.append(part.get("id"))
        ns = [b.number for b in bars]
        if numbers is None:
            numbers = ns
            if len(set(ns)) != len(ns):
                rep.note("bar numbers", f"a number twice: {[n for n in set(ns) if ns.count(n) > 1][:5]}")
        elif ns != numbers:
            rep.err("parts", f"part {part.get('id')} has other bars than the first part")
    return rep


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    fmn, every = "--fmn" in sys.argv, "--all" in sys.argv
    files = []
    for a in args:
        files += sorted(glob.glob(os.path.join(a, "*.musicxml"))) if os.path.isdir(a) else [a]
    counts, bad = collections.Counter(), collections.Counter()
    for f in files:
        rep = check(f, fmn)
        shown = collections.Counter()
        for level, kind, msg in rep.found:
            counts[(level, kind)] += 1
            shown[(level, kind)] += 1
            if every or shown[(level, kind)] <= 5:
                print(f"{os.path.basename(f)}: {level}: {kind}: {msg}")
        for k in {(lv, kd) for lv, kd, _ in rep.found}:
            bad[k] += 1
    print(f"\n{len(files)} files")
    for (level, kind), n in sorted(counts.items()):
        print(f"  {level:5} {kind:32} {n:6} in {bad[(level, kind)]} files")
    sys.exit(1 if any(lv == "error" for lv, _ in counts) else 0)


if __name__ == "__main__":
    main()
