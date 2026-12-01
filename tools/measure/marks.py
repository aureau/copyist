"""The marks that are not notes, scored against the answer keys (measure.py score, measure.py marks).

measure.py's measure is of notes alone. Here every other thing a staff's bar holds is compared, the
key's MusicXML (as MuseScore engraved it) with the reading's MusicXML, in the same staves' bars and
by the same pairing of bars as the notes:

  pedal, dynamics, hairpin, ottava, words, tempo, rehearsal, jump      (directions)
  chord symbol                                                         (harmony)
  slur, tie, articulation, fermata, ornament, tremolo, arpeggio,
  breath, fingering, tuplet, glissando, grace                          (on a note)
  lyric (each note's syllable, by verse)                               (on a note)
  clef, key, time, barline (repeats, endings, double and final bars)   (the bar's own)

A mark on a note is the same mark when its kind, its value and its note's start in the bar are the
same; a direction, a chord symbol or a clef when its kind and value are (a direction the key has at
another time in the same staff's bar is right, and counted as moved). A breath is compared as a
direction is (MuseScore hangs it on a hidden rest), and a clef set after a bar's last note is the
next bar's first (the same clef change, written either way). A pedal stop (release) at a bar's end
and one at the next bar's start, on the same staff, are the same mark where the key has one and the
reading the other and neither has a stop of its own to match in its bar (see Tally.score). A slur the
key starts or ends on a rest (an entry accident) is, once the bars' own are matched, the reading's slur
start on the next note after that rest or end on the nearest note before it, on the same staff, in
that bar or the next or last one. Per kind:

  right        in the key and in the reading, on the same staff's bar
  missing      in the key only
  extra        in the reading only
  wrong staff  missing on one staff and extra on another staff of the same bar: read, and written
               on the wrong staff (each counted once, and not as missing or extra)
  moved        of the right ones, those at another time in the bar (directions only)
  unread       the key's, in staves' bars the reader left unread (and said so)
  lost         the key's, in scores refused or misaligned and in bars the reading has no bar for

A syllable is compared without hyphens, dashes, spaces or a verse's number, a typographic
apostrophe as a plain one; words MuseScore keeps as a dynamic (`dolce`) are words. Lyrics are
compared as text and never printed: marks-wrong.tsv names a syllable by its verse, its
note's start and its length only.
"""
import bisect, collections, hashlib, os, re
from fractions import Fraction as F

STEPS = "cdefgab"

# the kinds, in the order they are printed
KINDS = ["pedal", "dynamics", "hairpin", "slur", "tie", "articulation", "fermata", "ornament",
         "tremolo", "arpeggio", "breath", "chord symbol", "lyric", "clef", "ottava", "words", "tempo",
         "rehearsal", "jump", "fingering", "tuplet", "glissando", "grace", "key", "time", "barline"]
# kinds that are the same mark only at the same time in the bar (they stand on a note)
TIMED = {"slur", "tie", "articulation", "fermata", "ornament", "tremolo", "arpeggio", "lyric",
         "fingering", "tuplet", "glissando", "grace"}
COLUMNS = ["right", "missing", "extra", "wrong staff", "moved", "unread", "lost"]


def text_of(el):
    return re.sub(r"\s+", " ", "".join(el.itertext())).strip()


def pitch_of(note):
    p = note.find("pitch")
    if p is None:
        return "rest" if note.find("rest") is not None else "unpitched"
    alter = p.findtext("alter")
    a = int(float(alter)) if alter else 0
    return p.findtext("step").lower() + ("s" * a if a > 0 else "f" * -a) + p.findtext("octave")


def direction_marks(el):
    """A <direction>'s marks: [(kind, value)]."""
    out = []
    for dt in el.findall("direction-type"):
        for c in dt:
            if c.tag == "dynamics":
                for d in c:
                    # (words MuseScore keeps as a dynamic, `dolce`, are words; letters are a dynamic)
                    t = text_of(d).lower() if d.tag == "other-dynamics" else d.tag
                    if t:
                        out.append(("dynamics" if re.fullmatch(r"[pmfsrzn]+", t) else "words", t))
            elif c.tag == "wedge":
                if c.get("type") in ("crescendo", "diminuendo", "stop"):
                    out.append(("hairpin", c.get("type")))
            elif c.tag == "pedal":
                if c.get("type") in ("start", "stop", "change", "sostenuto"):
                    out.append(("pedal", c.get("type")))
            elif c.tag == "octave-shift":
                if c.get("type") in ("up", "down", "stop"):
                    # (a line's end says no size in some writers: the end is the end)
                    out.append(("ottava", "stop" if c.get("type") == "stop" else c.get("type") + " " + c.get("size", "8")))
            elif c.tag == "words":
                t = text_of(c).lower()
                if t:
                    out.append(("words", t))
            elif c.tag == "metronome":
                out.append(("tempo", f"{c.findtext('beat-unit')}{'.' * len(c.findall('beat-unit-dot'))}={c.findtext('per-minute')}"))
            elif c.tag == "rehearsal":
                out.append(("rehearsal", text_of(c)))
            elif c.tag in ("segno", "coda"):
                out.append(("jump", c.tag))
    return out


def harmony_mark(el):
    def note(root, step, alter):
        r = el.find(root)
        if r is None:
            return ""
        a = r.findtext(alter)
        a = int(float(a)) if a else 0
        return (r.findtext(step) or "?") + ("#" * a if a > 0 else "b" * -a)

    kind = el.findtext("kind") or ""
    degrees = "".join(f"({d.findtext('degree-type')}{d.findtext('degree-alter')}:{d.findtext('degree-value')})"
                      for d in el.findall("degree"))
    bass = note("bass", "bass-step", "bass-alter")
    return note("root", "root-step", "root-alter") + " " + kind + degrees + ("/" + bass if bass else "")


def lyric_text(t):
    """A syllable as compared: its letters and marks, a typographic apostrophe a plain one, without
    a verse's number before it (`1. `), dashes, hyphens, underscores and spaces."""
    t = t.replace("\u2019", "'").replace("\u2018", "'")
    t = re.sub(r"^\d+\.\s*(?=\S)", "", t)
    return re.sub(r"[\s\-_\u2013\u2014\u00ad]", "", t)


def note_marks(n):
    """A <note>'s own marks: [(kind, value)]; and those its chord has once: [(kind, value)]."""
    own, once = [], []
    if n.find("grace") is not None and n.find("pitch") is not None:
        own.append(("grace", pitch_of(n)))
    for ly in n.findall("lyric"):
        t = "".join(text_of(x) if x.tag == "text" else " " for x in ly if x.tag in ("text", "elision")).strip()
        t = lyric_text(t)
        if t:
            own.append(("lyric", (ly.get("number", "1"), t)))
    for nt in n.findall("notations"):
        for c in nt:
            if c.tag == "tied":
                if c.get("type") == "start":
                    own.append(("tie", pitch_of(n)))
            elif c.tag == "slur":
                if c.get("type") in ("start", "stop"):
                    once.append(("slur", c.get("type")))
            elif c.tag == "articulations":
                for a in c:
                    if a.tag in ("breath-mark", "caesura"):
                        once.append(("breath", a.tag))
                    else:
                        once.append(("articulation", a.tag))
            elif c.tag == "fermata":
                once.append(("fermata", text_of(c) or "normal"))
            elif c.tag == "ornaments":
                for a in c:
                    if a.tag == "tremolo":
                        once.append(("tremolo", f"{a.get('type', 'single')} {text_of(a)}"))
                    elif a.tag == "wavy-line":
                        if a.get("type") == "start":
                            once.append(("ornament", "wavy-line"))
                    elif a.tag != "accidental-mark":
                        once.append(("ornament", a.tag))
            elif c.tag in ("arpeggiate", "non-arpeggiate"):
                once.append(("arpeggio", c.tag))
            elif c.tag == "technical":
                for a in c.findall("fingering"):
                    own.append(("fingering", text_of(a)))
            elif c.tag == "tuplet":
                if c.get("type") == "start":
                    tm = n.find("time-modification")
                    once.append(("tuplet", f"{tm.findtext('actual-notes')}:{tm.findtext('normal-notes')}" if tm is not None else "?"))
            elif c.tag in ("glissando", "slide"):
                if c.get("type") == "start":
                    once.append(("glissando", "start"))
    return own, once


def barline_marks(el):
    out = []
    loc = el.get("location", "right")
    style = el.findtext("bar-style")
    if style and style not in ("regular", "none"):
        out.append(("barline", f"{loc} {style}"))
    r = el.find("repeat")
    if r is not None:
        out.append(("barline", f"{loc} repeat {r.get('direction')}"))
    e = el.find("ending")
    if e is not None and e.get("type") in ("start", "stop", "discontinue"):
        out.append(("barline", f"ending {e.get('number')} {'start' if e.get('type') == 'start' else 'end'}"))
    if el.find("fermata") is not None:
        out.append(("fermata", "barline"))
    for t in ("segno", "coda"):
        if el.find(t) is not None:
            out.append(("jump", t))
    return out


def measure_length(m, div):
    """How far a measure's notes reach."""
    t = reach = F(0)
    for el in m:
        if el.tag == "attributes" and el.find("divisions") is not None:
            div = int(el.find("divisions").text)
        elif el.tag == "backup":
            t -= F(int(el.find("duration").text), div)
        elif el.tag == "forward":
            t += F(int(el.find("duration").text), div)
        elif el.tag == "note" and el.find("chord") is None and el.find("grace") is None:
            d = el.find("duration")
            t += F(int(d.text), div) if d is not None else 0
        reach = max(reach, t)
    return reach


def xml_marks(root, spans, nbars):
    """[per bar {staff key: {kind: [(start or None, value)]}}], the bars being measure.xml_bars's:
    `spans` gives each measure's bar and where in it the measure begins."""
    # (the keys (part, staff, "end") and (part, staff, "start") list a bar's pedal stops at its end and start)
    out = [collections.defaultdict(lambda: collections.defaultdict(list)) for _ in range(nbars)]
    for pi, part in enumerate(root.findall("part")):
        div = 1
        carried = []  # clefs set after a bar's last note: the next bar's first
        notes, rests = collections.defaultdict(list), []  # staff -> note onsets; slurs on rests
        for mi, m in enumerate(part.findall("measure")):
            if mi >= len(spans):
                break
            bi, at = spans[mi]
            bar = out[bi]
            for st, v in carried:
                bar[(pi, st)]["clef"].append((at, v))
            carried = []
            length = measure_length(m, div)
            t = last = F(0)
            seen = set()  # the chord's marks had once
            for el in m:
                if el.tag == "attributes":
                    if el.find("divisions") is not None:
                        div = int(el.find("divisions").text)
                    for c in el.findall("clef"):
                        v = f"{c.findtext('sign')}{c.findtext('line') or ''}"
                        o = c.findtext("clef-octave-change")
                        if o and int(o):
                            v += f"{int(o):+d}"
                        if t >= length > 0 and mi + 1 < len(spans):
                            carried.append((int(c.get("number", "1")), v))
                        else:
                            bar[(pi, int(c.get("number", "1")))]["clef"].append((at + t, v))
                    for c in el.findall("key"):
                        bar[(pi, 1)]["key"].append((at + t, c.findtext("fifths") or "?"))
                    for c in el.findall("time"):
                        bar[(pi, 1)]["time"].append((at + t, f"{c.findtext('beats')}/{c.findtext('beat-type')}"))
                elif el.tag == "backup":
                    t -= F(int(el.find("duration").text), div)
                elif el.tag == "forward":
                    t += F(int(el.find("duration").text), div)
                elif el.tag == "direction":
                    st = int(el.findtext("staff") or 1)
                    off = el.find("offset")
                    when = at + t + (F(int(float(off.text)), div) if off is not None and off.text else 0)
                    for kind, v in direction_marks(el):
                        bar[(pi, st)][kind].append((when, v))
                        if kind == "pedal" and v == "stop":
                            # (a stop at a bar's end or start: it may be the other's, across the barline)
                            if t >= length > 0:
                                bar[(pi, st, "end")]["stop"].append(when)
                            elif t == 0:
                                bar[(pi, st, "start")]["stop"].append(when)
                elif el.tag == "harmony":
                    st = int(el.findtext("staff") or 1)
                    bar[(pi, st)]["chord symbol"].append((at + t, harmony_mark(el)))
                elif el.tag == "barline":
                    for kind, v in barline_marks(el):
                        bar[(pi, 1)][kind].append((at + t, v))
                elif el.tag == "note":
                    grace = el.find("grace") is not None
                    chord = el.find("chord") is not None
                    d = el.find("duration")
                    dur = F(int(d.text), div) if d is not None else F(0)
                    onset = last if chord else t
                    st = int(el.findtext("staff") or 1)
                    if not chord:
                        seen = set()
                    own, once = note_marks(el)
                    if el.find("rest") is None:
                        notes[st].append((bi, at + onset))
                    else:
                        rests.extend((st, bi, at + onset, v) for kind, v in once if kind == "slur")
                    for kind, v in own:
                        bar[(pi, st)][kind].append((at + onset, v))
                    for kind, v in once:
                        if (kind, v) not in seen:
                            seen.add((kind, v))
                            bar[(pi, st)][kind].append((at + onset, v))
                    if not chord and not grace:
                        last = t
                        t += dur
        # (a slur on a rest stays where it is; where the nearest note is, beside it, for Tally.score)
        for st in notes:
            notes[st].sort()
        for st, bi, when, v in rests:
            ns = notes[st]
            i = bisect.bisect_right(ns, (bi, when)) if v == "start" else bisect.bisect_left(ns, (bi, when)) - 1
            if 0 <= i < len(ns):
                out[bi][(pi, st, "rest")]["slur"].append((when, v, *ns[i]))
        rests.clear()
    return out


def counted(items, kind):
    """A staff's bar's marks of one kind as a multiset: with their times where the kind is timed."""
    return collections.Counter(items if kind in TIMED else [v for _, v in items])


def shown(kind, item):
    """A mark for marks-wrong.tsv. A syllable is never written out: its verse, its note's start,
    its length and a mark of its text."""
    when, v = item if kind in TIMED else (None, item)
    if kind == "lyric":
        v = f"verse {v[0]}, {len(v[1])} letters, #{hashlib.sha1(v[1].encode('utf-8')).hexdigest()[:6]}"
    return f"{v}" if when is None else f"{float(when):g}: {v}"


class Tally:
    """A set's marks, added up a score at a time."""

    def __init__(self):
        self.tot = collections.defaultdict(collections.Counter)  # kind -> column -> n
        self.per_score = []  # (id, kind, columns...)
        self.rows = []  # (id, bar, staff, kind, what, the mark, whether the staff's bar's notes are right)

    def lost(self, i, kmarks, ks):
        """A score not compared: all of the key's marks are lost."""
        c = collections.defaultdict(collections.Counter)
        for bar in kmarks:
            for kk in ks:
                for kind, items in bar.get(kk, {}).items():
                    c[kind]["lost"] += len(items)
        self.close(i, c)

    def score(self, i, kmarks, rmarks, ks, rs, pairs, names, rnums, unread, notes_right):
        """One score read: `pairs` as measure.align gives them, `names` the staves as the .fmn
        names them, `unread` the (bar number, staff name) left unread, `notes_right(kb, rb, si)`
        whether that staff's bar's notes are the key's."""
        c = collections.defaultdict(collections.Counter)
        # A pedal stop at a bar's end and one at the next bar's start, on the same staff, are the same
        # mark: but only for the stops each side has left once its own bar's are matched (a stop the
        # other has in its bar, at whatever time, is that one's).
        cut = collections.defaultdict(lambda: [0, 0])  # (pair, staff) -> stops of the key's, of the reading's, taken
        left = {}  # (pair, staff) -> [key's left, key's at the end, key's at the start, and the reading's]
        for p, (kb, rb) in enumerate(pairs):
            if kb is None or rb is None:
                continue
            for si, (kk, rk) in enumerate(zip(ks, rs)):
                name = names[si] if si < len(names) else "?"
                if (rnums[rb], name) in unread:
                    continue
                km, rm = kmarks[kb], rmarks[rb]
                k = counted(km.get(kk, {}).get("pedal", []), "pedal")["stop"]
                r = counted(rm.get(rk, {}).get("pedal", []), "pedal")["stop"]
                both = min(k, r)
                left[p, si] = [k - both, min(k - both, len(km.get(kk + ("end",), {}).get("stop", []))),
                               min(k - both, len(km.get(kk + ("start",), {}).get("stop", []))),
                               r - both, min(r - both, len(rm.get(rk + ("end",), {}).get("stop", []))),
                               min(r - both, len(rm.get(rk + ("start",), {}).get("stop", [])))]
        for (p, si), a in sorted(left.items()):
            b = left.get((p + 1, si))
            nxt = pairs[p + 1] if p + 1 < len(pairs) else (None, None)
            if b is None or pairs[p][0] is None or nxt[0] != pairs[p][0] + 1 or nxt[1] != pairs[p][1] + 1:
                continue
            # the key's end with the reading's next start, and the reading's end with the key's next start
            for from_key in (True, False):
                x, y = (1, 5) if from_key else (4, 2)
                n = min(a[x], b[y])
                if not n:
                    continue
                c["pedal"]["right"] += n
                a[x] -= n
                b[y] -= n
                cut[p, si][0 if from_key else 1] += n
                cut[p + 1, si][1 if from_key else 0] += n
        # A slur the key starts or ends on a rest: the reading's, on the nearest note, if each side has
        # that one left once its own bar's are matched.
        take_k, take_r = collections.defaultdict(collections.Counter), collections.defaultdict(collections.Counter)
        at_bar = {kb: p for p, (kb, rb) in enumerate(pairs) if kb is not None and rb is not None}
        spare = {}  # (pair, staff) -> the key's slurs left, the reading's left
        for p, (kb, rb) in enumerate(pairs):
            if kb is None or rb is None:
                continue
            for si, (kk, rk) in enumerate(zip(ks, rs)):
                if (rnums[rb], names[si] if si < len(names) else "?") in unread:
                    continue
                k = counted(kmarks[kb].get(kk, {}).get("slur", []), "slur")
                r = counted(rmarks[rb].get(rk, {}).get("slur", []), "slur")
                spare[p, si] = (k - r, r - k)
        for (p, si), (lk, _) in sorted(spare.items()):
            for when, v, tb, tt in sorted(kmarks[pairs[p][0]].get(ks[si] + ("rest",), {}).get("slur", [])):
                q = at_bar.get(tb)
                if q is None or (q, si) not in spare or lk[(when, v)] <= 0 or spare[q, si][1][(tt, v)] <= 0:
                    continue
                lk[(when, v)] -= 1
                spare[q, si][1][(tt, v)] -= 1
                take_k[p, si][(when, v)] += 1
                take_r[q, si][(tt, v)] += 1
                c["slur"]["right"] += 1
        for p, (kb, rb) in enumerate(pairs):
            if kb is None:
                continue
            if rb is None:
                for kk in ks:
                    for kind, items in kmarks[kb].get(kk, {}).items():
                        c[kind]["lost"] += len(items)
                continue
            missing, extra = collections.defaultdict(dict), collections.defaultdict(dict)  # kind -> staff -> Counter
            ok = {}
            for si, (kk, rk) in enumerate(zip(ks, rs)):
                name = names[si] if si < len(names) else "?"
                km, rm = kmarks[kb].get(kk, {}), rmarks[rb].get(rk, {})
                if (rnums[rb], name) in unread:
                    for kind, items in km.items():
                        c[kind]["unread"] += len(items)
                    continue
                ok[si] = notes_right(kb, rb, si)
                for kind in set(km) | set(rm):
                    k, r = counted(km.get(kind, []), kind), counted(rm.get(kind, []), kind)
                    if kind == "slur":
                        k, r = k - take_k[p, si], r - take_r[p, si]
                    if kind == "pedal" and (p, si) in cut:
                        # (those taken across the barline are counted right, once, above)
                        k["stop"] -= cut[p, si][0]
                        r["stop"] -= cut[p, si][1]
                    both = k & r
                    c[kind]["right"] += sum(both.values())
                    if kind not in TIMED:
                        # the right ones that stand at another time in the bar
                        for v, n in both.items():
                            kt = sorted(t for t, x in km[kind] if x == v)
                            rt = sorted(t for t, x in rm[kind] if x == v)
                            c[kind]["moved"] += sum(1 for a, b in zip(kt, rt) if a != b) if len(kt) == len(rt) else 0
                    if k - r:
                        missing[kind][si] = k - r
                    if r - k:
                        extra[kind][si] = r - k
            for kind in set(missing) | set(extra):
                # missing on one staff and extra on another: written on the wrong staff
                for si, miss in missing[kind].items():
                    for item in list(miss):
                        for sj, ext in extra[kind].items():
                            n = min(miss[item], ext.get(item, 0)) if sj != si else 0
                            if n:
                                miss[item] -= n
                                ext[item] -= n
                                c[kind]["wrong staff"] += n
                                self.rows.append((i, rnums[rb], names[sj] if sj < len(names) else "?", kind,
                                                  f"wrong staff (the key's: {names[si] if si < len(names) else '?'})",
                                                  shown(kind, item), int(ok[si] and ok[sj])))
                for what, side in (("missing", missing), ("extra", extra)):
                    for si, left in side[kind].items():
                        for item, n in left.items():
                            if n > 0:
                                c[kind][what] += n
                                self.rows.append((i, rnums[rb], names[si] if si < len(names) else "?", kind, what,
                                                  shown(kind, item) + (f" x{n}" if n > 1 else ""), int(ok[si])))
        self.close(i, c)

    def close(self, i, c):
        for kind, n in c.items():
            self.tot[kind].update(n)
            self.per_score.append((i, kind) + tuple(n[x] for x in COLUMNS))

    def write(self, stem):
        """STEM.tsv (the table), STEM-scores.tsv (a score's kinds) and STEM-wrong.tsv (each mark
        missing, extra or on the wrong staff: score, bar, staff, kind, what, the mark, and whether
        that staff's bar's notes are right)."""
        with open(stem + ".tsv", "w", encoding="utf-8") as o:
            o.write("\t".join(["kind", "in the key"] + COLUMNS) + "\n")
            for kind in KINDS:
                n = self.tot.get(kind)
                if n:
                    o.write("\t".join([kind, str(n["right"] + n["missing"] + n["wrong staff"])] + [str(n[x]) for x in COLUMNS]) + "\n")
        with open(stem + "-scores.tsv", "w", encoding="utf-8") as o:
            for r in self.per_score:
                o.write("\t".join(str(x) for x in r) + "\n")
        with open(stem + "-wrong.tsv", "w", encoding="utf-8") as o:
            for r in self.rows:
                o.write("\t".join(str(x) for x in r) + "\n")

    def print(self):
        print("marks, in the staves' bars given as read (of the key's: right, missing, on the wrong staff;"
              " extra: the reading's alone):")
        print(f"  {'':13}{'key':>7}{'right':>7}{'':>7}{'missing':>8}{'extra':>7}{'wrong staff':>12}{'moved':>7}"
              f"{'unread':>8}{'lost':>6}")
        for kind in KINDS:
            n = self.tot.get(kind)
            if not n:
                continue
            key = n["right"] + n["missing"] + n["wrong staff"]
            share = f"{100 * n['right'] / key:5.1f}%" if key else "      "
            print(f"  {kind:13}{key:7}{n['right']:7} {share}{n['missing']:8}{n['extra']:7}{n['wrong staff']:12}"
                  f"{n['moved'] if kind not in TIMED else '':>7}{n['unread']:8}{n['lost']:6}")


