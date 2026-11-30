"""unreads.py [STYLE]: why the reader left staves' bars unread in a measure's readings (the
`unread` lines of out/ID.log that measure.py read wrote), counted by the reader's own reason,
with how many scores each is in; then the scores refused whole and why. GENDIR and GENOUT as
measure.py takes them. It reads only what the reader said, not the key: safe on a kept-back set."""
import collections, os, re, sys

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
G = os.environ.get("GENOUT", os.environ.get("GENDIR", os.path.join(REPO, "target", "measure", "set")))
style = sys.argv[1] if len(sys.argv) > 1 else ""
out = os.path.join(G, "out" + ("-" + style if style else ""))

why, scores, refused = collections.Counter(), collections.defaultdict(set), collections.Counter()
for f in sorted(os.listdir(out)):
    if not f.endswith(".log"):
        continue
    for l in open(os.path.join(out, f), encoding="utf-8"):
        if l.startswith("unread\t"):
            c = l.rstrip("\n").split("\t")
            w = re.sub(r"^bar -?\d+, [\w.]+: ", "", c[3])
            # the numbers in a reason are the bar's own: leave them out
            w = re.sub(r"\(.*", "", w)
            w = re.sub(r"-?\d+(/\d+)?", "N", w).strip()[:100]
            why[w] += 1
            scores[w].add(f)
        elif l.startswith("refused"):
            w = re.sub(r"refused after [\d.]+m?s: ", "", l.strip())
            w = re.sub(r"system \d+ \(page \d+\): ", "", w)
            w = re.sub(r"bar -?\d+,? ?[\w.]*: ", "", w)
            refused[re.sub(r"\d+", "N", w)[:100]] += 1
tot = sum(why.values())
print("unread staves' bars:", tot)
for w, n in why.most_common():
    print(f"{n:6} {100 * n / max(1, tot):5.1f}%  in {len(scores[w]):3} scores  {w}")
for w, n in refused.most_common():
    print(f"refused {n:3}: {w}")
