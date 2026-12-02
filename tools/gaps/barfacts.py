"""A bar as a set of musical facts, for the clean-bar check (does hand-written fmn compile to the same music?).

python -I barfacts.py show CORPUS FILE BAR_INDEX            the bar's facts, every part (to write its fmn from)
python -I barfacts.py cmp CORPUS FILE BAR_INDEX OUT.musicxml [BAR_INDEX_IN_OUT]
                                                            the facts of the original against the compiled bar's
python -I barfacts.py all FILE                              every part-measure's facts: part-index TAB bar-index TAB fact (from 0)
python -I barfacts.py cmpfiles A B [--skip SKIP.tsv] [--loose]
                                                            two files part-measure by part-measure, as multisets of facts: each
                                                            differing part TAB bar with the facts only A has and only B has
                                                            (SKIP.tsv: part TAB bar pairs not to compare; --loose: without the
                                                            accidentals shown); exit 0 where none differ

CORPUS is catalogue, real or fixtures (the folders are in FM_CATALOGUE, FM_REAL, FM_FIXTURES) or a path.

A fact leaves out what the splice keeps or the compiler decides for itself (positions, stems, beams, voice
numbers, <sound>, placement); a hidden rest and a <forward> are both nothing.
"""
import collections, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fractions import Fraction as F
import xml.etree.ElementTree as ET
import mxlio


def _walk(part, wanted):
    """For each measure of the part whose 0-based position `wanted(mi)` says (in order): (context, [facts],
    the measure's number). One pass: the state a measure starts from (divisions, key, time, clefs) is carried on."""
    div, key, time, clefs = 1, None, None, {}
    out = []
    for mi, m in enumerate(part.findall("measure")):
        t = onset = F(0)
        here = wanted(mi)
        ctx = f"key {key} time {time} clefs {dict(sorted(clefs.items()))}"
        for el in m:
            if el.tag == "attributes":
                if el.find("divisions") is not None:
                    div = int(el.findtext("divisions"))
                for k in el.findall("key"):
                    key = k.findtext("fifths")
                    if here and (mi > 0):
                        out.append(("key", float(t), key))
                for k in el.findall("time"):
                    time = f"{k.findtext('beats')}/{k.findtext('beat-type')}" + (" " + k.get("symbol") if k.get("symbol") else "")
                    if here and mi > 0:
                        out.append(("time", float(t), time))
                for c in el.findall("clef"):
                    v = f"{c.findtext('sign')}{c.findtext('line')}" + (c.findtext("clef-octave-change") or "")
                    clefs[c.get("number", "1")] = v
                    if here and mi > 0:
                        out.append(("clef", c.get("number", "1"), float(t), v))
            elif el.tag == "backup":
                t -= F(int(el.findtext("duration")), div)
            elif el.tag == "forward":
                t += F(int(el.findtext("duration")), div)
            elif el.tag == "note":
                chord, grace = el.find("chord") is not None, el.find("grace")
                if not chord:
                    onset = t
                d = el.findtext("duration")
                dur = F(int(d), div) if d and grace is None else F(0)
                if here and not (el.get("print-object") == "no" and el.find("rest") is not None):
                    p = el.find("pitch")
                    name = "rest" if p is None else p.findtext("step") + {"-2": "bb", "-1": "b", "1": "#", "2": "x"}.get(p.findtext("alter") or "", "") + p.findtext("octave")
                    if el.find("rest") is not None and el.find("rest").get("measure") == "yes":
                        name = "barrest"
                    f = ["note", el.findtext("staff") or "1", float(onset), name, float(dur),
                         (el.findtext("type") or "") + "." * len(el.findall("dot"))]
                    if grace is not None:
                        f.append("grace" + ("/" if grace.get("slash") == "yes" else "") + (" after" if grace.get("steal-time-previous") else ""))
                    ties = sorted({x.get("type") for x in el.findall("tie")})
                    if ties:
                        f.append("tie:" + "+".join(ties))
                    for n in el.findall("notations"):
                        for c in n:
                            if c.tag == "slur" and c.get("type") in ("start", "stop"):
                                f.append("slur-" + c.get("type"))
                            elif c.tag in ("articulations", "ornaments", "technical"):
                                for a in c:
                                    f.append(a.tag + ((":" + (a.text or "").strip()) if a.tag in ("fingering", "tremolo") else ""))
                            elif c.tag == "fermata":
                                f.append("fermata " + c.get("type", "upright"))
                            elif c.tag == "arpeggiate":
                                f.append("arpeggiate")
                            elif c.tag == "tuplet":
                                f.append("tuplet-" + c.get("type"))
                            elif c.tag == "tied":
                                pass
                            else:
                                f.append(c.tag)
                    tm = el.find("time-modification")
                    if tm is not None:
                        f.append(f"{tm.findtext('actual-notes')}:{tm.findtext('normal-notes')}")
                    acc = el.find("accidental")
                    if acc is not None:
                        f.append("acc:" + acc.text + ("()" if acc.get("parentheses") == "yes" else ""))
                    if el.find("cue") is not None or (el.find("type") is not None and el.find("type").get("size")):
                        f.append("small")
                    for ly in el.findall("lyric"):
                        text = "‿".join((x.text or "") for x in ly.findall("text"))
                        f.append(f"lyric{ly.get('number', '1')}:{ly.findtext('syllabic') or ''}:{text}" + ("_" if ly.find("extend") is not None else ""))
                    out.append(tuple(f[:6]) + tuple(sorted(f[6:])))
                if not chord and grace is None:
                    t += dur
            elif el.tag == "direction" and here:
                st = el.findtext("staff") or "1"
                for dt in el.findall("direction-type"):
                    for c in dt:
                        if c.tag == "dynamics":
                            for x in c:
                                out.append(("dir", st, float(t), "dynamic " + (x.tag if x.tag != "other-dynamics" else "words:" + (x.text or ""))))
                        elif c.tag == "wedge":
                            out.append(("dir", st, float(t), "wedge " + c.get("type")))
                        elif c.tag == "words":
                            out.append(("dir", st, float(t), "words:" + " ".join((c.text or "").split())))
                        elif c.tag == "pedal":
                            out.append(("dir", st, float(t), "pedal " + c.get("type")))
                        elif c.tag == "octave-shift":
                            out.append(("dir", st, float(t), f"ottava {c.get('type')} {c.get('size', '8')}"))
                        elif c.tag == "metronome":
                            out.append(("dir", st, float(t), f"metronome {c.findtext('beat-unit')}{'.' * len(c.findall('beat-unit-dot'))}={c.findtext('per-minute')}"))
                        elif c.tag == "dashes":
                            out.append(("dir", st, float(t), "dashes " + c.get("type")))
                        else:
                            out.append(("dir", st, float(t), c.tag + " " + (c.text or "").strip()))
            elif el.tag == "barline" and here:
                r, e = el.find("repeat"), el.find("ending")
                style = el.findtext("bar-style")
                if style or r is not None or e is not None:
                    out.append(("barline", el.get("location", "right"), style or "", r.get("direction") if r is not None else "",
                                (e.get("number") + " " + e.get("type")) if e is not None else ""))
            elif el.tag == "harmony" and here:
                out.append(("harmony", float(t), el.findtext("root/root-step") or "", el.findtext("kind") or ""))
        if here:
            yield ctx, out, m.get("number")
            out = []


def facts(part, index):
    """(context, [facts], number) of the part's measure at `index` (0-based position); ("", [], None) past the end."""
    for r in _walk(part, lambda mi: mi == index):
        return r
    return "", [], None


def all_facts(part):
    """[(context, facts)] of every measure of the part, in one pass: [i] is facts(part, i)[:2]."""
    return [(ctx, fs) for ctx, fs, _ in _walk(part, lambda mi: True)]


def norm(fs, loose):
    """For comparing: without the accidentals shown and the dynamics' text case when `loose`."""
    out = collections.Counter()
    for f in fs:
        if f[0] == "note":
            f = tuple(x for x in f if not (loose and isinstance(x, str) and x.startswith("acc:")))
        out[f] += 1
    return out


def fmt(f):
    return " ".join(str(x) for x in f)


def root_of(path):
    root = mxlio.read_root(path)
    if root is None:
        raise SystemExit(f"{path}: not a partwise MusicXML score")
    return root


def compare(root_a, root_b, skip=(), loose=False):
    """Two scores part-measure by part-measure (a part or a measure one has and the other lacks is all of
    its facts on one side and a `missing` fact). Yields (part, bar, only_a, only_b), sorted fact lists,
    for each part-measure not in `skip` ((part, bar) pairs) where the multisets of facts differ."""
    pa, pb = root_a.findall("part"), root_b.findall("part")
    for pi in range(max(len(pa), len(pb))):
        fa = all_facts(pa[pi]) if pi < len(pa) else []
        fb = all_facts(pb[pi]) if pi < len(pb) else []
        for bi in range(max(len(fa), len(fb))):
            if (pi, bi) in skip:
                continue
            xa = norm(fa[bi][1], loose) if bi < len(fa) else collections.Counter({("missing",): 1})
            xb = norm(fb[bi][1], loose) if bi < len(fb) else collections.Counter({("missing",): 1})
            if xa != xb:
                yield pi, bi, sorted((xa - xb).elements(), key=str), sorted((xb - xa).elements(), key=str)


def read_skip(path):
    out = set()
    for l in open(path, encoding="utf-8"):
        p = l.rstrip("\r\n").split("\t")
        if len(p) >= 2 and p[0].isdigit() and p[1].isdigit():
            out.add((int(p[0]), int(p[1])))
    return out


def main():
    if len(sys.argv) >= 3 and sys.argv[1] == "all":
        for pi, part in enumerate(root_of(sys.argv[2]).findall("part")):
            for bi, (_, fs) in enumerate(all_facts(part)):
                for f in fs:
                    print(f"{pi}	{bi}	{fmt(f)}")
        return
    if len(sys.argv) >= 4 and sys.argv[1] == "cmpfiles":
        args = sys.argv[2:]
        skip = set()
        if "--skip" in args:
            i = args.index("--skip")
            skip = read_skip(args[i + 1])
            del args[i:i + 2]
        loose = "--loose" in args
        args = [x for x in args if x != "--loose"]
        differ = 0
        for pi, bi, oa, ob in compare(root_of(args[0]), root_of(args[1]), skip, loose):
            differ += 1
            print(f"{pi}	{bi}")
            for f in oa:
                print("\tonly in A:", fmt(f))
            for f in ob:
                print("\tonly in B:", fmt(f))
        sys.exit(1 if differ else 0)
    cmd, corpus, name, index = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
    root = mxlio.read_root(next(p for p in mxlio.files_of(corpus) if mxlio.short(p) == name))
    parts = root.findall("part")
    if cmd == "show":
        for pi, part in enumerate(parts):
            ctx, fs, num = facts(part, index)
            print(f"-- P{pi + 1} measure {num}: {ctx}")
            for f in fs:
                print("   ", *f)
        return
    out_root = ET.parse(sys.argv[5]).getroot()
    out_index = int(sys.argv[6]) if len(sys.argv) > 6 else 0
    same = True
    for pi, (a, b) in enumerate(zip(parts, out_root.findall("part"))):
        fa, fb = facts(a, index)[1], facts(b, out_index)[1]
        for loose in (False, True):
            na, nb = norm(fa, loose), norm(fb, loose)
            if na == nb:
                print(f"P{pi + 1}: the same {len(fa)} facts" + (" (but for the accidentals shown)" if loose else ""))
                break
            if loose:
                same = False
                for f in sorted((na - nb).elements(), key=str):
                    print(f"P{pi + 1} only in the original:", *f)
                for f in sorted((nb - na).elements(), key=str):
                    print(f"P{pi + 1} only in the compiled:", *f)
            else:
                for f in sorted(((na - nb) + (nb - na)).elements(), key=str):
                    acc = [x for x in f if isinstance(x, str) and x.startswith("acc:")]
                    if acc:
                        print(f"P{pi + 1} accidental differs at", f[1:4], acc)
    print("SAME" if same else "DIFFERENT")


if __name__ == "__main__":
    main()
