"""wrongs.py: what kind of wrong each wrong staff's bar of a measure is (measure.py score writes
them to wrong.tsv), counted, with examples. GENDIR and GENOUT as measure.py takes them.

  wrongs.py [STYLE] [--counts]

With --counts no bar is shown, only the counts, and for the scores with the most wrong bars their
kinds and staves: what may be known of a set kept back (a bar looked at is a bar tuned on)."""
import collections, os, sys
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
G = os.environ.get("GENOUT", os.environ.get("GENDIR", os.path.join(REPO, "target", "measure", "set")))
counts_only = "--counts" in sys.argv
args = [a for a in sys.argv[1:] if a != "--counts"]
style = args[0] if args else ""
path = os.path.join(G, "wrong" + ("-" + style if style else "") + ".tsv")

def parse(s):
    out = []
    for t in s.split():
        o, rest = t.split(":")
        p, d = rest.split("/")
        out.append((float(o), p, float(d)))
    return out

kinds = collections.Counter()
score_kinds = collections.defaultdict(collections.Counter)
score_staves = collections.defaultdict(collections.Counter)
ex = collections.defaultdict(list)
per_score = collections.Counter()
for l in open(path, encoding="utf-8"):
    i, bar, staff, key, got = l.rstrip("\n").split("\t")
    k, g = parse(key), parse(got)
    ks, gs = set(k), set(g)
    if not g:
        kind = "read empty (key has notes)"
    elif not k:
        kind = "key empty (read has notes)"
    elif sorted((o, d) for o, p, d in k) == sorted((o, d) for o, p, d in g):
        # rhythm the same: pitches differ
        kp = sorted(p for o, p, d in k)
        gp = sorted(p for o, p, d in g)
        diff = [(a, b) for a, b in zip(sorted(k), sorted(g)) if a != b]
        a, b = diff[0][0][1], diff[0][1][1]
        if a[0] == b[0] and a[-1] == b[-1]:
            kind = "pitch: accidental only"
        elif a[:-1] == b[:-1]:
            kind = "pitch: octave only"
        else:
            kind = "pitch: other step"
    elif sorted((o, p) for o, p, d in k) == sorted((o, p) for o, p, d in g):
        kind = "length only (starts and pitches same)"
    elif sorted(p for o, p, d in k) == sorted(p for o, p, d in g):
        kind = "timing (same pitches, starts differ)"
    elif len(g) < len(k) and gs <= ks:
        kind = "notes missing (rest right)"
    elif len(g) > len(k) and ks <= gs:
        kind = "notes extra (rest right)"
    elif len(g) < len(k):
        kind = "fewer notes, others differ"
    elif len(g) > len(k):
        kind = "more notes, others differ"
    else:
        kind = "same count, mixed differences"
    kinds[kind] += 1
    per_score[i] += 1
    score_kinds[i][kind] += 1
    score_staves[i][staff] += 1
    if len(ex[kind]) < 4:
        ex[kind].append((i, bar, staff, key[:110], got[:110]))
tot = sum(kinds.values())
print("wrong staves' bars:", tot, "in", len(per_score), "scores; worst scores:", per_score.most_common(8))
for kind, n in kinds.most_common():
    print(f"\n{n:5} {100 * n / tot:4.1f}%  {kind}")
    for e in [] if counts_only else ex[kind][:3]:
        print(f"        {e[0]} bar {e[1]} {e[2]}\n          key  {e[3]}\n          read {e[4]}")
if counts_only:
    top = [i for i, n in per_score.most_common(5) if n >= 10]
    rest = tot - sum(per_score[i] for i in top)
    print(f"\nthe {len(top)} worst scores hold {tot - rest} of the {tot}; the other {len(per_score) - len(top)} scores {rest}")
    for i in top:
        print(f"  {i}: {per_score[i]} wrong; by staff {dict(score_staves[i].most_common())}")
        print(f"        {dict(score_kinds[i].most_common())}")
