"""Pass 2: classify everything inside every <measure> against what .fmn can write.

python -I gaps.py CORPUS OUT.json

Every element and meaning-bearing attribute inside a measure gets a class and a category:

  G  a gap: fmn cannot write it with the same meaning; the bar would be locked
  S  soft: an appearance or playback detail inside content the compiler rewrites, which fmn does not
     write (stem direction, a hidden time signature, a breath mark's shape, <sound dynamics>);
     judged not to lock the bar, but lost unless the splice carries it over
  K  kept by the splice: layout only (<print>, widths, positions)
  X  expressible: a feature fmn writes (counted for the checklist)
  C  carry-in: a line or span open across the bar's left barline (the bar's fmn needs it said)
  U  unknown: nothing here classified it (must be empty, or read and classified by hand)

The rules are those of copyist's crates/fm-transcribe/src/lib.rs at 44efb75 (the parser's tokens and
the writer's elements), checked by compiling probes (probe/).
"""
import collections, json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fractions import Fraction as F
from multiprocessing import Pool
import mxlio

APPEAR = re.compile(r"^(default-[xy]|relative-[xy]|color|font-.*|bezier.*|justify|valign|halign|placement|orientation|"
                    r"id|dash-length|space-length|spread|end-length|text-[xy]|enclosure|underline|overline|"
                    r"line-through|rotation|letter-spacing|line-height|dir|xml:lang|xml:space|"
                    r"\{http://www.w3.org/XML/1998/namespace\}.*|smufl|show-number|show-type|bracket|line-shape)$")

NOTE_TYPES = {"256th", "128th", "64th", "32nd", "16th", "eighth", "quarter", "half", "whole", "breve", "long", "maxima"}
TYPEQ = {"256th": F(1, 64), "128th": F(1, 32), "64th": F(1, 16), "32nd": F(1, 8), "16th": F(1, 4), "eighth": F(1, 2),
         "quarter": F(1), "half": F(2), "whole": F(4), "breve": F(8), "long": F(16), "maxima": F(32)}
HEADS = {"x", "diamond", "triangle", "slash", "square", "cross", "circle-x"}
ARTICULATIONS = {"staccato", "accent", "tenuto", "strong-accent", "staccatissimo", "breath-mark", "caesura", "spiccato",
                 "detached-legato", "stress", "unstress", "soft-accent", "scoop", "plop", "doit", "falloff"}
ORNAMENTS = {"trill-mark", "turn", "mordent", "inverted-mordent", "inverted-turn", "delayed-turn", "shake",
             "schleifer", "haydn"}
TECHNICAL = {"up-bow", "down-bow", "open-string", "stopped", "snap-pizzicato", "thumb-position", "double-tongue",
             "triple-tongue", "heel", "toe", "string", "fret", "harmonic"}
HARMONY_KINDS = {"major", "minor", "augmented", "diminished", "dominant", "major-seventh", "minor-seventh",
                 "diminished-seventh", "half-diminished", "augmented-seventh", "major-minor", "major-sixth",
                 "minor-sixth", "dominant-ninth", "major-ninth", "minor-ninth", "dominant-11th", "major-11th",
                 "minor-11th", "dominant-13th", "major-13th", "minor-13th", "suspended-second", "suspended-fourth",
                 "power", "none"}
# (degree-type, value, alter) the chord-symbol parser reads back
DEGREES = {("add", 13, 0), ("add", 11, 0), ("add", 9, 0), ("add", 2, 0), ("add", 4, 0), ("add", 11, 1), ("add", 13, -1),
           ("add", 9, 1), ("add", 9, -1), ("alter", 5, 1), ("alter", 5, -1), ("add", 7, 0)}
FIG_ACC = {"sharp", "flat", "natural", "double-sharp", "flat-flat", "cross", "backslash", "slash"}
DYN_LETTERS = set("pmfszrn")


def clef_ok(sign, line, octv):
    if sign in ("percussion", "TAB"):
        return True
    if sign == "G":
        return (line == 2 and -2 <= octv <= 2) or (line == 1 and octv == 0)
    if sign == "F":
        return (line == 4 and -2 <= octv <= 2) or (line in (3, 5) and octv == 0)
    if sign == "C":
        return 1 <= line <= 5 and octv == 0
    return False


class M:
    """One part's measure being read: what is found goes to .f (a Counter of 'G:category' ...)."""

    def __init__(self):
        self.f = collections.Counter()

    def add(self, cls, cat, n=1):
        self.f[cls + ":" + cat] += n


def span_open(st, kind):
    st["local"][kind] += 1


def span_close(st, m, kind):
    if st["local"][kind] > 0:
        st["local"][kind] -= 1
    elif st["open"][kind] > 0:
        st["open"][kind] -= 1
        m.add("C", kind + " with one end in another bar")


def appearance(el, m):
    n = sum(1 for a in el.attrib if APPEAR.match(a))
    if n:
        m.add("K", "position and appearance attributes on music elements", n)


def known_attrs(el, m, known, where):
    for a in el.attrib:
        if a not in known and not APPEAR.match(a):
            m.add("U", f"{where}@{a}")


def do_notations(no, note, m, st, is_rest, bar_rest, grace):
    appearance(no, m)
    if no.get("print-object") == "no" and note.get("print-object") != "no":
        m.add("S", "tuplet number and bracket hidden (notations print-object=no)")
    for c in no:
        t = c.tag
        appearance(c, m)
        if t == "tied":
            ty = c.get("type")
            if c.get("line-type") in ("dashed", "dotted"):
                m.add("G", "dashed tie")
            elif ty == "let-ring":
                m.add("X", "laissez-vibrer tie")
            elif ty not in ("start", "stop", "continue"):
                m.add("G", f"tie type {ty}")
            known_attrs(c, m, {"type", "number", "line-type"}, "tied")
        elif t == "slur":
            if c.get("line-type") in ("dashed", "dotted"):
                m.add("G", "dashed slur")
            if c.get("type") == "start":
                m.add("X", "slur")
            if c.get("type") in ("start", "stop"):
                st["slurs"].append((st["onset"], st["seq"], 0 if c.get("type") == "stop" else 1, c.get("number", "1"),
                                    note.findtext("voice") or "1", m))
            known_attrs(c, m, {"type", "number", "line-type"}, "slur")
        elif t == "tuplet":
            if c.get("type") == "start":
                st["tuplets"] += 1
                m.add("X", "tuplet")
                if st["tuplets"] > 1:
                    m.add("X", "nested tuplet")
            elif c.get("type") == "stop":
                st["tuplets"] -= 1
            for g in c:
                if g.tag not in ("tuplet-actual", "tuplet-normal"):
                    m.add("U", f"tuplet/{g.tag}")
            known_attrs(c, m, {"type", "number"}, "tuplet")
        elif t == "glissando":
            if c.get("type") == "start":
                m.add("X", "glissando")
                span_open(st, "glissando")
            else:
                span_close(st, m, "glissando")
        elif t == "slide":
            if c.get("type") == "start":
                m.add("G", "slide (portamento line)")
        elif t == "ornaments":
            tags = [o.tag for o in c]
            for o in c:
                appearance(o, m)
                ot = o.tag
                if ot == "tremolo":
                    ty = o.get("type", "single")
                    strokes = (o.text or "").strip()
                    if grace:
                        m.add("G", "tremolo on a grace note")
                    elif ty not in ("single", "start", "stop") or strokes not in ("1", "2", "3", "4"):
                        m.add("G", f"tremolo {ty} {strokes}")
                    elif ty == "single":
                        m.add("X", "tremolo on one note")
                    elif ty == "start":
                        m.add("X", "tremolo between two notes")
                elif ot == "accidental-mark":
                    if "turn" in tags:
                        m.add("X", "turn with accidental")
                    else:
                        m.add("G", "accidental on a trill or mordent")
                elif ot == "wavy-line":
                    if o.get("type") == "start":
                        m.add("X", "trill line (wavy line)")
                        span_open(st, "trill line")
                    elif o.get("type") == "stop":
                        span_close(st, m, "trill line")
                elif ot in ORNAMENTS:
                    if ot in ("mordent", "inverted-mordent") and (o.get("long") == "yes" or o.get("approach") or o.get("departure")):
                        m.add("G", "long or prefixed mordent")
                    else:
                        m.add("X", "ornament: " + ot)
                else:
                    m.add("G", "ornament: " + ot)
        elif t == "technical":
            fingers = 0
            for o in c:
                appearance(o, m)
                ot = o.tag
                if ot == "fingering":
                    fingers += 1
                    txt = (o.text or "").strip()
                    if txt not in ("1", "2", "3", "4", "5") or o.get("substitution") == "yes" or o.get("alternate") == "yes" or fingers > 1:
                        m.add("G", "fingering other than one of 1 to 5")
                    else:
                        m.add("X", "fingering")
                elif ot == "harmonic":
                    m.add("X", "harmonic")
                elif ot in TECHNICAL:
                    m.add("X", "technical: " + ot)
                else:
                    m.add("G", "technical mark: " + ot)
        elif t == "articulations":
            for o in c:
                appearance(o, m)
                ot = o.tag
                if ot not in ARTICULATIONS:
                    m.add("G", "articulation: " + ot + (" " + o.get("smufl", "") if ot == "other-articulation" else ""))
                    continue
                if ot == "breath-mark":
                    m.add("X", "breath mark")
                    if (o.text or "").strip() not in ("", "comma"):
                        m.add("S", "breath mark's shape (tick, upbow, salzedo)")
                elif ot == "caesura":
                    m.add("X", "caesura")
                    if (o.text or "").strip() not in ("", "normal"):
                        m.add("S", "caesura's shape")
                elif ot in ("staccato", "accent", "tenuto", "strong-accent", "staccatissimo"):
                    m.add("X", "articulation (staccato, accent, tenuto, marcato, staccatissimo)")
                else:
                    m.add("X", "articulation: " + ot)
        elif t == "fermata":
            shape = (c.text or "").strip()
            if bar_rest and shape in ("", "normal", "angled", "square"):
                m.add("X", "fermata on a whole-bar rest")
            elif shape not in ("", "normal", "angled", "square"):
                m.add("G", "fermata shape " + shape)
            else:
                m.add("X", "fermata")
        elif t == "arpeggiate":
            if c.get("direction"):
                m.add("G", "arpeggio with an arrow (up/down)")
            else:
                m.add("X", "arpeggio")
        elif t == "non-arpeggiate":
            if c.get("type") != "top":  # once a chord
                m.add("G", "non-arpeggiate bracket")
        elif t == "dynamics":
            m.add("X", "dynamic")
        elif t == "accidental-mark":
            m.add("G", "accidental mark over a note")
        elif t == "other-notation":
            m.add("G", "SMuFL symbol on a note: " + c.get("smufl", "?"))
        else:
            m.add("U", "notations/" + t)


def do_note(n, m, st):
    appearance(n, m)
    is_rest = n.find("rest") is not None
    rest = n.find("rest")
    bar_rest = is_rest and rest.get("measure") == "yes"
    grace = n.find("grace")
    chord = n.find("chord") is not None
    hidden = n.get("print-object") == "no"
    staff = int(n.findtext("staff") or 1)
    voice = n.findtext("voice") or "1"
    for a in n.attrib:
        if a in ("dynamics", "end-dynamics", "attack", "release", "pizzicato", "time-only"):
            m.add("S", "playback attribute on a note (" + a + ")")
        elif a not in ("print-object", "print-spacing", "print-dot", "print-lyric", "print-leger") and not APPEAR.match(a):
            m.add("U", "note@" + a)
    if hidden:
        if is_rest:
            m.add("X", "hidden rest (written as s)")
        else:
            m.add("G", "hidden note (print-object=no)")
    if not chord:
        st["voices"][voice][staff] += 1
        m.add("X", "note or rest")
    head = None
    cue_el = False
    small = n.find("cue") is not None or (n.find("type") is not None and n.find("type").get("size") is not None)
    st["seq"] += 1
    if not chord:
        st["onset"] = st["now"]
    # ties, to be matched after the part is read: (onset, seq, pitch, stops, starts, end, measure)
    p = n.find("pitch")
    if p is not None:
        kinds = {x.get("type") for x in n.findall("tie")} | {x.get("type") for x in n.findall("notations/tied")}
        if kinds & {"start", "stop"}:
            d = n.findtext("duration")
            dur = F(int(float(d)), st["div"]) if d and grace is None else F(0)
            onset = st["onset"]
            st["ties"].append((onset, st["seq"], (p.findtext("step"), p.findtext("alter") or "0", p.findtext("octave")),
                               "stop" in kinds, "start" in kinds, onset + dur, m))
    # the length against the value written
    ty = n.findtext("type")
    if ty in TYPEQ and grace is None and not bar_rest and n.find("duration") is not None:
        want = TYPEQ[ty] * (2 - F(1, 2 ** len(n.findall("dot"))))
        tm = n.find("time-modification")
        if tm is not None:
            want = want * int(tm.findtext("normal-notes")) / int(tm.findtext("actual-notes"))
        got = F(int(float(n.findtext("duration"))), st["div"])
        trem = n.find("notations/ornaments/tremolo")
        if got != want and not (trem is not None and trem.get("type") in ("start", "stop")):
            m.add("G", "note whose length is not its written value (a local time signature, MuseScore's way)")
    for c in n:
        t = c.tag
        if t in ("chord", "duration", "tie", "voice", "staff", "dot", "footnote", "level", "play", "listen"):
            continue
        if t == "grace":
            m.add("X", "grace note" + (", slashed" if c.get("slash") == "yes" else ""))
            if c.get("steal-time-previous"):
                m.add("X", "grace note after its note")
            if is_rest:
                m.add("G", "grace rest")
            known_attrs(c, m, {"slash", "steal-time-previous", "steal-time-following", "make-time"}, "grace")
        elif t == "cue":
            cue_el = True
            m.add("X", "cue note (<cue/>: small and not played)")
        elif t == "pitch":
            a = c.findtext("alter")
            if a:
                try:
                    av = float(a)
                except ValueError:
                    av = 99
                if av != int(av) or abs(av) > 2:
                    m.add("G", "microtone or triple accidental")
        elif t == "unpitched":
            if st["clef"].get(staff, ("G",))[0] == "percussion":
                m.add("X", "unpitched note under a percussion clef")
            else:
                m.add("G", "unpitched note outside a percussion clef")
        elif t == "rest":
            if bar_rest:
                m.add("X", "whole-bar rest")
                own = st["times"].get(str(staff), st["times"].get("all"))
                if own and n.find("duration") is not None and F(int(float(n.findtext("duration"))), st["div"]) != own[0] * 4:
                    m.add("Z", "bar rest not its time's length")
            if c.find("display-step") is not None:
                m.add("S", "rest placed at a height (display-step)")
        elif t == "instrument":
            m.add("S", "note names its instrument (<instrument>)")
        elif t == "type":
            if (c.text or "").strip() not in NOTE_TYPES:
                m.add("G", "note value " + (c.text or "").strip())
            sz = c.get("size")
            if sz == "cue":
                m.add("X", "small (cue-size) note")
            elif sz:
                m.add("S", "note size " + sz)
        elif t == "accidental":
            v = (c.text or "").strip()
            if v in ("sharp", "flat", "natural", "double-sharp", "flat-flat"):
                pass
            elif v in ("natural-sharp", "natural-flat", "sharp-sharp"):
                m.add("S", "accidental drawn as " + v)
            else:
                m.add("G", "accidental sign " + v)
            if c.get("bracket") == "yes":
                m.add("X", "accidental in square brackets (editorial)")
            if c.get("parentheses") == "yes":
                m.add("X", "accidental in parentheses")
            known_attrs(c, m, {"cautionary", "editorial", "parentheses", "bracket", "size"}, "accidental")
        elif t == "time-modification":
            pass
        elif t == "stem":
            v = (c.text or "").strip()
            if v in ("none", "double"):
                m.add("S", "stem " + v)
        elif t == "notehead":
            v = (c.text or "").strip()
            head = v
            if c.get("parentheses") == "yes":
                m.add("G", "notehead in parentheses")
            if v == "none":
                m.add("X", "headless note (notehead none)")
            elif v == "normal":
                ty = n.findtext("type") or ""
                natural = "no" if ty in ("half", "whole", "breve", "long", "maxima") else "yes"
                if c.get("filled") and c.get("filled") != natural:
                    m.add("X", "notehead filled or hollow against its value")
            elif v in HEADS:
                m.add("X", "notehead shape")
                if c.get("filled"):
                    m.add("S", "shaped notehead's fill said")
            else:
                m.add("G", "notehead shape " + v + (" " + c.get("smufl", "") if v == "other" else ""))
        elif t == "notehead-text":
            m.add("G", "text in a notehead")
        elif t == "beam":
            m.add("K", "beams as engraved (the compiler beams by the beat, or by [ ])", 0)
            st["beams"] += 1
        elif t == "notations":
            do_notations(c, n, m, st, is_rest, bar_rest, grace is not None)
        elif t == "lyric":
            appearance(c, m)
            if c.get("number", "1") not in st["verses"] and (c.findtext("syllabic") or "") in ("middle", "end"):
                m.add("C", "word carried over the barline (the bar's first syllable is a middle or an end)")
            st["verses"].add(c.get("number", "1"))
            m.add("X", "lyric syllable")
            if is_rest:
                m.add("G", "lyric on a rest")
            elif grace is not None:
                m.add("G", "lyric on a grace note")
            if c.get("time-only"):
                m.add("G", "lyric sung on one pass only (time-only)")
            if c.get("print-object") == "no":
                m.add("S", "hidden lyric")
            for g in c:
                if g.tag in ("humming", "laughing"):
                    m.add("G", "lyric: " + g.tag)
                elif g.tag == "elision":
                    m.add("X", "lyric elision")
                elif g.tag == "extend":
                    m.add("X", "lyric extender")
                elif g.tag not in ("syllabic", "text", "end-line", "end-paragraph", "footnote", "level"):
                    m.add("U", "lyric/" + g.tag)
        else:
            m.add("U", "note/" + t)
    # a chord's notes: one staff, one head
    if chord:
        if st["chord_staff"] is not None and staff != st["chord_staff"]:
            m.add("G", "chord with notes on two staves")
            st["chord_staff"] = None  # once a chord
        if st["chord_head"] != "MIXED" and (head or "") != st["chord_head"]:
            if {head or "", st["chord_head"]} - {"", "normal", "diamond"}:
                m.add("G", "chord with mixed noteheads")
            st["chord_head"] = "MIXED"
        if st["chord_small"] is not None and small != st["chord_small"]:
            m.add("G", "chord with a small note among full-size ones")
            st["chord_small"] = None
    else:
        st["chord_staff"] = staff
        st["chord_head"] = head or ""
        st["chord_small"] = small
    return is_rest, grace is not None, chord


def do_direction(d, m, st):
    appearance(d, m)
    for a in d.attrib:
        if a in ("system", "directive"):
            m.add("K", "direction's system attribute", 1)
        elif not APPEAR.match(a):
            m.add("U", "direction@" + a)
    for c in d:
        t = c.tag
        if t == "direction-type":
            for x in c:
                appearance(x, m)
                xt = x.tag
                if xt in ("dynamics", "wedge") and d.get("placement") == "above" and x.get("type") != "stop":
                    m.add("S", "dynamic or hairpin above the staff (fmn writes them below)")
                if xt == "words":
                    m.add("X", "words")
                elif xt == "dynamics":
                    for dy in x:
                        if dy.tag == "other-dynamics":
                            txt = (dy.text or "").strip()
                            m.add("X", "dynamic" if txt and set(txt) <= DYN_LETTERS else "words")
                        else:
                            m.add("X", "dynamic")
                elif xt == "wedge":
                    ty = x.get("type")
                    if x.get("niente") == "yes":
                        m.add("G", "hairpin from or to nothing (niente)")
                    if ty in ("crescendo", "diminuendo"):
                        m.add("X", "hairpin")
                        span_open(st, "hairpin")
                    elif ty == "stop":
                        span_close(st, m, "hairpin")
                    elif ty != "continue":
                        m.add("G", f"wedge type {ty}")
                elif xt == "dashes":
                    if x.get("type") == "start":
                        m.add("X", "line of dashes (cresc. - - -)")
                        span_open(st, "dashes")
                    elif x.get("type") == "stop":
                        span_close(st, m, "dashes")
                elif xt == "bracket":
                    if x.get("type") == "start":
                        m.add("G", "bracket line over the staff (text line, not dashes)")
                        span_open(st, "bracket line")
                    elif x.get("type") == "stop":
                        span_close(st, m, "bracket line")
                elif xt == "pedal":
                    ty = x.get("type")
                    if ty in ("start", "stop", "change"):
                        m.add("X", "pedal")
                        if x.get("line") == "yes":
                            m.add("S", "pedal drawn as a line, not Ped. and star")
                    elif ty in ("discontinue", "resume"):
                        m.add("X", "pedal mark left open or taken up again (discontinue/resume)")
                    elif ty == "continue":
                        m.add("G", "pedal mark left open or taken up again (discontinue/resume)")
                    else:
                        m.add("G", f"pedal type {ty}")
                elif xt == "metronome":
                    pm = (x.findtext("per-minute") or "").strip()
                    if x.find("beat-unit") is None or len(x.findall("beat-unit")) != 1 or not re.fullmatch(r"\d+(\.\d+)?", pm):
                        m.add("G", "metronome mark without a plain number (ca. 72, note = note)")
                    else:
                        m.add("X", "metronome mark")
                elif xt == "octave-shift":
                    ty = x.get("type")
                    if x.get("size", "8") not in ("8", "15") or ty not in ("up", "down", "stop", "continue"):
                        m.add("G", "ottava of 22 or unknown type")
                    elif ty in ("up", "down"):
                        m.add("X", "ottava line")
                        span_open(st, "ottava")
                    elif ty == "stop":
                        span_close(st, m, "ottava")
                elif xt == "rehearsal":
                    m.add("X", "rehearsal mark")
                elif xt in ("segno", "coda"):
                    m.add("X", "segno or coda sign")
                elif xt == "symbol" and (x.text or "").strip() in ("segno", "coda"):
                    m.add("K", "segno or coda said twice (Dorico's <symbol> beside the sign)")
                elif xt == "other-direction":
                    m.add("G", "SMuFL symbol as a direction: " + x.get("smufl", (x.text or "?").strip()[:20]))
                else:
                    m.add("G", "direction: " + xt)
        elif t == "offset":
            m.add("S", "direction's offset from its place in the bar")
        elif t == "sound":
            do_sound(c, m)
        elif t not in ("voice", "staff", "footnote", "level", "listening"):
            m.add("U", "direction/" + t)


def do_sound(s, m):
    for a, v in s.attrib.items():
        if a in ("tempo",):
            m.add("X", "tempo for playing (<sound tempo>)")
        elif a in ("dacapo", "dalsegno", "fine", "tocoda", "segno", "coda"):
            m.add("X", "jump (D.C., D.S., Fine, To Coda, segno, coda)")
            if v in ("varsegno", "codab", "varcoda") or (a in ("segno", "dalsegno", "coda", "tocoda") and re.search(r"[2-9]$", v)):
                m.add("G", "second segno or coda (variant sign)")
        elif a in ("forward-repeat", "time-only"):
            m.add("G", "sound " + a)
        elif a in ("dynamics", "damper-pedal", "soft-pedal", "sostenuto-pedal", "pizzicato", "elevation", "pan", "divisions"):
            m.add("S", "playback hint (<sound " + a + ">)")
        elif not APPEAR.match(a):
            m.add("U", "sound@" + a)
    for c in s:
        if c.tag == "instrument-change":
            m.add("G", "instrument change inside the piece")
        elif c.tag in ("play", "midi-instrument", "midi-device", "offset", "swing"):
            m.add("S", "playback hint (<sound>/" + c.tag + ")")
        else:
            m.add("U", "sound/" + c.tag)


def do_barline(b, m, st):
    appearance(b, m)
    loc = b.get("location", "right")
    style = (b.findtext("bar-style") or "").strip() or None
    rep = b.find("repeat")
    if loc == "middle":
        m.add("G", "barline inside a bar (" + (style or "?") + ")")
        return
    if b.find("fermata") is not None:
        m.add("G", "fermata over a barline")
    for t in ("segno", "coda", "wavy-line"):
        if b.find(t) is not None:
            m.add("G", t + " on a barline")
    if rep is not None:
        d = rep.get("direction")
        if (d, loc) not in (("backward", "right"), ("forward", "left")):
            m.add("G", "repeat sign on the wrong side of the bar")
        else:
            m.add("X", "repeat barline")
        if rep.get("winged") not in (None, "none"):
            m.add("G", "winged repeat")
        if rep.get("times"):
            m.add("S", "repeat's times said (the compiler derives it from the endings)")
        if style not in (None, "light-heavy", "heavy-light", "regular"):
            m.add("S", "repeat barline's own style " + str(style))
    elif style in (None, "regular"):
        pass
    elif loc == "right" and style == "light-heavy":
        m.add("X", "final barline")
    elif loc == "right" and style == "light-light":
        m.add("X", "double barline")
    elif style == "none":
        m.add("G", "invisible barline (bar-style none)")
    else:
        m.add("G", f"barline style {style}" + (" at the bar's left" if loc == "left" else ""))
    for e in b.findall("ending"):
        ty = e.get("type")
        nums = re.split(r"[,\s]+", (e.get("number") or "").strip())
        if not nums or any(not re.fullmatch(r"[1-9]\d*", x) for x in nums):
            m.add("G", "ending whose numbers are not plain (" + (e.get("number") or "") + ")")
        elif (ty == "start") != (loc == "left"):
            m.add("G", "ending that starts or stops inside a bar's wrong side")
        else:
            m.add("X", "ending (volta)")
        if ty == "stop" and rep is None:
            m.add("S", "ending closed with a hook though no repeat follows")
        if e.get("print-object") == "no":
            m.add("S", "hidden ending bracket")
    for c in b:
        if c.tag not in ("bar-style", "repeat", "ending", "fermata", "segno", "coda", "wavy-line", "footnote", "level"):
            m.add("U", "barline/" + c.tag)


def do_attributes(a, m, st, first, t):
    for c in a:
        tag = c.tag
        appearance(c, m)
        if tag == "divisions":
            st["div"] = int(c.text)
        elif tag == "key":
            if c.find("key-step") is not None:
                m.add("G", "key signature that is not a circle-of-fifths one")
            else:
                try:
                    fi = int(c.findtext("fifths"))
                except (TypeError, ValueError):
                    fi = 99
                if not -7 <= fi <= 7:
                    m.add("G", "key signature beyond seven sharps or flats")
                mode = (c.findtext("mode") or "").strip()
                if mode not in ("", "major", "minor", "none"):
                    m.add("S", "key's mode " + mode)
                m.add("X", "key change inside a bar" if t > 0 else "key signature")
            if c.get("print-object") == "no":
                m.add("S", "hidden key signature")
        elif tag == "time":
            beats, types = c.findall("beats"), c.findall("beat-type")
            sym = c.get("symbol")
            if c.find("senza-misura") is not None:
                m.add("X", "no time signature (senza misura)")
                st["time"] = None
            elif len(beats) != 1 or len(types) != 1 or c.find("interchangeable") is not None:
                m.add("G", "time signature of several fractions or interchangeable")
                st["time"] = None
            elif not re.fullmatch(r"\d+(\+\d+)*", (beats[0].text or "").strip()):
                m.add("G", "time signature " + (beats[0].text or ""))
                st["time"] = None
            else:
                if sym not in (None, "common", "cut", "normal"):
                    m.add("G", "time signature symbol " + sym)
                elif "+" in beats[0].text:
                    m.add("X", "time signature as a sum")
                st["time"] = F(sum(int(x) for x in beats[0].text.split("+")), int(types[0].text))
                st["times"][c.get("number", "all")] = (st["time"], beats[0].text.strip() + "/" + types[0].text.strip())
                if c.get("number") is None:
                    st["times"] = {"all": st["times"]["all"]}
                if t > 0:
                    m.add("G", "time signature change inside a bar")
                else:
                    m.add("X", "time signature")
            if c.get("print-object") == "no":
                m.add("S", "hidden time signature")
        elif tag == "staves":
            if not first and int(c.text) != st["staves"]:
                m.add("G", "number of staves changes inside the piece")
            st["staves"] = int(c.text)
        elif tag == "clef":
            sign = (c.findtext("sign") or "").strip()
            try:
                line = int(c.findtext("line") or {"G": 2, "F": 4, "C": 3}.get(sign, 0))
                octv = int(c.findtext("clef-octave-change") or 0)
            except ValueError:
                line, octv = -1, 0
            st["clef"][int(c.get("number", "1"))] = (sign, line, octv)
            if not clef_ok(sign, line, octv):
                m.add("G", f"clef {sign}{line}" + (f"{octv:+d}" if octv else ""))
            elif t > 0 and not st["at_end"]:
                m.add("X", "clef change inside a bar")
            else:
                m.add("X", "clef")
            if c.get("print-object") == "no":
                m.add("S", "hidden clef")
            if sign == "TAB":
                m.add("X", "tablature staff")
        elif tag == "staff-details":
            kids = {k.tag for k in c}
            lines = (c.get("number", "1"), c.findtext("staff-lines") or "5")
            changed = st["lines"].get(lines[0], "5") != lines[1]
            st["lines"][lines[0]] = lines[1]
            if first:
                m.add("K", "staff details in the first bar (the header's)")
            elif changed or kids & {"staff-tuning", "capo", "staff-type"}:
                m.add("G", "staff's lines or tuning change inside the piece")
            else:
                m.add("K", "staff hidden or resized (layout)")
        elif tag == "transpose":
            tr = (c.findtext("diatonic"), c.findtext("chromatic"), c.findtext("octave-change"))
            changed = tr != st.get("transpose")
            st["transpose"] = tr
            if not first and changed:
                m.add("G", "transposition changes inside the piece")
            elif not first:
                pass
            else:
                m.add("X", "transposing part")
        elif tag == "measure-style":
            for k in c:
                if k.tag == "multiple-rest":
                    m.add("K", "multi-measure rest (a layout of whole-bar rests)")
                else:
                    m.add("G", "measure style: " + k.tag)
        elif tag in ("part-symbol", "instruments", "directive", "for-part", "footnote", "level"):
            m.add("K", "attributes/" + tag)
        else:
            m.add("U", "attributes/" + tag)


def do_harmony(h, m):
    appearance(h, m)
    kind = (h.findtext("kind") or "").strip()
    ok = kind in HARMONY_KINDS and (h.find("root") is not None or kind == "none")
    for d in h.findall("degree"):
        try:
            key = (d.findtext("degree-type"), int(d.findtext("degree-value")), int(float(d.findtext("degree-alter") or 0)))
        except (TypeError, ValueError):
            key = None
        if key not in DEGREES:
            ok = False
    for bad in ("function", "numeral", "inversion"):
        if h.find(bad) is not None:
            ok = False
    if h.find("frame") is not None:
        m.add("G", "chord diagram (fretboard frame)")
    if h.find("offset") is not None:
        m.add("S", "chord symbol's offset")
    m.add("X", "chord symbol") if ok else m.add("G", "chord symbol outside the kinds fmn reads (" + kind + ")")


def do_figured(fb, m):
    m.add("X", "figured bass")
    for fig in fb.findall("figure"):
        for k in fig:
            if k.tag in ("prefix", "suffix") and (k.text or "").strip() not in FIG_ACC:
                m.add("G", "figured bass sign " + (k.text or "").strip())
            elif k.tag == "extend" and k.get("type") not in (None, "continue"):
                m.add("S", "figured bass extender's start or stop")
    if fb.get("parentheses") == "yes":
        m.add("G", "figured bass in parentheses")


def scan(path):
    root = mxlio.read_root(path)
    if root is None:
        return None
    name = mxlio.short(path)
    parts = root.findall("part")
    out = []  # (part index, measure index, measure number, {feature: n})
    in_force, by_mi, rows = collections.defaultdict(set), collections.defaultdict(list), []
    for pi, part in enumerate(parts):
        st = {"div": 1, "clef": {}, "time": None, "staves": 1, "tuplets": 0, "open": collections.Counter(),
              "chord_staff": None, "chord_head": "", "chord_small": None, "voices": None, "verses": None, "beams": 0,
              "at_end": False, "lines": {}, "slurs": [], "ties": [], "seq": 0, "now": F(0), "last": F(0), "onset": F(0), "times": {}, "local": collections.Counter()}
        ms = []
        start = F(0)
        for mi, me in enumerate(part.findall("measure")):
            m = M()
            # what the bar comes into with open (the fmn of the bar must say it)
            st["local"] = collections.Counter()
            st["tuplets"] = 0
            st["voices"] = collections.defaultdict(collections.Counter)
            st["verses"] = set()
            st["chord_staff"], st["chord_head"] = None, ""
            for a in me.attrib:
                if a == "implicit":
                    if me.get(a) == "yes":
                        m.add("X", "pickup or other implicit bar")
                elif a in ("width", "number", "id", "text", "non-controlling"):
                    if a == "width":
                        m.add("K", "measure width")
                else:
                    m.add("U", "measure@" + a)
            # the bar's length as its notes reach
            t = reach = last_dur = F(0)
            div = st["div"]
            for el in me:
                if el.tag == "attributes" and el.find("divisions") is not None:
                    div = int(el.find("divisions").text)
                elif el.tag in ("backup", "forward"):
                    d = F(int(float(el.findtext("duration"))), div)
                    t += d if el.tag == "forward" else -d
                elif el.tag == "note" and el.find("chord") is None and el.find("grace") is None:
                    d = el.findtext("duration")
                    t += F(int(float(d)), div) if d else 0
                reach = max(reach, t)
            length = reach
            t = F(0)
            for el in me:
                tag = el.tag
                st["at_end"] = length > 0 and t >= length
                st["now"] = start + t
                if tag == "note":
                    is_rest, grace, chord = do_note(el, m, st)
                    if not chord and not grace:
                        d = el.findtext("duration")
                        st["last"] = start + t
                        t += F(int(float(d)), st["div"]) if d else 0
                elif tag == "backup":
                    t -= F(int(float(el.findtext("duration"))), st["div"])
                elif tag == "forward":
                    t += F(int(float(el.findtext("duration"))), st["div"])
                    m.add("X", "time with nothing written (<forward>, written as s)")
                elif tag == "direction":
                    do_direction(el, m, st)
                elif tag == "attributes":
                    do_attributes(el, m, st, mi == 0, t)
                elif tag == "barline":
                    do_barline(el, m, st)
                elif tag == "harmony":
                    do_harmony(el, m)
                elif tag == "figured-bass":
                    do_figured(el, m)
                elif tag == "print":
                    m.add("K", "<print> (system and page breaks, layout)")
                elif tag == "sound":
                    do_sound(el, m)
                elif tag in ("bookmark", "link", "grouping", "listening"):
                    m.add("K", "measure/" + tag)
                else:
                    m.add("U", "measure/" + tag)
            # the voices of each staff: fmn has four a staff
            home = collections.Counter()
            for v, staves in st["voices"].items():
                home[staves.most_common(1)[0][0]] += 1
                if len(staves) > 1:
                    m.add("X", "cross-staff voice (notes drawn on the other staff)")
            if any(n > 4 for n in home.values()):
                m.add("G", "more than four voices on a staff")
            if len(home) > 1 and len(set(home.values())) > 1:
                m.add("X", "staves with different numbers of voices")
            if any(n > 1 for n in home.values()):
                m.add("X", "two or more voices on a staff")
            if len(st["verses"]) > 1:
                m.add("X", "two or more verses")
            if any(not re.fullmatch(r"\d+", v) for v in st["verses"]):
                m.add("S", "verse named, not numbered")
            if st["time"] is not None and length > 0 and me.get("implicit") != "yes" and length != st["time"] * 4:
                m.add("X", "bar longer or shorter than its time, not marked implicit")
            for kind, n in st["local"].items():
                if n > 0:
                    st["open"][kind] += n
                    m.add("C", kind + " with one end in another bar", n)
            if st["tuplets"] > 0:
                m.add("G", "tuplet across a barline")
            ms.append((pi, mi, me.get("number"), m))
            in_force[mi] |= set(st["times"].values())
            by_mi[mi].append(m)
            start += length
        # slurs: fmn's `)` ends its voice's innermost open slur, or with none open there the one opened
        # last in another voice; a slur the rule would pair otherwise cannot be written
        slurs, opened, early = [], {}, {}
        for now, seq, typ, num, voice, m in sorted(st["slurs"], key=lambda e: e[1]):
            if typ == 1:
                if num in early and early[num][0] >= now:
                    t1, v1, m1 = early.pop(num)  # its stop came first in the file (another voice's)
                    slurs.append((now, voice, t1, v1, m1))
                else:
                    opened[num] = (now, voice, m)
            elif num in opened:
                t0, v0, m0 = opened.pop(num)
                slurs.append((t0, v0, now, voice, m))
                if m0 is not m:
                    m0.add("C", "slur with one end in another bar")
                    m.add("C", "slur with one end in another bar")
            else:
                early[num] = (now, voice, m)
        starts, stops = collections.defaultdict(list), collections.defaultdict(list)
        for i, (t0, v0, t1, v1, m) in enumerate(slurs):
            if t1 > t0:  # (a grace note's slur to its note is no length: nothing to mispair)
                starts[t0].append(i)
                stops[(t1, v1)].append(i)
        live = set()
        for now in sorted(set(starts) | {k[0] for k in stops}):
            for (t1, v1), batch in stops.items():
                if t1 != now:
                    continue
                # what that many `)` on the note would end: its own voice's, innermost first, then the
                # slurs of other voices, the last opened first (slurs opened on one note are equals)
                want, pool = sorted(slurs[i][0] for i in batch), set(live)
                got = []
                for _ in batch:
                    own = [i for i in pool if slurs[i][1] == v1]
                    pick = max(own or pool, key=lambda i: slurs[i][0], default=None)
                    if pick is None:
                        break
                    got.append(slurs[pick][0])
                    pool.discard(pick)
                m = slurs[batch[0]][4]
                if sorted(got) != want:
                    m.add("X", "slur that overlaps another or passes between voices (a named slur)")
                elif any(slurs[i][1] != v1 for i in batch):
                    m.add("X", "slur from one voice to another")
                live -= set(batch)
            live |= set(starts.get(now, ()))
        # ties: every start lands on a note of its pitch that begins where it ends, every stop has its start
        pending = collections.defaultdict(list)
        for onset, seq, pitch, stops, starts, end, m in sorted(st["ties"], key=lambda e: e[:2]):
            if stops:
                # (where the tied note ends, or later: a tie held over other notes is fmn's `~~`)
                hit = max((x for x in pending[pitch] if x[0] <= onset), key=lambda x: x[0], default=None)
                if hit:
                    pending[pitch].remove(hit)
                    if hit[1] is not m:
                        hit[1].add("C", "tie with one end in another bar")
                        m.add("C", "tie with one end in another bar")
                else:
                    m.add("G", "tie that arrives from no note (as into a second ending)")
            if starts:
                pending[pitch].append((end, m))
        for pitch, left in pending.items():
            for end, m in left:
                m.add("G", "tie that lands on no note (as before a repeat or ending)")
        rows += ms
    for mi, times in in_force.items():
        if len({t[0] for t in times}) > 1:
            for m in by_mi[mi]:
                # each part's bar is its own length, as fmn's own time compiles; what is left is a
                # whole bar's rest stretched to another part's bar
                # (a whole bar's rest stretched to another part's bar is the export's slip: read as R
                # in its own time, by the user's decision; counted, not locked)
                if "Z:bar rest not its time's length" in m.f:
                    m.add("X", "local time: a whole bar's rest stretched by the export, read as R in its own time")
                m.add("X", "parts or staves in times of different lengths, each bar its own length")
        elif len(times) > 1:
            for m in by_mi[mi]:
                m.add("X", "parts or staves in different times of one length (3/4 over 6/8)")
    # outside local times a length that is not its value's is written as a share of it (/8*2/3)
    for _, _, _, m in rows:
        for k in [k for k in m.f if k.startswith("G:note whose length")]:
            m.f["X:note whose length is a share of its written value"] = m.f.pop(k)
    for pi_, mi_, num_, m in rows:
        m.f.pop("Z:bar rest not its time's length", None)
        out.append((pi_, mi_, num_, dict(m.f)))
    return name, len(parts), out


def main():
    corpus, out_path = sys.argv[1], sys.argv[2]
    files = mxlio.files_of(corpus)
    scores = []
    with Pool(8) as pool:
        for r in pool.imap_unordered(scan, files, chunksize=8):
            if r is not None:
                scores.append(r)
    scores.sort()
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(scores, f)
    print(corpus, len(scores), "scores,", sum(len(s[2]) for s in scores), "part-measures")


if __name__ == "__main__":
    main()
