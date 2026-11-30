"""uni.py DATA.tsv: each feature alone, at each cut worth showing: wrong caught (W; K the key's own) and right lost."""
import sys, collections
rows = []
for l in open(sys.argv[1], encoding="utf-8"):
    i, b, s, lab, f = l.rstrip("\n").split("\t")
    rows.append((i, lab, {k: float(v) for k, v in (x.split("=") for x in f.split())}))
names = sorted({k for r in rows for k in r[2]})
print(f"{'W':>4} {'K':>4} {'R':>6} {'R/W':>7}  cut")
out = []
for n in names:
    vals = sorted({r[2].get(n, 0.0) for r in rows})
    cuts = vals if len(vals) <= 12 else [vals[int(q * (len(vals) - 1))] for q in (0.1, 0.25, 0.5, 0.75, 0.9, 0.97)]
    for c in cuts:
        for sign in (">", "<="):
            hit = [r for r in rows if (r[2].get(n, 0.0) > c) == (sign == ">")]
            w = sum(r[1] == "W" for r in hit); k = sum(r[1] == "K" for r in hit); R = sum(r[1] == "R" for r in hit)
            if w >= 3 and R / w < 250:
                out.append((R / w, w, k, R, f"{n} {sign} {c:g}"))
for r in sorted(out):
    print(f"{r[1]:4} {r[2]:4} {r[3]:6} {r[0]:7.1f}  {r[4]}")
