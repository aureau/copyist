"""A corpus of foreign MusicXML through the reader, judged by the facts (tools/gaps/barfacts.py).

  facts_check.py CORPUS_DIR OUT_DIR [--jobs N] [--scan STATS.json] [--limit N] [--names-only]
                 [--no-build] [--selftest] [--hints] [--freeze-c C_DIR | --check-c C_DIR]
  facts_check.py --law GOLDEN       the law of same.py: see `law`

Every `.musicxml` / `.xml` file below CORPUS_DIR goes through the example `read_foreign` of fm-score
(in parallel; into OUT_DIR/<name>/), then is judged:

- R1: `same.musicxml` (the file written back unmarked) is the input, byte for byte;
- R3: the facts of the input against those of `anew.musicxml` (every open measure written anew),
  part-measure by part-measure, the closed ones skipped; OUT_DIR/r3.tsv;
- R4: `printed.fmn` (printed whatever the score's closed measures: what the model holds of them is
  printed) compiled (example `compile` of fm-transcribe) against the input, part-measure by
  part-measure, the closed ones skipped, so a score with a closed measure is judged in its open bars;
  OUT_DIR/r4.tsv; the compiler's refusals counted by sentence; the report counts bars and says, with
  `--hints`, which hint field draws each bar that differs only where a hint does (the example is run
  with `--hints`: `hint-FIELD.musicxml`, the file written anew with every hint dropped but that field);
- the doubted bars (`doubts.tsv` of the example: span ends with no partner in the file, read as best the reader
  can and flagged for a person to confirm; a doubted bar is open): counted by kind, by how read, and by exporter
  (the file's first `<encoding><software>`, its version digits dropped); OUT_DIR/doubts.tsv;
- the closed rates: bars (a bar is closed if any part's measure of it is), part-measures, scores,
  by why, and for `gap` a table by what with the scan's columns; with `--scan` (the gap scan's
  `stats_catalogue.json`) the scan's own count of the category of the same name beside it.

OUT_DIR/report.md holds all of it; the headline line is printed:

  files F read R refused X | bars B closed: gap G (g%) misread M unreadable U | R1 fail a | R3 differing part-measures b | R4 differing c (hint-only h), unprintable d (header gap g), refused e | C candidates k | doubted bars D

(a bar is counted under the first of gap, misread, unreadable that closes it). In a bar of local times
(staves in times of different lengths, or all in times of another length than the score's where the
file's bar is the score's), a rest's duration is not compared and a rest moves its voice by its written
value; and a part's measure the reader reads by the score's bar (MuseScore's: its notes at their values,
its backups, forwards and whole bar's rests by the score's bar) is read so in the input, a backup going
back d*l/g from where the voice is, as fm-score's `splice::check_measure` does (barfacts itself is
unchanged). R4's hint-only part-measures differ from the input only where a given hint draws otherwise: the
file written back without its hints (`bare.musicxml`) has the compiled file's facts there. A file whose
header `.fmn` cannot hold (`Score::header_gaps`) is unprintable for `header gap`. A file's R3 and R4
differences are judged by `barfacts` strictly; those that differ only in the accidentals shown (which
the compiler decides for itself) are counted apart in the report.

`--names-only`, for a corpus that is measure-only: nothing a file says is kept or printed: the report and
r3.tsv, r4.tsv, doubts.tsv hold counts and file names (no exporter: that is the file's words); the per-file outputs are made in a temporary folder and dropped.

`--selftest`: the anew text of the first file with a pitch is changed by one step before R3 judges it, to
show that R3 sees it (the report says which file; the tool's R3 count is then not the reader's).

Corpus C (design section 3): `--freeze-c C_DIR` stores, for every file read with no closed measure whose
printed text compiles, the printed `.fmn` (`<name>.fmn`) and the SHA-256 of the compiled MusicXML
(`c.tsv`); `--check-c C_DIR` reads, prints and compiles those files again and says SAME or DIFFERENT with
the names that differ.
"""
import argparse, collections, copy, concurrent.futures as cf, hashlib, json, os, re, shutil, subprocess, sys, tempfile, time
import xml.etree.ElementTree as ET
from fractions import Fraction as F

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO, "tools", "gaps"))
import barfacts  # noqa: E402

EXE = ".exe" if os.name == "nt" else ""
READ = os.path.join(REPO, "target", "release", "examples", "read_foreign" + EXE)
COMPILE = os.path.join(REPO, "target", "release", "examples", "compile" + EXE)
TIMEOUT = 600


def build():
    env = dict(os.environ, RUSTC_WRAPPER="", CARGO_BUILD_RUSTC_WRAPPER="")
    for pkg, ex in (("fm-score", "read_foreign"), ("fm-transcribe", "compile")):
        r = subprocess.run(["cargo", "build", "--release", "-p", pkg, "--example", ex], cwd=REPO, env=env)
        if r.returncode != 0:
            sys.exit(f"the example {ex} does not build")


def corpus_files(root):
    out = []
    for d, _, fs in os.walk(root):
        for f in fs:
            if f.lower().endswith((".musicxml", ".xml")):
                out.append(os.path.join(d, f))
    return sorted(out)


def name_of(root, path):
    rel = os.path.relpath(path, root).replace("\\", "/")
    return re.sub(r"\.(musicxml|xml)$", "", rel, flags=re.I).replace("/", "__")


def normal(s):
    """A reason with the quoted names and the digits normalised, for counting."""
    s = re.sub(r'"[^"]*"|\'[^\']*\'|`[^`]*`', '"_"', s)
    return re.sub(r"\d+", "N", s).strip()


def sentences(s):
    out = []
    for part in re.split(r"(?<=[.!?])\s+|\n", s):
        part = normal(part).rstrip(".")
        if part:
            out.append(part)
    return out or ["(no words)"]


def read_text(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except OSError:
        return None


def root_of_bytes(b):
    try:
        r = ET.fromstring(b)
    except Exception:  # noqa
        return None
    return r if r.tag == "score-partwise" else None


def read_doubts(path):
    """The example's doubts.tsv: (part, bar, kind, missing, how, line)."""
    rows = []
    for l in (read_text(path) or "").splitlines():
        p = l.split("\t")
        if len(p) == 6 and p[0].isdigit() and p[1].isdigit():
            rows.append((int(p[0]), int(p[1]), p[2], p[3], p[4], p[5]))
    return rows


def exporter(path):
    """The file's first `<encoding><software>`, its version digits dropped (`Finale v25 for Mac` -> `Finale for
    Mac`, `MuseScore 3.6.2` -> `MuseScore`), or `(none)`."""
    try:
        with open(path, "rb") as f:
            head = f.read(1 << 16).decode("utf-8", "replace")
    except OSError:
        return "(none)"
    m = re.search(r"<software>([^<]*)</software>", head)
    if not m:
        return "(none)"
    name = re.sub(r"(?i)\bv?\d[\w.\-]*", "", m.group(1))
    return " ".join(name.split()) or "(none)"


def read_closed(path):
    rows = []
    for l in (read_text(path) or "").splitlines():
        p = l.split("\t", 3)
        if len(p) == 4 and p[0].isdigit() and p[1].isdigit():
            rows.append((int(p[0]), int(p[1]), p[2], p[3]))
    return rows


VALUES = {"maxima": F(32), "long": F(16), "breve": F(8), "whole": F(4), "half": F(2), "quarter": F(1),
          "eighth": F(1, 2), "16th": F(1, 4), "32nd": F(1, 8), "64th": F(1, 16), "128th": F(1, 32),
          "256th": F(1, 64), "512th": F(1, 128), "1024th": F(1, 256)}


def written(el):
    v = VALUES.get((el.findtext("type") or "").strip())
    if v is None:
        return None
    add = v
    for _ in el.findall("dot"):
        add /= 2
        v += add
    tm = el.find("time-modification")
    if tm is not None:
        try:
            a, n = int(tm.findtext("actual-notes")), int(tm.findtext("normal-notes"))
            if a > 0:
                v = v * n / a
        except (TypeError, ValueError):
            pass
    return v


def time_length(beats, beat_type):
    """A time's length in quarters (its beats may be a sum, `3+2`), None where it has none."""
    try:
        return F(sum(int(b) for b in (beats or "").split("+")), int(beat_type)) * 4
    except (TypeError, ValueError, ZeroDivisionError):
        return None


def said_lengths(m, div):
    """What a measure says of its bar's length as the file writes it, as fm-score's reader takes it
    (`facts::said_lengths`): its backups, its whole bar's rests, and each voice (by staff) that holds a
    rest whose duration is not its value. And the divisions in force after it."""
    said, voices = [], {}
    for el in m:
        if el.tag == "attributes" and el.findtext("divisions"):
            div = int(el.findtext("divisions"))
        elif el.tag == "backup":
            said.append(F(int(el.findtext("duration")), div))
        elif el.tag == "note" and el.find("chord") is None and el.find("grace") is None:
            d = F(int(el.findtext("duration")), div) if el.findtext("duration") else F(0)
            v = voices.setdefault((el.findtext("staff") or "1", el.findtext("voice") or ""), [F(0), False])
            v[0] += d
            r = el.find("rest")
            if r is None:
                continue
            if r.get("measure") == "yes":
                said.append(d)
            elif written(el) is not None:
                v[1] |= written(el) != d
    return said + [v[0] for v in voices.values() if v[1]], div


def keeps_values(m, div, own):
    """Whether a measure keeps its notes at their values, as fm-score's reader asks before it reads a
    part's measure by the score's bar (`facts::keeps_values`): every typed note that is not a rest nor a
    grace note lasts its value, and no voice's values overfill `own`."""
    sums = {}
    for el in m:
        if el.tag == "attributes" and el.findtext("divisions"):
            div = int(el.findtext("divisions"))
        elif el.tag == "note":
            want, d = written(el), el.findtext("duration")
            if want is None or not d or el.find("grace") is not None or el.find("rest") is not None:
                continue
            v = el.findtext("voice")
            if el.find("chord") is None:
                sums[v] = sums.get(v, F(0)) + want
            if F(int(d), div) != want or sums.get(v, F(0)) > own:
                return False
    return True


def local_bars(root):
    """The bars (0-based) of local times, and {(part, bar): (l, g)} for each part's measure the reader
    reads by the score's bar: the rule of docs/local-time-signatures.md as fm-score's reader and
    `splice::check_measure` apply it. A bar is of local times where its staves are in times of different
    lengths, or all in times of another length than the score's g (the time last stated by every staff
    in one bar, the commonest of them) where the file's bar (its backups, its whole bar's rests) is the
    score's. A part's measure there is read by the score's bar where its staves share one length l
    other than g and its notes keep their values."""
    parts = root.findall("part")
    measures = [p.findall("measure") for p in parts]
    bars = max((len(ms) for ms in measures), default=0)
    staves = [1] * len(parts)
    divs = [1] * len(parts)
    cur = [{} for _ in parts]
    score = None
    local, scales = set(), {}
    for bi in range(bars):
        stated = []
        for pi, ms in enumerate(measures):
            here = {}
            for el in (ms[bi] if bi < len(ms) else []):
                if el.tag in ("note", "backup", "forward"):
                    break
                if el.tag != "attributes":
                    continue
                if el.findtext("staves"):
                    staves[pi] = int(el.findtext("staves"))
                for t in el.findall("time"):
                    n, key = t.get("number"), (t.findtext("beats"), t.findtext("beat-type"), t.get("symbol"))
                    if n is None:
                        here = {st: key for st in range(1, staves[pi] + 1)}
                    elif n.isdigit() and 1 <= int(n) <= staves[pi]:
                        here[int(n)] = key
            stated.append(here)
        starts, said = list(divs), []
        for pi, ms in enumerate(measures):
            if bi < len(ms):
                s, divs[pi] = said_lengths(ms[bi], divs[pi])
                said += s
        # (the score's: the commonest where every staff states one, but the one whose length the
        # file's bar has where another's has it more often, as the reader's `scoped_time`)
        every = all(set(s) == set(range(1, staves[pi] + 1)) for pi, s in enumerate(stated))
        keys = [k for s in stated for k in s.values()]
        commonest = lambda ks: max(ks, key=lambda k: (ks.count(k), -ks.index(k)))
        if keys and every:
            score = commonest(keys)
            count = lambda k: sum(1 for l in said if l == time_length(*k[:2]))
            best = max(count(k) for k in keys)
            if best and count(score) != best:
                score = commonest([k for k in keys if count(k) == best])
        elif keys and score is None:
            score = commonest(keys)
        for pi, s in enumerate(stated):
            cur[pi].update(s)
        g = time_length(*score[:2]) if score else None
        lengths = [[time_length(*cur[pi].get(st, score or (None, None))[:2]) for st in range(1, staves[pi] + 1)]
                   for pi in range(len(parts))]
        flat = [l for ls in lengths for l in ls]
        differ = len(set(flat)) > 1
        other = bool(g) and all(l and l != g for l in flat)
        theirs = bool(said) and all(l == g for l in said)
        if not (differ or (other and theirs)):
            continue
        local.add(bi)
        for pi, ls in enumerate(lengths):
            l = ls[0] if ls else None
            if l and g and l != g and all(x == l for x in ls) and bi < len(measures[pi]) \
                    and keeps_values(measures[pi][bi], starts[pi], l):
                scales[(pi, bi)] = (l, g)
    return local, scales


def localized(root, bars, scales):
    """A copy of the score where, in `bars`, a plain rest moves its voice by its written value (the next
    <backup> taking the difference back), as facts.rs reads a bar of local times; and in a part's measure
    of `scales` (l, g), read by the score's bar as the reader reads it, a <backup> goes back d*l/g from
    where the voice is, a <forward> goes on d*l/g, a rest with no type lasts d*l/g and a whole bar's rest
    l. Where a length does not fall on the divisions, the part's divisions are multiplied until it does.
    None where the part states no divisions to multiply."""
    root = copy.deepcopy(root)
    for pi, part in enumerate(root.findall("part")):
        div, new = 1, []
        for bi, m in enumerate(part.findall("measure")):
            drift = F(0)
            sc = scales.get((pi, bi))
            k = sc[0] / sc[1] if sc else None
            for el in m:
                if el.tag == "attributes" and el.findtext("divisions"):
                    div = int(el.findtext("divisions"))
                if bi not in bars or el.find("duration") is None:
                    continue
                d = F(int(el.findtext("duration")), div)
                if el.tag == "backup":
                    if k is not None:
                        new.append((el, d * k, div))
                    elif drift:
                        new.append((el, d + drift, div))
                    drift = F(0)
                elif el.tag == "forward" and k is not None:
                    new.append((el, d * k, div))
                elif el.tag == "note":
                    r = el.find("rest")
                    if r is None or el.find("grace") is not None or el.find("chord") is not None:
                        continue
                    v = written(el)
                    if r.get("measure") == "yes":
                        if k is not None:
                            new.append((el, sc[0], div))
                    elif v is not None:
                        drift += v - d
                        new.append((el, v, div))
                    elif k is not None:
                        new.append((el, d * k, div))
        times = 1
        for _, q, dv in new:
            times = times * (q * dv * times).denominator
        if times > 1:
            first = part.find("measure")
            if first is None or not any(a.findtext("divisions") for a in first.findall("attributes")):
                return None
            for el in part.iter():
                if el.tag in ("divisions", "duration") and el.text and el.text.strip().lstrip("-").isdigit():
                    el.text = str(int(el.text) * times)
        for el, q, dv in new:
            el.find("duration").text = str(int(q * dv * times))
    return root


def fact_diff(ra, rb, skip, scaled=True):
    """[(part, bar, only_a, only_b, loose_differs)] where the facts differ, strictly; and whether they would
    with the accidentals shown left out. In a bar of local times a rest's duration is left out and a
    plain rest moves its voice by its written value, on both sides (as `splice::check_measure`); with
    `scaled`, the first file's measures the reader reads by the score's bar are read so (the second is
    written anew, in its own time)."""
    bars, scales = local_bars(ra)
    if bars:
        la, lb = localized(ra, bars, scales if scaled else {}), localized(rb, bars, {})
        if la is not None and lb is not None:
            ra, rb = la, lb
    def rest_length(fs, bi):
        if bi not in bars:
            return fs
        return [f[:4] + ("-",) + f[5:] if f[0] == "note" and f[3] in ("rest", "barrest") else f for f in fs]
    out = []
    pa, pb = ra.findall("part"), rb.findall("part")
    for pi in range(max(len(pa), len(pb))):
        fa = barfacts.all_facts(pa[pi]) if pi < len(pa) else []
        fb = barfacts.all_facts(pb[pi]) if pi < len(pb) else []
        for bi in range(max(len(fa), len(fb))):
            if (pi, bi) in skip:
                continue
            missing = collections.Counter({("missing",): 1})
            xa = {lo: barfacts.norm(rest_length(fa[bi][1], bi), lo) if bi < len(fa) else missing for lo in (False, True)}
            xb = {lo: barfacts.norm(rest_length(fb[bi][1], bi), lo) if bi < len(fb) else missing for lo in (False, True)}
            if xa[False] != xb[False]:
                oa = sorted((xa[False] - xb[False]).elements(), key=str)
                ob = sorted((xb[False] - xa[False]).elements(), key=str)
                out.append((pi, bi, oa, ob, xa[True] != xb[True]))
    return out


def few(fs, n=3):
    s = " | ".join(barfacts.fmt(f) for f in fs[:n])
    return s + (f" | (+{len(fs) - n})" if len(fs) > n else "")


def run_compile(fmn, out):
    """(None, sha256 hex) or (sentences, None) where the compiler refuses."""
    try:
        r = subprocess.run([COMPILE, fmn, out], capture_output=True, timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return ["timeout"], None
    said = r.stdout.decode("utf-8", "replace").strip()
    if r.returncode != 0:
        said = re.sub(r"^does not compile:\s*", "", said)
        return sentences(said or r.stderr.decode("utf-8", "replace")), None
    with open(out, "rb") as f:
        return None, hashlib.sha256(f.read()).hexdigest()


def work(task):
    """One file through the reader and the judge: a dict of what it showed."""
    path, name, outdir, names_only, perturb, c_dir, hints = task
    res = {"name": name, "status": "read"}
    t0 = time.time()
    os.makedirs(outdir, exist_ok=True)
    try:
        r = subprocess.run([READ, path, outdir] + (["--hints"] if hints else []), capture_output=True, timeout=TIMEOUT)
        code, said = r.returncode, r.stdout.decode("utf-8", "replace").strip()
    except subprocess.TimeoutExpired:
        code, said = 3, ""
        with open(os.path.join(outdir, "refused.txt"), "w", encoding="utf-8") as f:
            f.write("panic: timeout")
    if code != 0 or not said.startswith("bars "):
        why = read_text(os.path.join(outdir, "refused.txt")) or f"the example fails (exit {code})"
        res.update(status="panic" if code == 3 else "refused", why=sentences(why)[0] if code != 3 else normal(why))
        res["secs"] = time.time() - t0
        return res
    w = said.split()
    res.update(bars=int(w[1]), pms=int(w[3]), r1=(w[11] == "ok"), printed=(w[13] == "yes"))
    # the doubts: span ends with no partner, read as best the reader can, the bars open
    res["doubts"] = read_doubts(os.path.join(outdir, "doubts.tsv"))
    res["doubted_bars"] = len({b for _, b, *_ in res["doubts"]})
    res["lone_ties"] = int(w[w.index("lone-tie-ends") + 1]) if "lone-tie-ends" in w else 0
    res["software"] = None if names_only else exporter(path)
    closed = read_closed(os.path.join(outdir, "closed.tsv"))
    res["closed"] = len(closed)
    # closed, by bar and by what
    by_bar = collections.defaultdict(list)
    for p, b, why, what in closed:
        by_bar[b].append((why, what))
    res["bars_closed"] = len(by_bar)
    res["bar_why"] = collections.Counter(
        "gap" if any(w_ == "gap" for w_, _ in v) else "misread" if any(w_ == "misread" for w_, _ in v) else "unreadable"
        for v in by_bar.values())
    res["pm_why"] = collections.Counter(why for _, _, why, _ in closed)
    cats = {}
    ex = {}
    for p, b, why, what in closed:
        key = (why, what if why == "gap" else normal(what.split(":")[0]))
        c = cats.setdefault(key, {"inst": 0, "bars": set()})
        c["inst"] += 1
        c["bars"].add(b)
        ex.setdefault(key, (p, b))
    for key, c in cats.items():
        c["alone"] = sum(1 for b in c["bars"] if {(w_, k_) for w_, k_ in
                         ((w2, what2 if w2 == "gap" else normal(what2.split(":")[0])) for w2, what2 in by_bar[b])} == {key})
        c["bars"] = len(c["bars"])
        c["example"] = ex[key]
    res["cats"] = cats
    skip = {(p, b) for p, b, _, _ in closed}
    # R1
    same = read_text(os.path.join(outdir, "same.musicxml"))
    res["r1_ok"] = res["r1"]
    # R3
    res["r3"] = []
    res["judge_error"] = None
    try:
        with open(path, "rb") as f:
            ra = root_of_bytes(f.read())
        anew_path = os.path.join(outdir, "anew.musicxml")
        if ra is None:
            res["judge_error"] = "the judge does not read the input (not score-partwise, or not XML)"
        elif not os.path.exists(anew_path):
            res["judge_error"] = "no anew.musicxml: " + normal(read_text(os.path.join(outdir, "anew_error.txt")) or "")
        else:
            with open(anew_path, "rb") as f:
                b = f.read()
            if perturb:
                m = re.search(rb"<step>([A-G])</step>", b)
                if m:
                    other = b"D" if m.group(1) != b"D" else b"E"
                    b = b[:m.start(1)] + other + b[m.end(1):]
                    res["perturbed"] = True
            rb = root_of_bytes(b)
            if rb is None:
                res["judge_error"] = "the judge does not read anew.musicxml"
            else:
                for p, bi, oa, ob, strict in fact_diff(ra, rb, skip):
                    res["r3"].append((p, bi, few(oa), few(ob), strict))
        # R4: the printed text, compiled, against the file, bar by bar; the closed part-measures
        # are skipped, as in R3 (what is printed of them is what the model holds, not the file's)
        res["r4"] = None
        res["r4_refused"] = None
        res["unprintable"] = False
        fmn = os.path.join(outdir, "printed.fmn")
        if not res["printed"]:
            res["unprintable"] = True
            res["unprintable_why"] = sentences(read_text(os.path.join(outdir, "unprintable.txt")) or "")[0]
        else:
            cx = os.path.join(outdir, "compiled.musicxml")
            refusal, sha = run_compile(fmn, cx)
            res["sha"] = sha
            if refusal:
                res["r4_refused"] = refusal
            elif ra is not None:
                with open(cx, "rb") as f:
                    rc = root_of_bytes(f.read())
                if rc is None:
                    res["r4_refused"] = ["the judge does not read the compiled file"]
                else:
                    rows = fact_diff(ra, rc, skip)
                    res["r4"] = [(p, bi, few(oa), few(ob), strict) for p, bi, oa, ob, strict in rows]
                    # (bars and part-measures compared: those no part-measure of which is closed
                    # are the open bars; a bar with a closed part-measure is compared in the others)
                    n_parts = len(ra.findall("part"))
                    pm_compared = [(p, b) for p in range(n_parts) for b in range(res["bars"]) if (p, b) not in skip]
                    res["r4_pm_compared"] = len(pm_compared)
                    res["r4_bars_compared"] = len({b for _, b in pm_compared})
                    res["r4_bars_open"] = len({b for b in range(res["bars"]) if all((p, b) not in skip for p in range(n_parts))})
                    res["r4_diff_pms"] = sorted({(p, bi) for p, bi, *_ in rows})
                    # (a difference that is a hint's alone: the compiled facts are those of the
                    # file written anew with every hint dropped, in that part-measure)
                    bare = os.path.join(outdir, "bare.musicxml")
                    real = None
                    if rows and os.path.exists(bare):
                        with open(bare, "rb") as f:
                            rbare = root_of_bytes(f.read())
                        if rbare is not None:
                            real = {(p, bi) for p, bi, *_ in fact_diff(rbare, rc, skip, scaled=False)}
                    res["r4_real_pms"] = None if real is None else sorted(real)
                    res["r4_hint_only"] = bool(rows) and real is not None and not real
                    # (and which hint field: the file written anew with every hint dropped but
                    # that field differs from the compiled one in that part-measure)
                    attr = {}
                    if real is not None and hints:
                        want = {(p, bi) for p, bi, *_ in rows} - real
                        for hf in sorted(f for f in os.listdir(outdir) if f.startswith("hint-") and f.endswith(".musicxml")):
                            if not want:
                                break
                            with open(os.path.join(outdir, hf), "rb") as f:
                                rv = root_of_bytes(f.read())
                            if rv is None:
                                continue
                            field = hf[len("hint-"):-len(".musicxml")]
                            for p, bi, *_ in fact_diff(rv, rc, skip, scaled=False):
                                if (p, bi) in want:
                                    attr.setdefault((p, bi), []).append(field)
                        res["r4_unlisted"] = os.path.exists(os.path.join(outdir, "hint-unlisted.txt"))
                    res["r4_attr"] = attr
                    if c_dir is not None and not skip:
                        res["fmn_text"] = read_text(fmn)
    except Exception as e:  # noqa
        res["judge_error"] = "the judge fails: " + normal(f"{type(e).__name__}: {e}")
    if names_only:
        shutil.rmtree(outdir, ignore_errors=True)
    res["secs"] = time.time() - t0
    return res


def pct(a, b):
    return f"{100.0 * a / b:.2f}%" if b else "0%"


def table(head, rows):
    out = ["| " + " | ".join(head) + " |", "|" + "|".join("---" for _ in head) + "|"]
    for r in rows:
        out.append("| " + " | ".join(str(x).replace("|", "\\|") for x in r) + " |")
    return "\n".join(out) + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("corpus")
    ap.add_argument("out")
    ap.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 4) - 2))
    ap.add_argument("--scan")
    ap.add_argument("--limit", type=int)
    ap.add_argument("--names-only", action="store_true")
    ap.add_argument("--no-build", action="store_true")
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--freeze-c")
    ap.add_argument("--check-c")
    ap.add_argument("--hints", action="store_true",
                    help="say, for each bar that differs only where a hint draws otherwise, which hint field does")
    a = ap.parse_args(argv)
    t_start = time.time()
    if not a.no_build:
        build()
    files = corpus_files(a.corpus)
    check = {}
    if a.check_c:
        for l in (read_text(os.path.join(a.check_c, "c.tsv")) or "").splitlines():
            p = l.split("\t")
            if len(p) == 2:
                check[p[0]] = p[1]
        files = [f for f in files if name_of(a.corpus, f) in check]
    if a.limit:
        files = files[:a.limit]
    os.makedirs(a.out, exist_ok=True)
    work_root = tempfile.mkdtemp(prefix="facts_check_") if a.names_only else a.out
    tasks = []
    perturb_name = None
    for f in files:
        n = name_of(a.corpus, f)
        tasks.append((f, n, os.path.join(work_root, n), a.names_only, False, a.freeze_c or a.check_c, a.hints))
    results = []
    with cf.ProcessPoolExecutor(max_workers=a.jobs) as ex:
        for i, r in enumerate(ex.map(work, tasks, chunksize=4)):
            results.append(r)
            if (i + 1) % 100 == 0:
                print(f"  {i + 1} of {len(tasks)} files", file=sys.stderr, flush=True)
    if a.selftest:
        # the first file read with a pitch: judged again with one step changed
        for t, r in zip(tasks, results):
            if r["status"] != "read":
                continue
            r2 = work((t[0], t[1], os.path.join(work_root, t[1] + "~selftest"), a.names_only, True, None, False))
            if r2.get("perturbed"):
                perturb_name = t[1]
                results[results.index(r)] = r2
                break
    if a.names_only:
        shutil.rmtree(work_root, ignore_errors=True)
    elapsed = time.time() - t_start

    rd = [r for r in results if r["status"] == "read"]
    refused = [r for r in results if r["status"] != "read"]
    bars = sum(r["bars"] for r in rd)
    pms = sum(r["pms"] for r in rd)
    bar_why = collections.Counter()
    pm_why = collections.Counter()
    for r in rd:
        bar_why.update(r["bar_why"])
        pm_why.update(r["pm_why"])
    closed_bars = sum(r["bars_closed"] for r in rd)
    closed_scores = sum(1 for r in rd if r["closed"])
    r1_fail = [r["name"] for r in rd if not r["r1_ok"]]
    judge_err = [(r["name"], r["judge_error"]) for r in rd if r["judge_error"]]
    r3_rows = [(r["name"], *row) for r in rd for row in r["r3"]]
    r3_files = sorted({x[0] for x in r3_rows})
    r3_bars = len({(x[0], x[2]) for x in r3_rows})
    r3_strictly = sum(1 for x in r3_rows if x[5])
    r4_rows = [(r["name"], *row) for r in rd if r["r4"] for row in r["r4"]]
    r4_files = sorted({x[0] for x in r4_rows})
    unprintable = [r for r in rd if r.get("unprintable")]
    r4_refused = [r for r in rd if r.get("r4_refused")]
    r4_compiled = sum(1 for r in rd if r["r4"] is not None)
    r4_hint_only = sorted(r["name"] for r in rd if r.get("r4_hint_only"))
    corpus_c = sum(1 for r in rd if r["r4"] == [] and not r["closed"])
    # R4 per bar: every printed and compiled file, closed part-measures skipped
    r4_judged = [r for r in rd if r["r4"] is not None]
    pm_compared = sum(r["r4_pm_compared"] for r in r4_judged)
    bars_compared = sum(r["r4_bars_compared"] for r in r4_judged)
    bars_open_compared = sum(r["r4_bars_open"] for r in r4_judged)
    bar_diff = {}  # (file, bar) -> {"hint": part-measures only a hint draws otherwise, "real": the others}
    for r in r4_judged:
        real = set(map(tuple, r["r4_real_pms"] or []))
        for pm in r["r4_diff_pms"]:
            d = bar_diff.setdefault((r["name"], pm[1]), {"hint": [], "real": []})
            (d["real"] if (r["r4_real_pms"] is None or pm in real) else d["hint"]).append(pm)
    bars_differ = len(bar_diff)
    bars_hint_only = sum(1 for d in bar_diff.values() if not d["real"])
    pms_differ = sum(len(r["r4_diff_pms"]) for r in r4_judged)
    pms_hint = sum(len(d["hint"]) for d in bar_diff.values())
    field_bars = collections.defaultdict(set)
    field_pms = collections.Counter()
    field_files = collections.defaultdict(set)
    field_alone = collections.Counter()
    unattributed = []
    for r in r4_judged:
        by_bar = collections.defaultdict(set)
        for pm in r["r4_diff_pms"]:
            fs = (r.get("r4_attr") or {}).get(tuple(pm))
            if fs is None:
                continue
            for f_ in fs:
                field_pms[f_] += 1
                field_files[f_].add(r["name"])
                field_bars[f_].add((r["name"], pm[1]))
                by_bar[pm[1]].add(f_)
        for b, fs in by_bar.items():
            if len(fs) == 1:
                field_alone[next(iter(fs))] += 1
    if a.hints:
        for (name, b), d in bar_diff.items():
            if d["hint"] and not d["real"]:
                attr = next(r for r in r4_judged if r["name"] == name).get("r4_attr") or {}
                if not any(tuple(pm) in attr for pm in d["hint"]):
                    unattributed.append((name, b))
    header_gap = [r for r in unprintable if (r.get("unprintable_why") or "").startswith("header gap")]
    doubted_bars = sum(r["doubted_bars"] for r in rd)
    head = (f"files {len(results)} read {len(rd)} refused {len(refused)} | bars {bars} closed: "
            f"gap {bar_why['gap']} ({pct(bar_why['gap'], bars)}) misread {bar_why['misread']} unreadable {bar_why['unreadable']} | "
            f"R1 fail {len(r1_fail)} | R3 differing part-measures {len(r3_rows)} | "
            f"R4 differing {len(r4_files)} (hint-only {len(r4_hint_only)}), unprintable {len(unprintable)} "
            f"(header gap {len(header_gap)}), refused {len(r4_refused)} | C candidates {corpus_c} | doubted bars {doubted_bars}")

    # tsv
    with open(os.path.join(a.out, "r3.tsv"), "w", encoding="utf-8", newline="\n") as f:
        if a.names_only:
            f.write("file\tdiffering part-measures\n")
            for n in r3_files:
                f.write(f"{n}\t{sum(1 for x in r3_rows if x[0] == n)}\n")
        else:
            f.write("file\tpart\tbar\tonly-in-original\tonly-in-anew\n")
            for n, p, b, oa, ob, _ in r3_rows:
                f.write(f"{n}\t{p}\t{b}\t{oa}\t{ob}\n")
    with open(os.path.join(a.out, "r4.tsv"), "w", encoding="utf-8", newline="\n") as f:
        if a.names_only:
            f.write("file\tdiffering part-measures\n")
            for n in r4_files:
                f.write(f"{n}\t{sum(1 for x in r4_rows if x[0] == n)}\n")
        else:
            f.write("file\tpart\tbar\tonly-in-original\tonly-in-compiled\n")
            for n, p, b, oa, ob, _ in r4_rows:
                f.write(f"{n}\t{p}\t{b}\t{oa}\t{ob}\n")

    with open(os.path.join(a.out, "doubts.tsv"), "w", encoding="utf-8", newline="\n") as f:
        if a.names_only:
            f.write("file\tdoubted bars\tdoubts\n")
            for r in rd:
                if r["doubts"]:
                    f.write(f"{r['name']}\t{r['doubted_bars']}\t{len(r['doubts'])}\n")
        else:
            f.write("file\texporter\tpart\tbar\tkind\tmissing\thow\tline\n")
            for r in rd:
                for p_, b_, kind, missing, how, line in r["doubts"]:
                    f.write(f"{r['name']}\t{r['software']}\t{p_}\t{b_}\t{kind}\t{missing}\t{how}\t{line}\n")

    # the gap table
    gap = {}
    for r in rd:
        for (why, what), c in r["cats"].items():
            if why != "gap":
                continue
            g = gap.setdefault(what, {"inst": 0, "bars": 0, "scores": 0, "alone": 0, "example": None})
            g["inst"] += c["inst"]
            g["bars"] += c["bars"]
            g["alone"] += c["alone"]
            g["scores"] += 1
            if g["example"] is None:
                g["example"] = (r["name"], *c["example"])
    scan = {}
    if a.scan:
        with open(a.scan, encoding="utf-8") as f:
            for k, v in json.load(f)["categories"].items():
                if k.startswith("G:"):
                    scan[k[2:]] = v
    L = []
    L.append("# The reader over a corpus, judged by the facts\n")
    L.append(f"`{head}`\n")
    L.append(f"{len(results)} files, {len(rd)} read, {len(refused)} refused whole; {bars} bars, {pms} part-measures. "
             f"Run time {elapsed:.0f} s on {a.jobs} jobs ({100 * elapsed / max(1, len(results)):.1f} s per 100 files).\n")
    if a.names_only:
        L.append("Names only: no fact, no reason's content and no path inside a file is in this report.\n")
    if perturb_name:
        L.append(f"**Selftest**: one pitch of `{perturb_name}`'s anew text was changed before R3 judged it; "
                 "the R3 numbers below include that difference.\n")
    L.append("## The laws\n")
    L.append(table(["law", "result"], [
        ["R1 the file written back is the file", f"{len(rd) - len(r1_fail)} of {len(rd)} files hold; failing: {', '.join(r1_fail[:30]) or 'none'}"],
        ["R3 anew facts = the file's, closed measures skipped", f"{len(r3_rows)} differing part-measures in {r3_bars} bars of {len(r3_files)} files "
         f"({len(r3_rows) - r3_strictly} of the part-measures differ only in accidentals shown); the judge could not judge {len(judge_err)} files"],
        ["R4 printed and compiled facts = the file's, per bar, closed part-measures skipped",
         f"{r4_compiled} files compiled and compared, {len(r4_files)} differ ({len(r4_rows)} part-measures), "
         f"{len(r4_hint_only)} of them only where a hint draws otherwise; "
         f"{len(unprintable)} unprintable ({len(header_gap)} for a header gap), {len(r4_refused)} refused by the compiler; "
         f"{bars_compared} bars compared, {bars_differ} differ ({bars_hint_only} only where a hint draws otherwise)"],
    ]))
    if r1_fail or r3_files or r4_files or judge_err:
        L.append("Files failing: " + "; ".join(filter(None, [
            f"R3: {', '.join(r3_files[:30])}" if r3_files else "", f"R4 (more than hints): {', '.join(n for n in r4_files if n not in r4_hint_only)}" if r4_files else "",
            f"judge: {', '.join(n for n, _ in judge_err[:30])}" if judge_err else ""])) + "\n")
    if judge_err and not a.names_only:
        cnt = collections.Counter(e for _, e in judge_err)
        L.append(table(["the judge could not judge", "files"], cnt.most_common(10)))
    L.append("## Closed\n")
    L.append(table(["", "bars", "% of bars", "part-measures", "% of part-measures", "scores", "% of scores"], [
        ["closed (any)", closed_bars, pct(closed_bars, bars), sum(pm_why.values()), pct(sum(pm_why.values()), pms), closed_scores, pct(closed_scores, len(rd))],
        *[[f"closed {w} (bar counted under the first of gap, misread, unreadable)", bar_why[w], pct(bar_why[w], bars), pm_why[w], pct(pm_why[w], pms),
           sum(1 for r in rd if r["pm_why"][w]), pct(sum(1 for r in rd if r["pm_why"][w]), len(rd))] for w in ("gap", "misread", "unreadable")],
    ]))
    L.append("## Closed for a gap, by what\n")
    L.append("Instances are the lines of closed.tsv (one a closed part-measure, so equal to part-measures). "
             "Percentages are of the bars and scores read. Examples are `file Pn bN`, positions from 1. "
             + ("The scan's bars are its own count for the category of the same name.\n" if scan else "\n"))
    rows = []
    for what, g in sorted(gap.items(), key=lambda kv: (-kv[1]["bars"], kv[0])):
        ex_ = g["example"]
        row = [what, g["inst"], g["inst"], g["bars"], pct(g["bars"], bars), g["scores"], pct(g["scores"], len(rd)), g["alone"],
               "" if a.names_only else f"{ex_[0]} P{ex_[1] + 1} b{ex_[2] + 1}"]
        if scan:
            row.insert(4, scan[what]["bars"] if what in scan else "-")
        rows.append(row)
    heads = ["what", "instances", "part-measures", "bars", "% bars", "scores", "% scores", "bars it alone closes", "example"]
    if scan:
        heads.insert(4, "scan's bars")
    L.append(table(heads, rows) if rows else "none\n")
    if scan:
        only_scan = [(k, v["bars"]) for k, v in scan.items() if k not in gap]
        only_ours = [(k, g["bars"]) for k, g in gap.items() if k not in scan]
        L.append("### Categories only one side has\n")
        L.append(table(["category", "side", "bars"], [[k, "the scan only", b] for k, b in sorted(only_scan, key=lambda x: -x[1])]
                       + [[k, "this reader only", b] for k, b in sorted(only_ours, key=lambda x: -x[1])]) if only_scan or only_ours else "none\n")
    if not a.names_only:
        for why in ("misread", "unreadable"):
            agg = collections.Counter()
            for r in rd:
                for (w_, what), c in r["cats"].items():
                    if w_ == why:
                        agg[what] += c["inst"]
            if agg:
                L.append(f"## Closed {why}, by what (first words, normalised)\n")
                L.append(table(["what", "part-measures"], agg.most_common(30)))
    L.append("## Doubted\n")
    L.append("A span's end with no partner in the file (a start never stopped, a stop never started) is read as best the "
             "reader can (ended on the slur's last `continue`, or said alone) and its bar doubted: open, flagged for a person "
             "to confirm. A tie's end alone is doubted only where no convention explains it (a seam of the playing order, "
             "a tie left to ring). Bars are distinct (file, bar); a bar is counted under each kind it has.\n")
    doubts_all = [(r["name"], *d) for r in rd for d in r["doubts"]]
    by_kind = collections.defaultdict(lambda: [set(), 0])
    for n, p_, b_, kind, missing, how, _ in doubts_all:
        k_ = f"{kind}, {missing} missing, {'ended on its last continue' if how == 'continue' else 'said alone'}"
        by_kind[k_][0].add((n, b_))
        by_kind[k_][1] += 1
    lone_ties = sum(r["lone_ties"] for r in rd)
    tie_doubts = sum(1 for d in doubts_all if d[3] == "tie")
    L.append(f"Doubted bars {doubted_bars} of {bars} ({pct(doubted_bars, bars)}) in "
             f"{sum(1 for r in rd if r['doubts'])} files; doubts {len(doubts_all)}. Tie ends said alone {lone_ties}: "
             f"{tie_doubts} doubted, {lone_ties - tie_doubts} explained by a convention.\n")
    L.append(table(["kind", "bars", "doubts"], [[k_, len(v[0]), v[1]] for k_, v in
                                                 sorted(by_kind.items(), key=lambda kv: (-len(kv[1][0]), kv[0]))]) if by_kind else "none\n")
    if not a.names_only:
        by_soft = collections.defaultdict(lambda: [0, 0, 0, collections.Counter()])
        for r in rd:
            v = by_soft[r["software"]]
            v[0] += 1
            v[1] += r["bars"]
            v[2] += r["doubted_bars"]
            for d in r["doubts"]:
                v[3][d[2]] += 1
        L.append("### Doubted bars by exporter\n")
        L.append(table(["exporter", "files", "bars", "doubted bars", "% bars", "doubts by kind"],
                       [[s_, v[0], v[1], v[2], pct(v[2], v[1]), ", ".join(f"{k_} {c}" for k_, c in v[3].most_common())]
                        for s_, v in sorted(by_soft.items(), key=lambda kv: (-kv[1][2], kv[0]))]))
    L.append("## Whole files refused\n")
    if refused:
        cnt = collections.Counter(r["why"] for r in refused)
        L.append(table(["reason (digits and quoted names normalised)", "files"], cnt.most_common(30)))
        pan = [r["name"] for r in refused if r["status"] == "panic"]
        if pan:
            L.append(f"Panics or timeouts: {', '.join(pan[:30])}\n")
    else:
        L.append("none\n")
    L.append("## R4 per bar\n")
    L.append("The printed text is compiled and its facts are compared with the file's part-measure by part-measure; "
             "the closed part-measures are skipped (what is printed of them is what the model holds, not what the file says), "
             "the others are compared, so a score with a closed measure is judged in its open bars. A bar is *open* if no "
             "part's measure of it is closed. A bar differs if any compared part-measure of it does; it differs *only where "
             "a hint draws otherwise* if each such part-measure has the facts of the file written anew with every hint "
             "dropped (`bare.musicxml`).\n")
    L.append(table(["", "files", "part-measures", "bars"], [
        ["judged (printed, compiled)", len(r4_judged), pm_compared, bars_compared],
        ["  of which bars open in every part", "", "", bars_open_compared],
        ["differing", len(r4_files), pms_differ, bars_differ],
        ["differing only where a hint draws otherwise", len(r4_hint_only), pms_hint, bars_hint_only],
        ["differing for more", len([r for r in r4_judged if r["r4_diff_pms"] and not r.get("r4_hint_only")]),
         pms_differ - pms_hint, bars_differ - bars_hint_only],
    ]))
    with_closed = [r for r in r4_judged if r["closed"]]
    L.append(f"Scores with a closed measure judged: {len(with_closed)} of {len([r for r in rd if r['closed']])}; "
             f"their part-measures compared: {sum(r['r4_pm_compared'] for r in with_closed)}, differing: "
             f"{sum(len(r['r4_diff_pms']) for r in with_closed)}.\n")
    if a.hints:
        L.append("### Bars that differ only where a hint draws otherwise, by hint field\n")
        L.append("A part-measure is under a field if the file written anew with every hint dropped but that field "
                 "differs from the compiled file there (so each field is judged alone: two fields that only together "
                 "draw a bar otherwise are under neither). `bars` are distinct (file, bar); `alone` are bars whose "
                 "part-measures all point to that one field.\n")
        rows_ = sorted(field_bars, key=lambda f_: (-len(field_bars[f_]), f_))
        L.append(table(["hint field", "bars", "part-measures", "files", "bars it alone draws otherwise"],
                       [[f_, len(field_bars[f_]), field_pms[f_], len(field_files[f_]), field_alone[f_]] for f_ in rows_]) if rows_ else "none\n")
        L.append(f"Hint-only bars no single field draws otherwise: {len(unattributed)}"
                 + ("" if a.names_only else (": " + ", ".join(f"{n} b{b + 1}" for n, b in unattributed[:30]))) + ".\n")
        if any(r.get("r4_unlisted") for r in rd):
            L.append("Some score holds a hint no listed field restores (a field added to the model and not to read_foreign.rs): "
                     + ", ".join(r["name"] for r in rd if r.get("r4_unlisted")) + ".\n")
    L.append("## R4: files unprintable and refused by the compiler\n")
    if unprintable:
        cnt = collections.Counter(r["unprintable_why"] for r in unprintable)
        L.append(table(["the printer's words", "files"], cnt.most_common(30)))
    cnt = collections.Counter(s for r in r4_refused for s in r["r4_refused"])
    if cnt:
        L.append(table(["the compiler's sentence (a file counts under each of its sentences)", "files"], cnt.most_common(30)))
    if not unprintable and not cnt:
        L.append("none\n")
    with open(os.path.join(a.out, "report.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(L))

    # corpus C
    if a.freeze_c:
        os.makedirs(a.freeze_c, exist_ok=True)
        n = 0
        with open(os.path.join(a.freeze_c, "c.tsv"), "w", encoding="utf-8", newline="\n") as f:
            for r in rd:
                if r["closed"] == 0 and r.get("sha"):
                    with open(os.path.join(a.freeze_c, r["name"] + ".fmn"), "w", encoding="utf-8", newline="\n") as g:
                        g.write(r["fmn_text"])
                    f.write(f"{r['name']}\t{r['sha']}\n")
                    n += 1
        print(f"corpus C frozen: {n} files in {a.freeze_c}")
    print(head)
    summary = {"files": len(results), "read": len(rd), "refused": len(refused),
               "panic": [r["name"] for r in refused if r["status"] == "panic"],
               "closed": {w_: bar_why[w_] for w_ in ("gap", "misread", "unreadable")}, "r1_fail": r1_fail,
               "r3": len(r3_rows), "judge_error": len(judge_err), "head": head, "doubted": doubted_bars,
               "r4": (bars_compared, bars_differ, bars_hint_only, len(unprintable), len(r4_refused))}
    if a.check_c:
        differ = []
        byname = {r["name"]: r for r in results}
        for n, sha in check.items():
            r = byname.get(n)
            if r is None:
                if not a.limit:
                    differ.append(n)
                continue
            old = read_text(os.path.join(a.check_c, n + ".fmn"))
            if r["status"] != "read" or r["closed"] or r.get("sha") != sha or r.get("fmn_text") != old:
                differ.append(n)
        print("corpus C: " + ("SAME" if not differ else "DIFFERENT") + f" ({len(check) - len(differ)} of {len(check)} files the same)")
        for n in differ[:50]:
            print("  differs:", n)
        sys.exit(1 if differ else 0)
    return summary


def law(golden):
    """`facts_check.py --law GOLDEN`: the catalogue beside GOLDEN (GOLDEN/../catalogue/xml) through the reader,
    judged by the facts. It holds when every file reads, R1 fails 0, R3 differs 0, the judge judges every file,
    nothing panics, and the closed bars (gap, misread, unreadable) are not above the figures of `facts` in
    baseline.tsv. Lines starting `note: ` are for same.py to say; the last line is SAME or DIFFERENT. Where the
    catalogue is not there, it says so and holds."""
    corpus = os.path.join(os.path.dirname(os.path.abspath(golden)), "catalogue", "xml")
    if not os.path.isdir(corpus) or not corpus_files(corpus):
        print("note: facts_check: catalogue not found, skipped")
        print("SAME")
        return 0
    base = {}
    for l in (read_text(os.path.join(os.path.dirname(os.path.abspath(__file__)), "baseline.tsv")) or "").splitlines():
        f = l.split("\t")
        if len(f) == 3 and f[0] == "facts" and f[2].isdigit():
            base[f[1]] = int(f[2])
    out = tempfile.mkdtemp(prefix="facts_law_")
    t0 = time.time()
    try:
        summ = main([corpus, out, "--names-only"])
    finally:
        shutil.rmtree(out, ignore_errors=True)
    bad = []
    if summ["read"] != summ["files"]:
        bad.append(f"{summ['files'] - summ['read']} files do not read")
    if summ["panic"]:
        bad.append(f"{len(summ['panic'])} panic or time out: {', '.join(summ['panic'][:10])}")
    if summ["r1_fail"]:
        bad.append(f"R1 fails on {len(summ['r1_fail'])} files: {', '.join(summ['r1_fail'][:10])}")
    if summ["r3"]:
        bad.append(f"R3 differs on {summ['r3']} part-measures")
    if summ["judge_error"]:
        bad.append(f"the judge could not judge {summ['judge_error']} files")
    for w_ in ("gap", "misread", "unreadable"):
        if w_ not in base:
            bad.append(f"baseline.tsv has no `facts {w_}` figure")
        elif summ["closed"][w_] > base[w_]:
            bad.append(f"bars closed for {w_}: {summ['closed'][w_]}, above the recorded {base[w_]}")
    better = [f"{w_} {summ['closed'][w_]} (recorded {base[w_]})" for w_ in base if w_ in summ["closed"] and summ["closed"][w_] < base[w_]]
    print(f"note: facts_check ({time.time() - t0:.0f} s): {summ['head']}")
    if better:
        print("note: facts_check: closed bars fewer than recorded: " + ", ".join(better) + ": lower the figures in baseline.tsv")
    for b in bad:
        print("facts_check: " + b)
    print("DIFFERENT" if bad else "SAME")
    return 1 if bad else 0


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--law":
        sys.exit(law(sys.argv[2]))
    main()
