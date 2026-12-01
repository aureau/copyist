"""Generated answer keys: MusicXML scores engraved to PDF by MuseScore, read back by the PDF reader,
and compared with what MuseScore engraved, one staff's bar at a time (docs/pdf-import.md, "Measured").

  measure.py pick N SEED     choose N scores from FMV_SOURCES into the set's src/, write its set.tsv
  measure.py engrave [STYLE] MuseScore: src/* -> pdf/*.pdf, and back/*.musicxml (the key: the score
                             as MuseScore took it in and engraved it)
  measure.py read [STYLE]    the reader on every PDF -> out/ID.fmn, ID.musicxml and ID.log
  measure.py score [STYLE]   compare, print the measure, write score.tsv and wrong.tsv; then the
                             marks that are not notes (marks.py: pedal, dynamics, hairpins, slurs,
                             ties, articulations, fermatas, ornaments, chord symbols, lyrics, clefs,
                             ottavas and more, and the staff each is on), written to marks.tsv,
                             marks-scores.tsv and marks-wrong.tsv
  measure.py marks [STYLE]   the marks' table alone

With STYLE the set is engraved with the MuseScore style file STYLE.mss (looked for in the set's
folder, then in tools/measure/styles: another music font, spacing, page and staff size), into
pdf-STYLE/ and back-STYLE/, read into out-STYLE/ and scored into score-STYLE.tsv and
wrong-STYLE.tsv: the same scores as another engraver's hand would set them. styles.py puts the
styles' scores side by side.

From the environment:
  MUSESCORE     MuseScore 4's executable (to engrave)
  FMV_SOURCES   folders of .mxl/.musicxml to pick from, separated by the path separator
  READER        the reader (default: target/release/examples/read_pdf of this repo; build it with
                cargo build --release --examples)
  GENDIR        the set's folder (default: target/measure/set)
  GENOUT        where this run's readings and scores go (default: GENDIR), so several readers can be
                measured on one set
  EXCLUDE       with pick: other sets' set.tsv (or plain lists of file names, one a line),
                separated by the path separator, whose scores are left out (a set kept back)
  FMV_NAMES     with pick: a regular expression a score's file name must start with
  FMV_FIRST     with engrave, read and score: only the set's first N scores (a style is tried on
                a part of a set; pick's order is random, so the first N are a sample)

A staff's bar is right when its notes (each one's start, pitch as spelled and length; grace notes
and rests apart) are the key's; unread when the reader left it as a rest and said so; wrong
otherwise. A score the reader refuses, or reads with another number of staves than the key,
counts all its staves' bars as refused or misaligned. Where it reads another number of bars, the
bars are paired by what they hold, and a bar of the key with no partner is miscounted
(miscounted.tsv says which). The key's bars are the page's: measures with a barline between them
that is not printed (a bar split to run on over a system's end) are one bar.

Keep two sets: one to work on and one kept back (EXCLUDE), read only to score a finished change.
A fix made by looking at a set's wrong bars says little about that set. A kept-back set that has
been scored many times is itself worn: pick a fresh one (EXCLUDE both) now and then."""
import collections, json, os, random, re, shutil, subprocess, sys, zipfile
import xml.etree.ElementTree as ET
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import marks as marks_py
from concurrent.futures import ThreadPoolExecutor
from fractions import Fraction as F

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""
MSCORE = os.environ.get("MUSESCORE", "")
READER = os.environ.get("READER", os.path.join(REPO, "target", "release", "examples", "read_pdf" + EXE))
SOURCES = [d for d in os.environ.get("FMV_SOURCES", "").split(os.pathsep) if d]
G = os.path.join(REPO, "target", "measure", "set")
STEPS = "cdefgab"


# GENDIR: another set's folder (its src, pdf, back, set.tsv). GENOUT: where this run's readings and
# scores go (out, score.tsv, wrong.tsv), so several readers can be measured on one set at once.
G = os.environ.get("GENDIR", G)
OUT = os.environ.get("GENOUT", G)


def sub(name, style):
    base = OUT if name in ("out", "score", "wrong", "miscounted", "marks") else G
    return os.path.join(base, name + ("-" + style if style else ""))


def pick(n, seed):
    if not SOURCES:
        sys.exit("FMV_SOURCES names no folder of scores")
    os.makedirs(os.path.join(G, "src"), exist_ok=True)
    rnd = random.Random(seed)
    taken = set()
    for listed in os.environ.get("EXCLUDE", "").split(os.pathsep):
        if listed:
            for l in open(listed, encoding="utf-8"):
                c = l.rstrip("\r\n").split("\t")
                # a set.tsv's third column is the path; a plain list has the name alone
                taken.add(re.split(r"[\\/]", c[2] if len(c) > 2 else c[0])[-1].strip())
    names = re.compile(os.environ.get("FMV_NAMES", ""))
    found = []
    for d in SOURCES:
        for f in sorted(os.listdir(d)):
            if f.endswith((".mxl", ".musicxml")) and f not in taken and names.match(f):
                found.append((os.path.join(d, f), os.path.basename(d)))
    chosen = rnd.sample(found, min(n, len(found)))
    with open(os.path.join(G, "set.tsv"), "w", encoding="utf-8") as o:
        for i, (p, kind) in enumerate(chosen):
            ext = os.path.splitext(p)[1]
            shutil.copy(p, os.path.join(G, "src", f"{i:04}{ext}"))
            o.write(f"{i:04}\t{kind}\t{p}\n")
    print("picked", len(chosen))


def ids():
    all_ids = [l.split("\t")[0] for l in open(os.path.join(G, "set.tsv"), encoding="utf-8")]
    first = os.environ.get("FMV_FIRST")
    return all_ids[:int(first)] if first else all_ids


def style_file(style):
    for d in (G, os.path.join(os.path.dirname(os.path.abspath(__file__)), "styles")):
        if os.path.exists(os.path.join(d, style + ".mss")):
            return os.path.join(d, style + ".mss")
    sys.exit(f"no style file {style}.mss in the set's folder or tools/measure/styles")


def src_of(i):
    for ext in (".mxl", ".musicxml"):
        p = os.path.join(G, "src", i + ext)
        if os.path.exists(p):
            return p


def engrave(style):
    if not MSCORE:
        sys.exit("MUSESCORE names no MuseScore to engrave with")
    out = sub("pdf", style)
    back = sub("back", style)
    os.makedirs(out, exist_ok=True)
    os.makedirs(back, exist_ok=True)
    jobs = []
    for i in ids():
        pdf = os.path.join(out, i + ".pdf")
        if not os.path.exists(pdf):
            # the PDF, and the score as MuseScore took it in, written out again
            jobs.append({"in": src_of(i), "out": [pdf, os.path.join(back, i + ".musicxml")]})
    for k in range(0, len(jobs), 40):
        job = os.path.join(G, "job" + ("-" + style if style else "") + ".json")
        json.dump(jobs[k:k + 40], open(job, "w"))
        cmd = [MSCORE, "-j", job]
        if style:
            cmd += ["-S", style_file(style)]
        try:
            subprocess.run(cmd, capture_output=True, timeout=1800)
        except subprocess.TimeoutExpired:
            print("timeout at", k)
        print("engraved", min(k + 40, len(jobs)), "of", len(jobs), flush=True)
    print("pdfs:", len([f for f in os.listdir(out) if f.endswith(".pdf")]))


def read(style):
    pdfs, out = sub("pdf", style), sub("out", style)
    os.makedirs(out, exist_ok=True)

    def one(i):
        pdf = os.path.join(pdfs, i + ".pdf")
        if not os.path.exists(pdf):
            return
        env = dict(os.environ, FMV_UNREAD="1")
        text = "refused: the reader could not be run"
        # (Windows may hold a newly built reader back while it scans it: wait and try again)
        for attempt in range(6):
            try:
                r = subprocess.run([READER, pdf, os.path.join(out, i + ".fmn"), os.path.join(out, i + ".musicxml")],
                                   capture_output=True, timeout=300, env=env)
                text = (r.stdout + r.stderr).decode("utf-8", "replace")
                break
            except subprocess.TimeoutExpired:
                text = "refused: timeout"
                break
            except OSError:
                import time
                time.sleep(10)
        open(os.path.join(out, i + ".log"), "w", encoding="utf-8").write(text)

    for f in os.listdir(out):
        os.remove(os.path.join(out, f))
    with ThreadPoolExecutor(8) as ex:
        list(ex.map(one, ids()))
    logs = [f for f in os.listdir(out) if f.endswith(".log")]
    print("read", len(logs))
    unrun = [f for f in logs if "the reader could not be run" in open(os.path.join(out, f), encoding="utf-8").read()]
    if unrun:
        print(f"WARNING: the reader could not be run on {len(unrun)} ({' '.join(sorted(unrun)[:8])}): read again")


def load_xml(path):
    if path.endswith(".mxl"):
        z = zipfile.ZipFile(path)
        name = next(n for n in z.namelist() if n.endswith((".xml", ".musicxml")) and "META-INF" not in n)
        return ET.fromstring(z.read(name))
    return ET.parse(path).getroot()


def xml_bars(root, spans=None):
    """(staff keys top to bottom, [per measure {staff key: sorted notes}], [measure numbers]); a note is
    (start, (step, alter, octave), length), grace notes and rests left out. `spans`, a list, is
    given each measure's bar and where in the bar the measure begins (marks.py)."""
    staff_keys, per_part, numbers = [], [], []
    per_part_open, per_part_len = [], []
    for pi, part in enumerate(root.findall("part")):
        nstaves, div, bars = 1, 1, []
        nums, lengths, opens = [], [], []
        for m in part.findall("measure"):
            t = last = reach = F(0)
            notes = collections.defaultdict(list)
            hidden = False
            for el in m:
                reach = max(reach, t)
                if el.tag == "barline":
                    hidden |= el.get("location", "right") == "right" and el.findtext("bar-style") == "none"
                if el.tag == "attributes":
                    if el.find("divisions") is not None:
                        div = int(el.find("divisions").text)
                    if el.find("staves") is not None:
                        nstaves = max(nstaves, int(el.find("staves").text))
                elif el.tag == "backup":
                    t -= F(int(el.find("duration").text), div)
                elif el.tag == "forward":
                    t += F(int(el.find("duration").text), div)
                elif el.tag == "note":
                    grace = el.find("grace") is not None
                    chord = el.find("chord") is not None
                    d = el.find("duration")
                    dur = F(int(d.text), div) if d is not None else F(0)
                    onset = last if chord else t
                    st = int(el.find("staff").text) if el.find("staff") is not None else 1
                    p = el.find("pitch")
                    if p is not None and not grace and el.get("print-object") != "no":
                        alter = p.find("alter")
                        notes[(pi, st)].append((onset, (STEPS.index(p.find("step").text.lower()),
                                                        int(float(alter.text)) if alter is not None else 0,
                                                        int(p.find("octave").text)), dur))
                    if not chord and not grace:
                        last = t
                        t += dur
            bars.append(notes)
            nums.append(m.get("number"))
            lengths.append(max(reach, t))
            opens.append(hidden)
        per_part.append(bars)
        per_part_open.append(opens)
        per_part_len.append(lengths)
        numbers = numbers or nums
        staff_keys += [(pi, s) for s in range(1, nstaves + 1)]
    n = min((len(b) for b in per_part), default=0)
    out, nums_out = [], []
    # a measure after a barline that is not printed (in any part) is the same bar on the page: a
    # bar the program split to break it over a system's end, or to hide a barline
    at, joined = F(0), False
    for i in range(n):
        merged = {} if not joined else out[-1]
        for bars in per_part:
            for k, v in bars[i].items():
                merged[k] = sorted(merged.get(k, []) + [(o + at, p, d) for o, p, d in v])
        if not joined:
            out.append(merged)
            nums_out.append(numbers[i])
        if spans is not None:
            spans.append((len(out) - 1, at))
        joined = all(o[i] for o in per_part_open) and i + 1 < n
        at = at + max(l[i] for l in per_part_len) if joined else F(0)
    return staff_keys, out, nums_out


def score(style, notes=True):
    out, back = sub("out", style), sub("back", style)
    tally = marks_py.Tally()
    kinds = {l.split("\t")[0]: l.split("\t")[1] for l in open(os.path.join(G, "set.tsv"), encoding="utf-8")}
    tot = collections.Counter()
    per_kind = collections.defaultdict(collections.Counter)
    rows, wrong, why, miscounted = [], [], collections.Counter(), []
    for i in ids():
        log = os.path.join(out, i + ".log")
        key = os.path.join(back, i + ".musicxml")
        if not os.path.exists(log) or not os.path.exists(key):
            tot["scores not engraved"] += 1
            continue
        text = open(log, encoding="utf-8").read()
        try:
            kroot, kspans = load_xml(key), []
            ks, kbars, knums = xml_bars(kroot, kspans)
            kmarks = marks_py.xml_marks(kroot, kspans, len(kbars))
        except Exception as e:
            tot["keys unreadable"] += 1
            continue
        nsb = len(kbars) * len(ks)
        c = collections.Counter()
        line = next((l for l in text.splitlines() if l.startswith(("read", "refused"))), "crash")
        if not line.startswith("read"):
            c["refused"] = nsb
            w = re.sub(r"refused after [\d.]+m?s: ", "", line)
            w = re.sub(r"system \d+ \(page \d+\): ", "", w)
            w = re.sub(r"bar -?\d+,? ?[\w.]*: ", "", w)
            why[re.sub(r"\d+", "N", w)[:80]] += 1
            status = "refused"
            tally.lost(i, kmarks, ks)
        else:
            unread = set()
            for l in text.splitlines():
                if l.startswith("unread\t"):
                    _, b, st, _ = l.split("\t", 3)
                    unread.add((b, st))
            rroot, rspans = load_xml(os.path.join(out, i + ".musicxml")), []
            rs, rbars, rnums = xml_bars(rroot, rspans)
            fmn_staves = staves_of(os.path.join(out, i + ".fmn"))
            if len(rs) != len(ks):
                c["misaligned"] = nsb
                status = f"misaligned: {len(rs)} staves, key {len(ks)} staves"
                tally.lost(i, kmarks, ks)
            else:
                # the bars paired by what they hold: where the reader counts a bar more or fewer
                # (a barline it does not see, or sees where there is none) only that bar is lost
                pairs = align(kbars, rbars, ks, rs)
                status = "read"
                if len(rbars) != len(kbars):
                    status = f"read, miscounted: {len(rbars)} bars, key {len(kbars)}"
                for kb, rb in pairs:
                    if kb is None:
                        # a bar the reading has and the key has not
                        c["extra"] += len(ks)
                        continue
                    if rb is None:
                        c["miscounted"] += len(ks)
                        miscounted.append((i, knums[kb], len(rbars), len(kbars)))
                        continue
                    for si, (kk, rk) in enumerate(zip(ks, rs)):
                        name = fmn_staves[si] if si < len(fmn_staves) else "?"
                        if (rnums[rb], name) in unread:
                            c["unread"] += 1
                        elif kbars[kb].get(kk, []) == rbars[rb].get(rk, []):
                            c["right"] += 1
                        else:
                            c["wrong"] += 1
                            wrong.append((i, rnums[rb], name, fmt(kbars[kb].get(kk, [])), fmt(rbars[rb].get(rk, []))))
                tally.score(i, kmarks, marks_py.xml_marks(rroot, rspans, len(rbars)), ks, rs, pairs, fmn_staves,
                            rnums, unread,
                            lambda kb, rb, si: kbars[kb].get(ks[si], []) == rbars[rb].get(rs[si], []))
        tot.update(c)
        tot["scores"] += 1
        tot["scores " + status.split(":")[0].split(",")[0]] += 1
        if status.startswith("read, miscounted"):
            tot["scores miscounted"] += 1
        if status == "read" and not c["wrong"] and not c["unread"]:
            tot["scores whole and right"] += 1
        per_kind[kinds[i]].update(c)
        rows.append((i, kinds[i], status, c["right"], c["wrong"], c["unread"], c["refused"] + c["misaligned"] + c["miscounted"]))
    tally.write(sub("marks", style))
    if not notes:
        tally.print()
        return
    with open(sub("score", style) + ".tsv", "w", encoding="utf-8") as o:
        for r in rows:
            o.write("\t".join(str(x) for x in r) + "\n")
    with open(sub("wrong", style) + ".tsv", "w", encoding="utf-8") as o:
        for r in wrong:
            o.write("\t".join(str(x) for x in r) + "\n")
    with open(sub("miscounted", style) + ".tsv", "w", encoding="utf-8") as o:
        for r in miscounted:
            o.write("\t".join(str(x) for x in r) + "\n")
    sb = tot["right"] + tot["wrong"] + tot["unread"] + tot["refused"] + tot["misaligned"] + tot["miscounted"]
    given = tot["right"] + tot["wrong"]
    print(f"scores: {tot['scores']} ({tot['scores read']} read, {tot['scores whole and right']} whole and right, "
          f"{tot['scores refused']} refused, {tot['scores misaligned']} misaligned)")
    print(f"staves' bars: {sb}")
    if sb:
        print(f"  right      {tot['right']:6}  {100 * tot['right'] / sb:5.1f}%")
        print(f"  wrong      {tot['wrong']:6}  {100 * tot['wrong'] / sb:5.1f}%")
        print(f"  unread     {tot['unread']:6}  {100 * tot['unread'] / sb:5.1f}%  (flagged, left as a rest)")
        print(f"  refused    {tot['refused']:6}  {100 * tot['refused'] / sb:5.1f}%  (the whole score refused)")
        print(f"  miscounted {tot['miscounted']:6}  {100 * tot['miscounted'] / sb:5.1f}%  (a bar of the key the reading has no bar for; {tot['scores miscounted']} scores)")
        print(f"  misaligned {tot['misaligned']:6}  {100 * tot['misaligned'] / sb:5.1f}%  (staves counted otherwise)")
    if tot["extra"]:
        print(f"  and {tot['extra']} staves' bars the reading has that the key has not (bars it made of one)")
    if given:
        print(f"of the bars it gave as read: {100 * tot['right'] / given:.2f}% right ({tot['wrong']} wrong of {given})")
    for w, n in why.most_common(12):
        print(f"  refused {n:3}: {w}")
    tally.print()


def align(kbars, rbars, ks, rs):
    """The key's bars paired with the reading's, in order: [(key bar or None, read bar or None)].
    Two bars pair by how many of their staves hold the same notes; a bar with no partner stands
    alone. Bars of equal number pair one to one."""
    n, m = len(kbars), len(rbars)
    if n == m:
        return [(i, i) for i in range(n)]

    def like(a, b):
        same = sum(1 for kk, rk in zip(ks, rs) if kbars[a].get(kk, []) == rbars[b].get(rk, []))
        return same / max(1, len(ks)) - 0.25

    gap = -0.3
    best = [[0.0] * (m + 1) for _ in range(n + 1)]
    for a in range(1, n + 1):
        best[a][0] = a * gap
    for b in range(1, m + 1):
        best[0][b] = b * gap
    for a in range(1, n + 1):
        for b in range(1, m + 1):
            best[a][b] = max(best[a - 1][b - 1] + like(a - 1, b - 1), best[a - 1][b] + gap, best[a][b - 1] + gap)
    out, a, b = [], n, m
    while a or b:
        if a and b and best[a][b] == best[a - 1][b - 1] + like(a - 1, b - 1):
            out.append((a - 1, b - 1))
            a, b = a - 1, b - 1
        elif a and best[a][b] == best[a - 1][b] + gap:
            out.append((a - 1, None))
            a -= 1
        else:
            out.append((None, b - 1))
            b -= 1
    return out[::-1]


def staves_of(fmn):
    """The staves' names in score order, from the .fmn's parts."""
    names = []
    text = open(fmn, encoding="utf-8").read()
    parts = re.findall(r"^part (\S+) \"[^\"]*\"( piano)?", text, re.M)
    used = set(re.findall(r"^([A-Za-z0-9]+(?:\.\d)?)(?:/\d)?:", text, re.M))
    for pid, piano in parts:
        n = max([int(u.split(".")[1]) for u in used if u.startswith(pid + ".")] + [2 if piano else 1])
        names += [pid] if n == 1 and pid in used or n == 1 else [f"{pid}.{k}" for k in range(1, n + 1)]
    return names


def fmt(notes):
    return " ".join(f"{float(o):g}:{STEPS[p[0]]}{'s' * p[1] if p[1] > 0 else 'f' * -p[1]}{p[2]}/{float(d):g}" for o, p, d in notes)


if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "pick":
        pick(int(sys.argv[2]), int(sys.argv[3]))
    else:
        style = sys.argv[2] if len(sys.argv) > 2 else ""
        {"engrave": engrave, "read": read, "score": score, "marks": lambda s: score(s, notes=False)}[cmd](style)
