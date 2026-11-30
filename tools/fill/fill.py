"""Filling the bars the PDF reader left unread, from their picture.

The reader (fm-vector) leaves a staff's bar it cannot time as a bar's rest and says where it is and
what it saw in it: every notehead's pitch, which is sure, and each note's length by its head, flags,
beams and dots. What it could not make out is how the notes share the bar (voices, hidden rests,
tuplets), and sometimes which of a part's two staves a note between them is on. A reader of
pictures (a person, or a model) can: it is shown the bar cut from the PDF, across the part's staves,
with what the reader saw, and writes the lines of .fmn. The answer is kept only if it holds up: the
score compiles with it (every voice fills the bar), and its notes across the part's staves are the
noteheads the reader saw there, pitch for pitch. Else the bar stays a rest.

  fill.py requests READING.log READING.fmn SCORE.pdf DIR
        one request per part's bar with an unread staff into DIR: NNN.json (the bar, the part's
        staves and which are unread, the time and key, what was seen on each, the bar as read) and
        NNN.png (the bar across the part's staves, with the bars beside it)
  fill.py try DIR/NNN.json ANSWER.txt
        would this answer be kept? Prints ACCEPTED, or REFUSED and why.
  fill.py apply READING.fmn DIR OUT.fmn [OUT.musicxml]
        the reading with every kept answer (DIR/NNN.answer.txt) in place; prints which were kept

The reading's log is what `read_pdf` printed (its `unread` lines). Needs pdftoppm (poppler) for the
pictures and the `compile` example of fm-transcribe built (cargo build --release --examples);
COMPILE names it if it is elsewhere.

An answer is the voice lines of that bar as they would stand in the .fmn, for every unread staff
of the part, and for a staff that was read too if a note must move from or to it:

    P.1: c5/4 d5 e5/2
    P.1/2: g4/1
"""
import json, os, re, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""
COMPILE = os.environ.get("COMPILE", os.path.join(REPO, "target", "release", "examples", "compile" + EXE))
OTTAVA = {"\\8va": 1, "\\8vb": -1, "\\15ma": 2, "\\15mb": -2, "\\loco": 0}


def unread_of(log):
    out = []
    for l in open(log, encoding="utf-8"):
        if not l.startswith("unread\t"):
            continue
        p = l.rstrip("\n").split("\t")
        if len(p) < 11:
            continue  # no place: lost before it was known
        beside = {}
        for b in (p[11].split(" || ") if len(p) > 11 and p[11] else []):
            st, y0, y1, seen = b.split("|", 3)
            beside[st] = {"y0": float(y0), "y1": float(y1), "seen": [s for s in seen.split("; ") if s]}
        out.append({"bar": p[1], "staff": p[2], "why": re.sub(r"^bar -?\d+, [\w.]+: ", "", p[3]),
                    "page": int(p[4]), "x0": float(p[5]), "x1": float(p[6]), "y0": float(p[7]), "y1": float(p[8]),
                    "time": p[9], "seen": [s for s in p[10].split("; ") if s], "beside": beside})
    return out


def bar_block(lines, bar):
    """(start, end) of the lines of bar `bar` in the .fmn, its `bar` line included."""
    a = b = None
    for i, l in enumerate(lines):
        if l.startswith("bar "):
            if a is not None:
                b = i
                break
            if l.split()[1] == bar:
                a = i
    if a is None:
        return None
    return a, (b if b is not None else len(lines))


def base_of(label):
    """The staff of a line's label (`P.1`, `P.1/2`, `V lyrics`)."""
    return label.split()[0].split("/")[0]


def state_before(lines, upto, staves):
    """The key in force, and each staff's ottava (octaves up) at the bar's start."""
    key, ott = None, {s: 0 for s in staves}
    for l in lines[:upto]:
        if l.startswith("key "):
            key = l.strip()
        elif ":" in l and not l.startswith(("bar ", "part ", "title", "composer")):
            st = base_of(l.split(":")[0])
            if st in ott:
                for t in l.split(":", 1)[1].split():
                    if t in OTTAVA:
                        ott[st] = OTTAVA[t]
    return key, ott


def requests(log, fmn, pdf, out):
    os.makedirs(out, exist_ok=True)
    lines = open(fmn, encoding="utf-8").read().split("\n")
    by_bar = {}
    for u in unread_of(log):
        part = u["staff"].split(".")[0]
        by_bar.setdefault((u["bar"], part), []).append(u)
    n = 0
    for (bar, part), us in by_bar.items():
        blk = bar_block(lines, bar)
        if blk is None:
            continue
        staves = {}
        for u in us:
            staves[u["staff"]] = {"unread": True, "why": u["why"], "seen": u["seen"], "y0": u["y0"], "y1": u["y1"]}
        for u in us:
            for st, b in u["beside"].items():
                staves.setdefault(st, {"unread": False, "seen": b["seen"], "y0": b["y0"], "y1": b["y1"]})
        if not any(s["seen"] for s in staves.values()):
            continue
        u = us[0]
        key, ott = state_before(lines, blk[0], staves)
        # (a key that changes with this bar is said on a line of its own in the bar)
        for l in lines[blk[0]:blk[1]]:
            if l.startswith("key "):
                key = l.strip()
        for st in staves:
            staves[st]["ottava"] = ott[st]
        n += 1
        name = f"{n:03}"
        sp = (u["y1"] - u["y0"]) / 4
        top = min(s["y0"] for s in staves.values())
        bottom = max(s["y1"] for s in staves.values())
        w = u["x1"] - u["x0"]
        r = max(110, min(300, 900 * 72 / max(w, 40)))
        k = r / 72
        pad_x, pad_y = 0.35 * w + 3 * sp, 10 * sp
        subprocess.run(["pdftoppm", "-png", "-r", f"{r:.0f}", "-singlefile", "-f", str(u["page"]), "-l", str(u["page"]),
                        "-x", str(max(0, int((u["x0"] - pad_x) * k))), "-y", str(max(0, int((top - pad_y) * k))),
                        "-W", str(int((w + 2 * pad_x) * k)), "-H", str(int((bottom - top + 2 * pad_y) * k)),
                        pdf, os.path.join(out, name)], check=True)
        req = {"bar": bar, "part": part, "time": u["time"], "key": key,
               "staves": {st: staves[st] for st in sorted(staves)},
               "bar_as_read": lines[blk[0]:blk[1]],
               "reading": os.path.abspath(fmn),
               "image": os.path.abspath(os.path.join(out, name + ".png"))}
        json.dump(req, open(os.path.join(out, name + ".json"), "w", encoding="utf-8"), indent=1)
    print("requests:", n)


def answer_lines(path, req):
    """The answer's voice lines by staff, or why it is not one."""
    lines = [l.strip() for l in open(path, encoding="utf-8").read().split("\n")
             if l.strip() and not l.strip().startswith(("#", "```"))]
    if not lines:
        return None, "no lines"
    by = {}
    for l in lines:
        if ":" not in l or "lyrics" in l.split(":")[0] or base_of(l.split(":")[0]) not in req["staves"]:
            return None, f"a line that is not a voice of {' or '.join(req['staves'])}: {l[:60]}"
        by.setdefault(base_of(l.split(":")[0]), []).append(l)
    for st, s in req["staves"].items():
        if s["unread"] and st not in by:
            return None, f"no line for {st}, which is to be read"
    return by, None


def heads_of(tokens, ottava=0):
    """The noteheads a voice line's tokens write, as they stand on the staff: [(letter, octave)].
    Under an ottava line the .fmn has the pitches as they sound, the staff an octave off."""
    notes = []
    for t in re.findall(r'(?:gs?a?:)?<[^>]*>\S*|[_^]?"[^"]*"|\S+', tokens):
        if t in OTTAVA or (t.endswith(":voice") and t[:-6] in OTTAVA):
            # (an ottava over this voice alone, `\8vb:voice`, is this line's all the same)
            ottava = OTTAVA[t.removesuffix(":voice")]
            continue
        if t.startswith(("\\", '"', '^"', '_"')) or t == "}" or re.fullmatch(r"\d+:\d+\{", t):
            continue
        body = re.sub(r"^gs?a?:", "", t)
        m = re.match(r"<([^>]*)>|([a-g])(?:ss|ff|s|f|n)?(-?\d)", body)
        if not m:
            continue
        ps = re.findall(r"([a-g])(?:ss|ff|s|f|n)?(-?\d)", m.group(1) if m.group(1) is not None else body[:m.end()])
        notes.extend((l, int(o) - ottava) for l, o in ps)
    return notes


def seen_heads(seen):
    notes = []
    for s in seen:
        what = s.split(": ", 1)[1]
        if what.startswith(("rest", "a bar's rest")):
            continue
        names = re.split(r" stem | no stem", what)[0].split()
        notes.extend((n[0], int(n[1:])) for n in names if re.fullmatch(r"[a-g]-?\d", n))
    return notes


def judge(req, answer_path):
    """(the reading with the answer in place, None) or (None, why not)."""
    by, why = answer_lines(answer_path, req)
    if by is None:
        return None, why
    text = open(req["reading"], encoding="utf-8").read()
    lines = text.split("\n")
    blk = bar_block(lines, req["bar"])
    if blk is None:
        return None, "the bar is not in the reading"
    # the part's noteheads in the bar: what was seen on every staff of it against what the answer
    # writes, with the staves it leaves alone as they were read
    want, got = [], []
    for st, s in req["staves"].items():
        want += seen_heads(s["seen"])
        if st in by:
            for l in by[st]:
                got += heads_of(l.split(":", 1)[1], s.get("ottava", 0))
        else:
            # (left as read: it holds what was seen on it)
            got += seen_heads(s["seen"])
    if sorted(got) != sorted(want):
        fmt = lambda ps: " ".join(f"{l}{o}" for l, o in sorted(ps))
        return None, f"its notes are not the noteheads seen on the part's staves: seen [{fmt(want)}], written [{fmt(got)}]"
    out, placed = [], set()
    for i, l in enumerate(lines):
        st = base_of(l.split(":")[0]) if ":" in l and blk[0] < i < blk[1] else None
        if st in by:
            if "lyrics" in l.split(":")[0]:
                out.append(l)
            elif st not in placed:
                out.extend(by[st])
                placed.add(st)
            continue
        out.append(l)
    if placed != set(by):
        return None, "a staff with no line in that bar"
    new = "\n".join(out)
    with tempfile.NamedTemporaryFile("w", suffix=".fmn", delete=False, encoding="utf-8") as f:
        f.write(new)
    try:
        r = subprocess.run([COMPILE, f.name], capture_output=True, text=True, encoding="utf-8", errors="replace")
    finally:
        os.unlink(f.name)
    if r.returncode != 0:
        return None, (r.stdout.strip().splitlines() or ["does not compile"])[-1]
    return new, None


def apply(fmn, reqs, out_fmn, out_xml=None):
    text = open(fmn, encoding="utf-8").read()
    kept = []
    for f in sorted(os.listdir(reqs)):
        if not f.endswith(".json"):
            continue
        ans = os.path.join(reqs, f[:-5] + ".answer.txt")
        if not os.path.exists(ans):
            continue
        req = json.load(open(os.path.join(reqs, f), encoding="utf-8"))
        # each answer is judged against the reading as filled so far
        tmp = out_fmn + ".tmp"
        open(tmp, "w", encoding="utf-8").write(text)
        req["reading"] = tmp
        new, why = judge(req, ans)
        os.unlink(tmp)
        staves = [st for st, s in req["staves"].items() if s["unread"]]
        if new is not None:
            text = new
            for st in staves:
                kept.append((req["bar"], st))
                print(f"kept\t{req['bar']}\t{st}")
        else:
            for st in staves:
                print(f"left\t{req['bar']}\t{st}\t{why}")
    open(out_fmn, "w", encoding="utf-8").write(text)
    if out_xml:
        subprocess.run([COMPILE, out_fmn, out_xml], check=True, capture_output=True)
    return kept


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "requests":
        requests(*sys.argv[2:6])
    elif cmd == "try":
        req = json.load(open(sys.argv[2], encoding="utf-8"))
        new, why = judge(req, sys.argv[3])
        print("ACCEPTED" if new is not None else f"REFUSED: {why}")
    elif cmd == "apply":
        apply(*sys.argv[2:6])
    else:
        sys.exit(__doc__)
