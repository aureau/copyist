"""pairs.py LIST OUT [--keep] [-v] [WORDS...]: the same song printed in two keys, read twice and held
against itself: a measure for PDFs that have no answer key (docs/pdf-import.md, "The library").

LIST names PDFs, one path a line. Each is read (READER, as measure.py takes it) into OUT/N.fmn
and OUT/N.log, N its line in LIST from 0; --keep reads none again and compares what is there.
Two PDFs are one song when their file names are alike but for a key ("..., C major.pdf" and
"..., E major.pdf", "(high)", "in F"). Such a pair is compared one staff's bar at a time: its
notes' starts, lengths and how many heads sound together must be the same (voices merged, rests
apart), and every pitch the same interval off. A staff's bar is counted

  rhythm      where starts, lengths or the number of heads differ;
  octave      where its pitches are whole octaves off the rest (a clef or an ottava line read
              otherwise; or the one printing does set that bar an octave away);
  step        where a pitch is another number of staff steps off than the rest (a head on the
              wrong line, a clef);
  accidental  where only the semitones differ (an accidental, a key signature);
  unread      where either reading left it unread (not compared).

A pair whose readings have another number of bars is listed ("bars differ") and not compared;
two files that read the same note for note are one printing twice and are left out. Agreement is
no proof (both printings can be misread alike) but a disagreement is always one reading's fault.

Printed: the pairs (also written to OUT/pairs.tsv), the sums, and the sums by music font where
FAMILIES names a file of "path TAB font family" lines (the family of a PDF's fonts by name, as
`cargo run -p fm-vector --example fontdump` prints them; a printer that takes the names away
leaves "CIDFont+F*"). With -v the differing bars (MAXV of each kind a pair, 12 unless set); WORDS
keep only the songs whose name has one of them."""
import collections, itertools, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from fractions import Fraction as Fr

sys.stdout.reconfigure(encoding="utf-8")
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""
READER = os.environ.get("READER", os.path.join(REPO, "target", "release", "examples", "read_pdf" + EXE))
args = [a for a in sys.argv[1:] if a not in ("-v", "--keep")]
verbose, keep = "-v" in sys.argv, "--keep" in sys.argv
LIST, OUT, only = args[0], args[1], args[2:]
files = [l.strip() for l in open(LIST, encoding="utf-8") if l.strip()]
families = {}
if os.environ.get("FAMILIES"):
    for l in open(os.environ["FAMILIES"], encoding="utf-8"):
        c = l.rstrip("\n").split("\t")
        if len(c) > 1:
            families[c[0]] = c[1]

KEYWORD = re.compile(
    r"\((?:[^()]*)\)|\b[A-Ga-g](?:b|#|s|es|is| flat| sharp)?[ ]?(?:major|minor|maj|min|moll|dur|M|m)\b"
    r"|\b(?:in|key of) [A-G][b#]?\b|\b[A-G][b#]?M\b|\b(?:high|low|medium|med|original|orig|transposed)\b|[-+]\d+\b|\b[A-G][b#]?m?$"
    # (a Musicnotes printing's catalogue number and transposition, MN0150432_U4; a key in brackets)
    r"|\bMN\d+\b|\b[UD]\d+\b|\[[^\]]*\bkey\b[^\]]*\]", re.I)


def title_key(path):
    """A file's name without what says its key: two printings of a song come out alike."""
    name = re.sub(r"\.pdf$", "", os.path.basename(path), flags=re.I)
    name = name.replace("_", " ").replace("-", " ")
    name = re.sub(r"(der|und)", " ", name)
    prev = None
    while prev != name:
        prev = name
        name = KEYWORD.sub(" ", name)
    return re.sub(r"[^a-z0-9]+", " ", name.lower()).strip()


def read_all():
    os.makedirs(OUT, exist_ok=True)
    for f in os.listdir(OUT):
        if f.endswith((".fmn", ".log")):
            os.remove(os.path.join(OUT, f))

    def one(i):
        text = "refused: the reader could not be run"
        for attempt in range(6):
            try:
                r = subprocess.run([READER, files[i], os.path.join(OUT, f"{i}.fmn")], capture_output=True,
                                   timeout=300, env=dict(os.environ, FMV_UNREAD="1"))
                text = (r.stdout + r.stderr).decode("utf-8", "replace")
                break
            except subprocess.TimeoutExpired:
                text = "refused: timeout"
                break
            except OSError:
                import time
                time.sleep(10)
        open(os.path.join(OUT, f"{i}.log"), "w", encoding="utf-8").write(text)
        return text

    with ThreadPoolExecutor(8) as ex:
        texts = list(ex.map(one, range(len(files))))
    unrun = sum("the reader could not be run" in t for t in texts)
    kinds = collections.Counter((t.split() or ["crash"])[0] for t in texts)
    print(f"read {len(files)} PDFs: {dict(kinds)}" + (f"; WARNING: the reader could not be run on {unrun}" if unrun else ""))


STEP = "cdefgab"
SEMI = [0, 2, 4, 5, 7, 9, 11]
NOTE = re.compile(r"^([a-g])(ss|ff|s|f|n)?(\d)")


def pitch(tok):
    m = NOTE.match(tok)
    if not m:
        return None
    st = STEP.index(m.group(1))
    alt = {"s": 1, "ss": 2, "f": -1, "ff": -2, None: 0, "n": 0}[m.group(2)]
    o = int(m.group(3))
    return (o * 7 + st, o * 12 + SEMI[st] + alt)


def length(text, last):
    m = re.match(r"/(\d+)(\.*)", text)
    if not m:
        return last
    d = Fr(4, int(m.group(1)))
    return d * (2 - Fr(1, 2 ** len(m.group(2))))


def voice(body):
    """[(start, length, [pitches])] of a voice's line; rests and blank time move the clock only."""
    body = re.sub(r'[\^_]?"[^"]*"', " ", body)
    # a chord is one token
    body = re.sub(r"<([^>]*)>", lambda m: "<" + m.group(1).replace(" ", ",") + ">", body)
    out, t, last, scale = [], Fr(0), Fr(1), [Fr(1)]
    for tok in body.split():
        m = re.match(r"^(\d+):(\d+)\{$", tok)
        if m:
            scale.append(scale[-1] * Fr(int(m.group(2)), int(m.group(1))))
            continue
        if tok.startswith("}"):
            if len(scale) > 1:
                scale.pop()
            continue
        if re.match(r"^gs?a?:", tok):
            continue  # a grace note
        if tok == "R":
            out.append((Fr(0), Fr(-1), []))
            continue
        if tok.startswith("<"):
            inner, _, rest = tok[1:].partition(">")
            ps = [p for p in (pitch(x) for x in inner.split(",")) if p]
            last = length(rest, last)
        elif re.match(r"^[rs](/|$)", tok):
            last = length(tok[1:], last)
            t += last * scale[-1]
            continue
        elif NOTE.match(tok):
            ps = [pitch(tok)]
            last = length(tok[NOTE.match(tok).end():].lstrip("!?"), last)
        else:
            continue
        out.append((t, last * scale[-1], ps))
        t += last * scale[-1]
    return out


def parse(path):
    """bars: [(number, {staff: [(start, length, [pitches])] of all its voices})]"""
    bars = []
    for l in open(path, encoding="utf-8"):
        l = l.rstrip("\n")
        m = re.match(r"^bar (-?\d+)", l)
        if m:
            bars.append((int(m.group(1)), collections.defaultdict(list)))
            continue
        m = re.match(r"^([A-Z][\w.]*?)(?:/\d+)?: (.*)$", l)
        if not m or not bars:
            continue
        bars[-1][1][m.group(1)].extend(voice(m.group(2)))
    return bars


def unread(i):
    out = set()
    p = os.path.join(OUT, f"{i}.log")
    if os.path.exists(p):
        for l in open(p, encoding="utf-8"):
            if l.startswith("unread\t"):
                c = l.split("\t")
                out.add((int(c[1]), c[2]))
    return out


def show(evs):
    return " ".join(f"{float(t):g}+{float(d):g}:{','.join(str(x[1]) for x in ps)}" for t, d, ps in sorted(evs))


def compare(a, b, ua, ub):
    res = collections.defaultdict(list)
    per, ivs, total = [], collections.Counter(), 0
    for k in range(min(len(a), len(b))):
        (na, sa), (nb, sb) = a[k], b[k]
        for st in sorted(set(sa) | set(sb)):
            if (na, st) in ua or (nb, st) in ub:
                res["unread"].append((k, st))
                continue
            total += 1
            x = sorted((t, d, sorted(ps)) for t, d, ps in sa.get(st, []) if d > 0)
            y = sorted((t, d, sorted(ps)) for t, d, ps in sb.get(st, []) if d > 0)
            if [(t, d, len(ps)) for t, d, ps in x] != [(t, d, len(ps)) for t, d, ps in y]:
                res["rhythm"].append((k, st))
                continue
            d = [(w[0] - u[0], w[1] - u[1]) for (_, _, p), (_, _, q) in zip(x, y) for u, w in zip(p, q)]
            per.append((k, st, d))
            ivs.update(d)
    common = ivs.most_common(1)[0][0] if ivs else None
    for k, st, d in per:
        off = [(x[0] - common[0], x[1] - common[1]) for x in d]
        if any(o != (0, 0) for o in off) and all(o[0] % 7 == 0 and o[1] == o[0] // 7 * 12 for o in off):
            res["octave"].append((k, st))
        elif any(x[0] != common[0] for x in d):
            res["step"].append((k, st))
        elif any(x != common for x in d):
            res["accidental"].append((k, st))
    return total, res, common


def family(i, j):
    a, b = (families.get(files[k], "?").split(":")[0] for k in (i, j))
    return a if a == b else a + " | " + b


if not keep:
    read_all()
groups = collections.defaultdict(list)
for i, f in enumerate(files):
    p = os.path.join(OUT, f"{i}.fmn")
    if os.path.exists(p) and os.path.getsize(p) > 0:
        groups[title_key(f)].append(i)
KINDS = ("rhythm", "octave", "step", "accidental", "unread")
tot = collections.Counter()
by_family = collections.defaultdict(collections.Counter)
rows = []
for key, ids in sorted(groups.items()):
    if len(ids) < 2 or (only and not any(o.lower() in key for o in only)):
        continue
    parsed = {i: parse(os.path.join(OUT, f"{i}.fmn")) for i in ids}
    for i, j in itertools.combinations(ids, 2):
        a, b = parsed[i], parsed[j]
        total, res, common = compare(a, b, unread(i), unread(j))
        differs = sum(len(res[k]) for k in ("rhythm", "octave", "step", "accidental"))
        if common == (0, 0) and not differs:
            continue  # the same reading twice (a copy of the file, or two layouts in one key)
        kind = "pair" if len(a) == len(b) and common is not None else "bars differ"
        fam = family(i, j)
        for t in (tot, by_family[fam]):
            t[kind] += 1
            if kind == "pair":
                t["bars"] += total
                for k in KINDS:
                    t[k] += len(res[k])
        rows.append(f"{kind}\t{i}\t{j}\t{fam}\t{os.path.basename(files[i])[:38]} | {os.path.basename(files[j])[:38]}\t"
                    f"bars {len(a)}/{len(b)} compared {total} rhythm {len(res['rhythm'])} octave {len(res['octave'])} step {len(res['step'])} "
                    f"accidental {len(res['accidental'])} unread {len(res['unread'])} interval {common}")
        print(rows[-1])
        if verbose and kind == "pair":
            n = int(os.environ.get("MAXV", "12"))
            for what in ("rhythm", "octave", "step", "accidental"):
                for k, st in res[what][:n]:
                    print(f"   {what} bar {a[k][0]} {st} | {show(a[k][1].get(st, []))} | {show(b[k][1].get(st, []))}")
with open(os.path.join(OUT, "pairs.tsv"), "w", encoding="utf-8") as o:
    o.write("\n".join(rows) + "\n")


def line(name, t):
    differ = t["rhythm"] + t["octave"] + t["step"] + t["accidental"]
    agree = f"{100 * (t['bars'] - differ) / t['bars']:6.2f}%" if t["bars"] else "      -"
    return (f"{name[:34]:34} {t['pair']:5} {t['bars differ']:6} {t['bars']:7} {t['rhythm']:6} {t['octave']:6} {t['step']:5} "
            f"{t['accidental']:6} {t['unread']:6} {agree}")


print(f"\n{'music font':34} {'pairs':>5} {'uneven':>6} {'bars':>7} {'rhythm':>6} {'octave':>6} {'step':>5} {'accid.':>6} {'unread':>6} {'agree':>7}")
for fam, t in sorted(by_family.items(), key=lambda kv: -kv[1]["bars"]):
    print(line(fam, t))
print(line("all", tot))
