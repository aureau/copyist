"""styles.py STYLE...: a set engraved in other styles (measure.py engrave/read/score STYLE), each
held against the same scores as first engraved: does the reader lean on one engraver's defaults?
GENDIR and GENOUT as measure.py takes them.

A row a style: its scores, staves' bars, right, wrong, unread, the rest (refused, miscounted,
misaligned), the share right of the bars given as read, the scores whole and right; then the same
for those scores as first engraved, and how the staves' bars moved from that engraving to the
style's (a bar is named by score, bar number and staff; right is whatever is neither wrong nor
unread in a score both read):

  right>wrong   read rightly as first engraved, wrongly in the style: the style's own faults
  right>unread  given up in the style
  wrong>right, unread>right   the other way

With -v the bars that went right>wrong, a line each (score, bar, staff, the key's notes, the
notes read), for looking at: do not use it on a set kept back."""
import collections, os, sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
G = os.environ.get("GENDIR", os.path.join(REPO, "target", "measure", "set"))
OUT = os.environ.get("GENOUT", G)
verbose = "-v" in sys.argv
styles = [a for a in sys.argv[1:] if a != "-v"]


def name(what, style):
    return os.path.join(OUT, what + ("-" + style if style else ""))


def load(style):
    """({score: (status, right, wrong, unread, rest)}, {(score, bar, staff): 'wrong' or 'unread'},
    {(score, bar, staff): the wrong.tsv line})"""
    rows, state, lines = {}, {}, {}
    for l in open(name("score", style) + ".tsv", encoding="utf-8"):
        i, _, status, r, w, u, o = l.rstrip("\n").split("\t")
        rows[i] = (status, int(r), int(w), int(u), int(o))
    for l in open(name("wrong", style) + ".tsv", encoding="utf-8"):
        c = l.rstrip("\n").split("\t")
        state[(c[0], c[1], c[2])] = "wrong"
        lines[(c[0], c[1], c[2])] = l.rstrip("\n")
    for i in rows:
        log = os.path.join(name("out", style), i + ".log")
        if os.path.exists(log):
            for l in open(log, encoding="utf-8"):
                if l.startswith("unread\t"):
                    c = l.split("\t")
                    state.setdefault((i, c[1], c[2]), "unread")
    return rows, state, lines


def summed(rows, ids):
    t = [0, 0, 0, 0]
    whole = 0
    for i in ids:
        status, r, w, u, o = rows[i]
        t = [t[0] + r, t[1] + w, t[2] + u, t[3] + o]
        whole += status == "read" and not w and not u
    return t, whole


def line(label, n, t, whole):
    r, w, u, o = t
    bars = r + w + u + o
    given = r + w
    return (f"{label:12} {n:4} {bars:7} {r:7} {100 * r / max(1, bars):5.1f}% {w:5} {100 * w / max(1, bars):4.1f}% "
            f"{u:5} {100 * u / max(1, bars):4.1f}% {o:5} {100 * r / max(1, given):6.2f}% {whole:5}")


base_rows, base_state, _ = load("")
print(f"{'style':12} {'n':>4} {'bars':>7} {'right':>7} {'':6} {'wrong':>5} {'':5} {'unrd':>5} {'':5} {'rest':>5} {'of read':>7} {'whole':>5}")
moves = {}
for st in styles:
    rows, state, lines = load(st)
    ids = [i for i in rows if i in base_rows]
    t, whole = summed(rows, ids)
    bt, bwhole = summed(base_rows, ids)
    print(line(st, len(ids), t, whole))
    print(line("  as first", len(ids), bt, bwhole))
    both = {i for i in ids if rows[i][0].startswith("read") and base_rows[i][0].startswith("read")}
    mv = collections.Counter()
    keys = {k for k in set(state) | set(base_state) if k[0] in both}
    shown = []
    for k in sorted(keys):
        a, b = base_state.get(k, "right"), state.get(k, "right")
        if a != b:
            mv[a + ">" + b] += 1
            if a == "right" and b == "wrong":
                shown.append(lines[k])
    moves[st] = (mv, shown)
kinds = ["right>wrong", "right>unread", "wrong>right", "unread>right", "wrong>unread", "unread>wrong"]
print("\nmoves from the first engraving to the style's:")
print(f"{'style':12} " + " ".join(f"{k:>12}" for k in kinds))
for st in styles:
    print(f"{st:12} " + " ".join(f"{moves[st][0][k]:12}" for k in kinds))
if verbose:
    for st in styles:
        print(f"\n{st}: right>wrong")
        for l in moves[st][1]:
            print("  " + l)
