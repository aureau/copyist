"""Filling the bars the PDF reader left unread, from their picture.

The reader (fm-vector) leaves a staff's bar it cannot time as a bar's rest and says where it is and
what it saw in it: every notehead's pitch, which is sure, and each note's length by its head, flags,
beams and dots. What it could not make out is how the notes share the bar (voices, hidden rests,
tuplets). A reader of pictures (a person, or a model) can: it is shown the bar cut from the PDF
with what the reader saw, and writes the staff's line or lines of .fmn. The answer is kept only if
it holds up: the score compiles with it (every voice fills the bar), and its notes are the
noteheads the reader saw, pitch for pitch. Else the bar stays a rest.

  fill.py requests READING.log READING.fmn SCORE.pdf DIR
        one request per unread staff's bar into DIR: NNN.json (the bar, its staff, the time and key,
        what was seen, the bar as read on its other staves) and NNN.png (the bar, with the bars
        beside it and the staves above and below)
  fill.py try DIR/NNN.json ANSWER.txt
        would this answer be kept? Prints ACCEPTED, or REFUSED and why.
  fill.py apply READING.fmn DIR OUT.fmn [OUT.musicxml]
        the reading with every kept answer (DIR/NNN.answer.txt) in place; prints which were kept

The reading's log is what `read_pdf` printed (its `unread` lines). Needs pdftoppm (poppler) for the
pictures and the `compile` example of fm-transcribe built (cargo build --release --examples);
COMPILE names it if it is elsewhere.

An answer is the staff's voice lines for that bar as they would stand in the .fmn, e.g.

    P.1: c5/4 d5 e5/2
    P.1/2: g4/1
"""
import json, os, re, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""
COMPILE = os.environ.get("COMPILE", os.path.join(REPO, "target", "release", "examples", "compile" + EXE))
STEPS = "cdefgab"


def unread_of(log):
    out = []
    for l in open(log, encoding="utf-8"):
        if not l.startswith("unread\t"):
            continue
        p = l.rstrip("\n").split("\t")
        if len(p) < 11:
            continue  # no place: lost before it was known
        out.append({"bar": p[1], "staff": p[2], "why": re.sub(r"^bar -?\d+, [\w.]+: ", "", p[3]),
                    "page": int(p[4]), "x0": float(p[5]), "x1": float(p[6]), "y0": float(p[7]), "y1": float(p[8]),
                    "time": p[9], "seen": [s for s in p[10].split("; ") if s]})
    return out


def bar_block(text, bar):
    """(start, end) of the lines of bar `bar` in the .fmn, its `bar` line included."""
    lines = text.split("\n")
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


def key_at(text, bar):
    """The last `key` line at or before the bar."""
    key = None
    for l in text.split("\n"):
        if l.startswith("key "):
            key = l.strip()
        if l.startswith("bar ") and l.split()[1] == bar:
            # (a key line inside the bar's block follows its `bar` line)
            continue
    lines = text.split("\n")
    blk = bar_block(text, bar)
    key = None
    for l in lines[:blk[1]] if blk else lines:
        if l.startswith("key "):
            key = l.strip()
    return key


def requests(log, fmn, pdf, out):
    os.makedirs(out, exist_ok=True)
    text = open(fmn, encoding="utf-8").read()
    n = 0
    for u in unread_of(log):
        blk = bar_block(text, u["bar"])
        if blk is None or not u["seen"]:
            continue
        lines = text.split("\n")
        n += 1
        name = f"{n:03}"
        sp = (u["y1"] - u["y0"]) / 4
        w = u["x1"] - u["x0"]
        r = max(110, min(300, 900 * 72 / max(w, 40)))
        k = r / 72
        pad_x, pad_y = 0.35 * w + 3 * sp, 9 * sp
        subprocess.run(["pdftoppm", "-png", "-r", f"{r:.0f}", "-singlefile", "-f", str(u["page"]), "-l", str(u["page"]),
                        "-x", str(max(0, int((u["x0"] - pad_x) * k))), "-y", str(max(0, int((u["y0"] - pad_y) * k))),
                        "-W", str(int((w + 2 * pad_x) * k)), "-H", str(int((u["y1"] - u["y0"] + 2 * pad_y) * k)),
                        pdf, os.path.join(out, name)], check=True)
        req = dict(u)
        req.update({
            "reading": os.path.abspath(fmn),
            "image": os.path.abspath(os.path.join(out, name + ".png")),
            "key": key_at(text, u["bar"]),
            "bar_as_read": lines[blk[0]:blk[1]],
        })
        json.dump(req, open(os.path.join(out, name + ".json"), "w", encoding="utf-8"), indent=1)
    print("requests:", n)


def mine(label, staff):
    """Whether a line's label (`P.1`, `P.1/2`, `V lyrics`) is of the staff."""
    base = label.split()[0].split("/")[0]
    return base == staff


def spliced(text, bar, staff, answer):
    blk = bar_block(text, bar)
    if blk is None:
        return None, "the bar is not in the reading"
    lines = text.split("\n")
    out, placed = [], False
    for i, l in enumerate(lines):
        if blk[0] < i < blk[1] and ":" in l and mine(l.split(":")[0], staff):
            if not placed:
                out.extend(answer)
                placed = True
            continue
        out.append(l)
    if not placed:
        return None, "the staff has no line in that bar"
    return "\n".join(out), None


def answer_lines(path, staff):
    """The answer's voice lines of the staff, or why it is not one."""
    lines = [l.strip() for l in open(path, encoding="utf-8").read().split("\n") if l.strip() and not l.strip().startswith(("#", "```"))]
    if not lines:
        return None, "no lines"
    for l in lines:
        if ":" not in l or not mine(l.split(":")[0], staff) or "lyrics" in l.split(":")[0]:
            return None, f"a line that is not a voice of {staff}: {l[:60]}"
    return lines, None


def heads_of(tokens):
    """The noteheads a voice line's tokens write: [(letter, octave)], grace notes apart."""
    notes, graces = [], []
    for t in re.findall(r'(?:gs?a?:)?<[^>]*>\S*|[_^]?"[^"]*"|\S+', tokens):
        if t.startswith(("\\", '"', '^"', '_"')) or t == "}" or re.fullmatch(r"\d+:\d+\{", t):
            continue
        g = re.match(r"gs?a?:", t)
        body = t[g.end():] if g else t
        m = re.match(r"<([^>]*)>|([a-g])(?:ss|ff|s|f|n)?(-?\d)", body)
        if not m:
            continue
        ps = re.findall(r"([a-g])(?:ss|ff|s|f|n)?(-?\d)", m.group(1) if m.group(1) is not None else body[:m.end()])
        (graces if g else notes).extend((l, int(o)) for l, o in ps)
    return notes, graces


def seen_heads(seen):
    notes, graces = [], []
    for s in seen:
        what = s.split(": ", 1)[1]
        if what.startswith(("rest", "a bar's rest")):
            continue
        names = what.split(" stem ")[0].split(" no stem")[0].split()
        ps = [(n[0], int(n[1:])) for n in names if re.fullmatch(r"[a-g]-?\d", n)]
        (graces if ", small" in what else notes).extend(ps)
    return notes, graces


def judge(req, answer_path):
    """(the reading with the answer in place, None) or (None, why not)."""
    lines, why = answer_lines(answer_path, req["staff"])
    if lines is None:
        return None, why
    got_n, got_g = [], []
    for l in lines:
        n, g = heads_of(l.split(":", 1)[1])
        got_n += n
        got_g += g
    want_n, want_g = seen_heads(req["seen"])
    # small notes may be grace notes or cue notes: counted with the others
    if sorted(got_n + got_g) != sorted(want_n + want_g):
        fmt = lambda ps: " ".join(f"{l}{o}" for l, o in sorted(ps))
        return None, f"its notes are not the noteheads seen: seen [{fmt(want_n + want_g)}], written [{fmt(got_n + got_g)}]"
    text = open(req["reading"], encoding="utf-8").read()
    new, why = spliced(text, req["bar"], req["staff"], lines)
    if new is None:
        return None, why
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
        if new is not None:
            text = new
            kept.append((req["bar"], req["staff"]))
            print(f"kept\t{req['bar']}\t{req['staff']}")
        else:
            print(f"left\t{req['bar']}\t{req['staff']}\t{why}")
    open(out_fmn, "w", encoding="utf-8").write(text)
    if out_xml:
        subprocess.run([COMPILE, out_fmn, out_xml], check=True, capture_output=True)
    return kept


if __name__ == "__main__":
    cmd = sys.argv[1]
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
