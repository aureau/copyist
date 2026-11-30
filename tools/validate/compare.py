"""Compare MusicXML files with what came back from a round trip (trip.py), fact by fact:

  python -I tools/validate/compare.py IN_FOLDER BACK_FOLDER [--kind KIND] [--all] [--only NAME]

A fact is one thing a score says in one bar of one part: a note (its staff, start, pitch as
spelled and length), its voice, its written type and dots, a tie, a tuplet's ratio and its
bracket's ends, an accidental shown, a beam, a rest, a time, key or clef, a dynamic, a hairpin
(from where to where), a slur, words, a line of dashes, an ottava, a tempo, a pedal mark, a chord
symbol, an articulation, an ornament, a fingering, a syllable, a barline, an ending, a jump.
Each file's facts are counted in both; what the first has and the second has not is `lost`, the
reverse `new`. Prints a table by kind (facts, lost, new, files) and, per kind, the first findings
(`--all`: every one; `--kind K`: of that kind alone; `--only NAME`: one file)."""
import collections, glob, os, sys
from fractions import Fraction as F

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mx  # noqa: E402

NOTE_MARKS = ("articulations", "ornaments", "technical")


def show(v):
    if isinstance(v, tuple):
        return "(" + " ".join(show(x) for x in v) + ")"
    return str(v)


def pname(p):
    if p is None:
        return "rest"
    if p[0] == "X":
        return f"x{p[1]}{p[2]}"
    return p[0] + {0: "", 1: "#", -1: "b", 2: "##", -2: "bb"}.get(p[1], str(p[1])) + str(p[2])


def pair_as_written(events):
    """Starts and stops paired by number in the order written (how a reading program takes
    them, and how MuseScore numbers what it writes): a stop closes the start of its number
    written last before it; one written before any start waits for the next start of its number."""
    open_, waiting = collections.defaultdict(list), collections.defaultdict(list)
    spans, loose = [], []
    for e in sorted(events, key=lambda e: e[2]):
        n = e[3]
        if e[4] == "stop":
            if open_[n]:
                spans.append((open_[n].pop(), e))
            else:
                waiting[n].append(e)
        elif waiting[n]:
            spans.append((e, waiting[n].pop(0)))
        else:
            open_[n].append(e)
    for es in open_.values():
        spans += [(e, None) for e in es]
    for es in waiting.values():
        loose += es
    return spans, loose


def pair(events):
    """Starts and stops paired by number in time order: `events` is (bar, at, k, number, what,
    payload); gives (start event, stop event or None) and the stops that close nothing."""
    moments = collections.defaultdict(list)
    for e in events:
        moments[(e[0], e[1])].append(e)
    open_ = collections.defaultdict(list)
    spans, loose = [], []
    for m in sorted(moments):
        here = sorted(moments[m], key=lambda e: e[2])
        done, late = set(), []
        for i, e in enumerate(here):
            if i in done:
                continue
            n = e[3]
            if e[4] == "stop":
                if open_[n]:
                    spans.append((open_[n].pop(), e))
                else:
                    late.append(e)
            else:
                if open_[n]:
                    j = next((j for j in range(i + 1, len(here)) if j not in done and here[j][4] == "stop"
                              and here[j][3] == n), None)
                    if j is not None:
                        done.add(j)
                        spans.append((open_[n].pop(), here[j]))
                open_[n].append(e)
        for e in late:
            if open_[e[3]]:
                spans.append((open_[e[3]].pop(), e))
            else:
                loose.append(e)
    for n, es in open_.items():
        spans += [(e, None) for e in es]
    return spans, loose


def facts(path, as_written=False):
    """{(part index, bar index, kind): Counter of facts}. Starts and stops are paired in time
    order, or with `as_written` in the order written."""
    root = mx.parse(path)
    out = collections.defaultdict(collections.Counter)
    lengths = {}

    def add(pi, bi, kind, *fact):
        out[(pi, bi, kind)][fact] += 1

    def place(pi, bi, at):
        """A mark at a bar's end stands at the next bar's start."""
        if at >= lengths[pi][bi] and bi + 1 < len(lengths[pi]):
            return bi + 1, F(0)
        return bi, at

    head = (root.findtext("movement-title") or root.findtext("work/work-title") or "",)
    add(0, 0, "title", *head)
    for c in root.findall("identification/creator"):
        add(0, 0, "creator", c.get("type"), (c.text or "").strip())
    for pi, sp in enumerate(root.findall("part-list/score-part")):
        add(pi, 0, "part name", (sp.findtext("part-name") or "").strip())
        for mi in sp.findall("midi-instrument"):
            add(pi, 0, "midi", mi.findtext("midi-channel"), mi.findtext("midi-program"), mi.findtext("midi-unpitched"))
    for pi, part in enumerate(root.findall("part")):
        bars = mx.bars_of(part)
        lengths[pi] = [b.length for b in bars]
        add(pi, 0, "bars", len(bars))
        spans = collections.defaultdict(list)   # kind -> events
        for bi, b in enumerate(bars):
            if b.implicit:
                add(pi, bi, "bar implicit", True)
            add(pi, bi, "bar length", b.length)
            last = None
            for e in b.events:
                el = e.el
                if e.tag == "attributes":
                    for k in el.findall("key"):
                        kb, ka = place(pi, bi, e.at)
                        add(pi, kb, "key", k.get("number") or "all", ka, k.findtext("fifths"))
                        add(pi, kb, "key mode", k.get("number") or "all", ka, k.findtext("mode"))
                    for t in el.findall("time"):
                        add(pi, bi, "time", t.get("number") or "all", tuple(x.text for x in t.findall("beats")),
                            tuple(x.text for x in t.findall("beat-type")), t.get("symbol"),
                            t.find("senza-misura") is not None)
                    for c in el.findall("clef"):
                        cb, ca = place(pi, bi, e.at)
                        line = c.findtext("line") if c.findtext("sign") in "GFC" else None
                        add(pi, cb, "clef", c.get("number") or "1", ca, c.findtext("sign"), line,
                            c.findtext("clef-octave-change") or "0")
                    if el.find("staves") is not None:
                        add(pi, bi, "staves", el.findtext("staves"))
                    for t in el.findall("transpose"):
                        add(pi, bi, "transpose", t.findtext("diatonic"), t.findtext("chromatic"),
                            t.findtext("octave-change") or "0")
                    for sd in el.findall("staff-details"):
                        add(pi, bi, "staff lines", sd.get("number") or "1", sd.findtext("staff-lines"),
                            tuple((t.findtext("tuning-step"), t.findtext("tuning-octave"))
                                  for t in sd.findall("staff-tuning")))
                elif e.tag == "note":
                    p = mx.pitch_of(el)
                    rest = el.find("rest")
                    hidden = el.get("print-object") == "no"
                    if rest is not None:
                        if not hidden:
                            whole = rest.get("measure") == "yes" or e.dur == b.length and e.at == 0
                            add(pi, bi, "rest", e.staff, e.at, e.dur if not whole else "bar")
                            add(pi, bi, "rest voice", e.staff, e.at, e.voice)
                        continue
                    name = pname(p)
                    here = (e.staff, e.at, name)
                    if e.grace:
                        g = el.find("grace")
                        add(pi, bi, "grace note", e.staff, e.at, name, el.findtext("type"))
                        add(pi, bi, "grace slash", e.staff, e.at, name, g.get("slash") == "yes")
                        if g.get("steal-time-previous"):
                            add(pi, bi, "grace after", e.staff, e.at, name)
                    else:
                        add(pi, bi, "note", e.staff, e.at, name, e.dur)
                        add(pi, bi, "note type", e.staff, e.at, name, el.findtext("type"), len(el.findall("dot")))
                    add(pi, bi, "voice", e.staff, e.at, name, e.voice)
                    if el.find("unpitched") is not None:
                        add(pi, bi, "unpitched", *here)
                        i = el.find("instrument")
                        add(pi, bi, "drum", *here, i.get("id") if i is not None else None)
                    tm = el.find("time-modification")
                    if tm is not None:
                        add(pi, bi, "tuplet ratio", *here, tm.findtext("actual-notes"), tm.findtext("normal-notes"))
                    a = el.find("accidental")
                    if a is not None:
                        add(pi, bi, "accidental", *here, a.text)
                        if a.get("parentheses") == "yes":
                            add(pi, bi, "accidental in parentheses", *here)
                    for t in el.findall("tie"):
                        add(pi, bi, "tie", *here, t.get("type"))
                    if el.findtext("stem"):
                        add(pi, bi, "stem", *here, el.findtext("stem"))
                    if el.findtext("notehead"):
                        add(pi, bi, "notehead", *here, el.findtext("notehead"))
                    if not e.chord:
                        add(pi, bi, "beam", e.staff, e.at, e.voice, e.grace,
                            tuple(x.text for x in el.findall("beam")))
                    for no in el.findall("notations"):
                        for c in no:
                            n = c.get("number") or "1"
                            if c.tag == "tied":
                                if c.get("type") == "let-ring":
                                    add(pi, bi, "let ring", *here)
                            elif c.tag == "slur":
                                spans["slur"].append((bi, e.at, (bi, e.k), n, c.get("type"), (e.staff, e.grace)))
                            elif c.tag == "tuplet":
                                add(pi, bi, "tuplet " + c.get("type"), e.staff, e.at, e.voice)
                            elif c.tag == "glissando":
                                spans["glissando"].append((bi, e.at, (bi, e.k), n, c.get("type"), (e.staff,)))
                            elif c.tag in NOTE_MARKS:
                                for m in c:
                                    if m.tag == "tremolo":
                                        add(pi, bi, "tremolo", e.staff, e.at, m.get("type") or "single", m.text)
                                    elif m.tag in ("fingering", "string", "fret"):
                                        add(pi, bi, m.tag, *here, m.text)
                                    elif m.tag == "harmonic":
                                        add(pi, bi, "harmonic", *here, tuple(x.tag for x in m))
                                    elif m.tag == "accidental-mark":
                                        add(pi, bi, "accidental-mark", e.staff, e.at, m.get("placement"), m.text)
                                    else:
                                        add(pi, bi, c.tag, e.staff, e.at, m.tag)
                            elif c.tag == "fermata":
                                add(pi, bi, "fermata", e.staff, e.at, c.get("type") or "upright", (c.text or "").strip())
                            elif c.tag == "arpeggiate":
                                add(pi, bi, "arpeggiate", *here)
                            elif c.tag == "dynamics":
                                for d in c:
                                    add(pi, bi, "dynamic", e.staff, e.at, d.text if d.tag == "other-dynamics" else d.tag)
                    for ly in el.findall("lyric"):
                        if ly.find("text") is None:
                            continue
                        v = ly.get("number") or "1"
                        text = "‿".join((t.text or "") for t in ly.findall("text"))
                        add(pi, bi, "syllable", e.at, v, text)
                        add(pi, bi, "syllabic", e.at, v, text, ly.findtext("syllabic"))
                        if ly.find("extend") is not None:
                            add(pi, bi, "lyric extend", e.at, v, text)
                        if ly.get("{http://www.w3.org/XML/1998/namespace}lang"):
                            add(pi, bi, "lyric language", e.at, v, ly.get("{http://www.w3.org/XML/1998/namespace}lang"))
                elif e.tag == "direction":
                    at = e.at
                    off = el.findtext("offset")
                    if off and b.divisions:
                        at += F(int(float(off)), b.divisions)
                    st = e.staff
                    here_bi = bi
                    bi, at = place(pi, bi, at)
                    for dt in el.findall("direction-type"):
                        for c in dt:
                            n = c.get("number") or "1"
                            if c.tag == "dynamics":
                                for d in c:
                                    add(pi, bi, "dynamic", st, at, d.text if d.tag == "other-dynamics" else d.tag)
                            elif c.tag == "wedge":
                                ty = c.get("type")
                                spans["hairpin"].append((bi, at, (here_bi, e.k), n, "stop" if ty == "stop" else "start", (st, ty)))
                            elif c.tag == "dashes":
                                spans["dashes"].append((bi, at, (here_bi, e.k), n, c.get("type"), (st,)))
                            elif c.tag == "octave-shift":
                                ty = c.get("type")
                                spans["ottava"].append((bi, at, (here_bi, e.k), n, "stop" if ty == "stop" else "start",
                                                        (st, ty, c.get("size") or "8")))
                            elif c.tag == "words":
                                add(pi, bi, "words", st, at, " ".join((c.text or "").split()))
                            elif c.tag == "rehearsal":
                                add(pi, bi, "rehearsal", at, (c.text or "").strip())
                            elif c.tag == "metronome":
                                add(pi, bi, "metronome", at, c.findtext("beat-unit"), c.find("beat-unit-dot") is not None,
                                    c.findtext("per-minute"))
                            elif c.tag == "pedal":
                                add(pi, bi, "pedal", st, at, c.get("type"))
                            elif c.tag in ("segno", "coda"):
                                add(pi, bi, c.tag, at)
                            else:
                                add(pi, bi, "direction " + c.tag, st, at)
                    s = el.find("sound")
                    if s is not None:
                        for k, v in sorted(s.attrib.items()):
                            if k == "tempo":
                                add(pi, bi, "sound tempo", at, str(F(v).limit_denominator(100)))
                            else:
                                add(pi, bi, "sound " + k, at, v)
                    bi = here_bi
                elif e.tag == "sound":
                    for k, v in sorted(el.attrib.items()):
                        if k == "tempo":
                            add(pi, bi, "sound tempo", e.at, str(F(v).limit_denominator(100)))
                        else:
                            add(pi, bi, "sound " + k, e.at, v)
                elif e.tag == "harmony":
                    add(pi, bi, "chord symbol", e.at, el.findtext("root/root-step"), el.findtext("root/root-alter") or "0",
                        el.findtext("kind"), el.findtext("bass/bass-step"), el.findtext("bass/bass-alter") or "0",
                        tuple((d.findtext("degree-value"), d.findtext("degree-alter"), d.findtext("degree-type"))
                              for d in el.findall("degree")))
                    k = el.find("kind")
                    add(pi, bi, "chord symbol text", e.at, k.get("text") if k is not None else None)
                elif e.tag == "figured-bass":
                    add(pi, bi, "figures", e.at, tuple((f.findtext("prefix"), f.findtext("figure-number"),
                                                        f.findtext("suffix"), f.find("extend") is not None)
                                                       for f in el.findall("figure")))
                elif e.tag == "barline":
                    loc = el.get("location") or "right"
                    if el.findtext("bar-style"):
                        add(pi, bi, "barline", loc, el.findtext("bar-style"))
                    r = el.find("repeat")
                    if r is not None:
                        add(pi, bi, "repeat", loc, r.get("direction"), r.get("times"))
                    en = el.find("ending")
                    if en is not None:
                        add(pi, bi, "ending", loc, en.get("number"), en.get("type"))
                elif e.tag == "print":
                    if el.get("new-system") == "yes" or el.get("new-page") == "yes":
                        add(pi, bi, "break", "page" if el.get("new-page") == "yes" else "system")
                elif e.tag == "forward":
                    pass
        for kind, evs in spans.items():
            ps, loose = (pair_as_written if as_written else pair)(evs)
            for a, z in ps:
                if z is None:
                    add(pi, a[0], kind + " never closed", a[1], *a[5])
                else:
                    add(pi, a[0], kind, a[1], *a[5], "to", z[0] - a[0], z[1])
            for z in loose:
                add(pi, z[0], kind + " stop alone", z[1])
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    opt = {a: sys.argv[i + 1] for i, a in enumerate(sys.argv) if a in ("--kind", "--only")}
    args = [a for a in args if a not in opt.values()]
    src, back = args[0], args[1]
    every = "--all" in sys.argv
    total, lost, new = collections.Counter(), collections.Counter(), collections.Counter()
    files = collections.defaultdict(set)
    lines = collections.defaultdict(list)
    n = 0
    for f in sorted(glob.glob(os.path.join(src, "*.musicxml"))):
        name = os.path.basename(f)
        if "--only" in opt and opt["--only"] not in name:
            continue
        g = os.path.join(back, name)
        if not os.path.exists(g):
            lines["no round trip"].append(name)
            continue
        n += 1
        try:
            a, b = facts(f), facts(g, True)
        except Exception as e:  # a file that does not parse
            lines["unreadable"].append(f"{name}: {e}")
            continue
        for key in sorted(set(a) | set(b)):
            pi, bi, kind = key
            ca, cb = a.get(key, collections.Counter()), b.get(key, collections.Counter())
            total[kind] += sum(ca.values())
            gone, come = ca - cb, cb - ca
            if gone or come:
                files[kind].add(name)
                lost[kind] += sum(gone.values())
                new[kind] += sum(come.values())
                lines[kind].append(f"{name} part {pi + 1} bar {bi + 1}: lost {[show(x) for x in gone.elements()]} "
                                   f"new {[show(x) for x in come.elements()]}")
    print(f"{n} files compared")
    print(f"{'kind':28} {'facts':>8} {'lost':>7} {'new':>7} {'files':>6}")
    for kind in sorted(set(total) | set(lost) | set(new)):
        print(f"{kind:28} {total[kind]:8} {lost[kind]:7} {new[kind]:7} {len(files[kind]):6}")
    for kind in sorted(lines):
        if "--kind" in opt and opt["--kind"] != kind:
            continue
        print(f"\n== {kind}: {len(lines[kind])}")
        for line in lines[kind] if every or "--kind" in opt else lines[kind][:6]:
            print("  " + line)


if __name__ == "__main__":
    main()
