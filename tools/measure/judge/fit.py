"""fit.py DATA.tsv [--feats a,b,c] [--l2 X] [--model lr|stumps|trees] [--pos W|WK] [--seeds N]
A small model of wrong bars from the features, judged by cross-validation grouped by score (a
score's bars are never split between fitting and judging). Prints the pooled out-of-fold curve
(wrong caught against right lost) beside the in-sample one. Plain Python, no numpy."""
import sys, math, random, collections

def args(name, default):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default

FLAGS = None

def load(path):
    rows = []
    for l in open(path, encoding="utf-8"):
        i, b, s, lab, f = l.rstrip("\n").split("\t")
        rows.append((i, b, s, lab, {k: float(v) for k, v in (x.split("=") for x in f.split())}))
    return rows

def squash(name, v):
    """Counts on a log scale, capped: one more note in a bar of twenty says less than in a bar of one."""
    if name in ("col_margin",):
        return (5.0 - v) / 5.0
    if name == "shortest":
        return max(-2.0, min(6.0, v)) / 6.0
    if name in ("width",):
        return min(v, 30.0) / 30.0
    if name in ("blank_share", "space_worst"):
        return min(v, 1.5)
    return math.log1p(min(v, 15.0))

def vec(row, names):
    f = row[4]
    return [squash(n, f.get(n, 0.0)) if (n in f or n == "col_margin") else 0.0 for n in names]

# ---- logistic regression, L2, by Newton's method on weighted rows ----
def solve(A, b):
    n = len(b)
    M = [A[i][:] + [b[i]] for i in range(n)]
    for c in range(n):
        p = max(range(c, n), key=lambda r: abs(M[r][c]))
        M[c], M[p] = M[p], M[c]
        d = M[c][c]
        for r in range(n):
            if r != c and M[r][c] != 0.0:
                k = M[r][c] / d
                Mr, Mc = M[r], M[c]
                for j in range(c, n + 1):
                    Mr[j] -= k * Mc[j]
    return [M[i][n] / M[i][i] for i in range(n)]

def fit_lr(X, y, w, l2, iters=60):
    d = len(X[0])
    # scale by the weighted standard deviation; the weights reported are for the raw (squashed) values
    tw = sum(w)
    mean = [sum(wi * x[j] for x, wi in zip(X, w)) / tw for j in range(d)]
    sd = [math.sqrt(sum(wi * (x[j] - mean[j]) ** 2 for x, wi in zip(X, w)) / tw) or 1.0 for j in range(d)]
    Z = [[(j, x[j] / sd[j]) for j in range(d) if x[j] != 0.0] for x in X]
    beta = [0.0] * d
    b0 = math.log(sum(wi for wi, yi in zip(w, y) if yi) / tw)
    for _ in range(iters):
        g = [0.0] * (d + 1)
        H = [[0.0] * (d + 1) for _ in range(d + 1)]
        for z, yi, wi in zip(Z, y, w):
            s = b0 + sum(beta[j] * v for j, v in z)
            p = 1.0 / (1.0 + math.exp(-max(-30.0, min(30.0, s))))
            e = wi * (yi - p)
            h = wi * p * (1.0 - p)
            g[d] += e
            H[d][d] += h
            for j, v in z:
                g[j] += e * v
                hv = h * v
                H[j][d] += hv
                Hj = H[j]
                for k, u in z:
                    Hj[k] += hv * u
        for j in range(d):
            H[d][j] = H[j][d]
            g[j] -= l2 * beta[j]
            H[j][j] += l2
        step = solve(H, g)
        # (a Newton step from far off overshoots: no step moves a weight by more than 1)
        big = max(abs(s) for s in step)
        if big > 1.0:
            step = [s / big for s in step]
        beta = [beta[j] + step[j] for j in range(d)]
        b0 += step[d]
        if max(abs(s) for s in step) < 1e-6:
            break
    return [beta[j] / sd[j] for j in range(d)], b0

def score_lr(model, x):
    beta, b0 = model
    return b0 + sum(bj * xj for bj, xj in zip(beta, x) if xj != 0.0)

# ---- boosted stumps / depth-2 trees (log loss, shrunk) ----
def cuts_of(X, j):
    vals = sorted({x[j] for x in X})
    if len(vals) <= 8:
        return [(a + b) / 2 for a, b in zip(vals, vals[1:])]
    return sorted({(vals[int(q * (len(vals) - 1))] + vals[min(len(vals) - 1, int(q * (len(vals) - 1)) + 1)]) / 2 for q in (0.2, 0.4, 0.6, 0.8, 0.95)})

def best_split(X, g, h, idx, cuts, lam):
    G = sum(g[i] for i in idx); Hh = sum(h[i] for i in idx)
    base = G * G / (Hh + lam)
    best = (0.0, None)
    for j, cs in enumerate(cuts):
        for c in cs:
            gl = hl = 0.0
            for i in idx:
                if X[i][j] > c:
                    gl += g[i]; hl += h[i]
            gain = gl * gl / (hl + lam) + (G - gl) ** 2 / (Hh - hl + lam) - base
            if gain > best[0]:
                best = (gain, (j, c))
    return best[1]

def fit_boost(X, y, w, depth, rounds, lam, rate=0.3):
    n = len(X)
    cuts = [cuts_of(X, j) for j in range(len(X[0]))]
    f0 = math.log(sum(wi for wi, yi in zip(w, y) if yi) / sum(w))
    F = [f0] * n
    trees = []
    leaf = lambda g, h, idx: rate * sum(g[i] for i in idx) / (sum(h[i] for i in idx) + lam)
    for _ in range(rounds):
        p = [1.0 / (1.0 + math.exp(-s)) for s in F]
        g = [wi * (yi - pi) for wi, yi, pi in zip(w, y, p)]
        h = [wi * pi * (1 - pi) for wi, pi in zip(w, p)]
        allidx = list(range(n))
        s = best_split(X, g, h, allidx, cuts, lam)
        if s is None:
            break
        hi = [i for i in allidx if X[i][s[0]] > s[1]]; lo = [i for i in allidx if X[i][s[0]] <= s[1]]
        node = [s, None, None]
        for side, idx in ((1, hi), (2, lo)):
            s2 = best_split(X, g, h, idx, cuts, lam) if depth > 1 else None
            if s2 is None:
                node[side] = leaf(g, h, idx)
            else:
                a = [i for i in idx if X[i][s2[0]] > s2[1]]; b = [i for i in idx if X[i][s2[0]] <= s2[1]]
                node[side] = [s2, leaf(g, h, a), leaf(g, h, b)]
        trees.append(node)
        for i in allidx:
            F[i] += walk(node, X[i])
    return f0, trees

def walk(node, x):
    while isinstance(node, list):
        (j, c) = node[0]
        node = node[1] if x[j] > c else node[2]
    return node

def score_boost(model, x):
    return model[0] + sum(walk(t, x) for t in model[1])

# ---- the curve ----
def curve(scored):
    """scored: (score, label). The right bars lost at each count of wrong bars caught, taking bars
    from the most doubted down; K (the key's own fault) counted apart."""
    scored = sorted(scored, key=lambda t: -t[0])
    out, w, k, r = [], 0, 0, 0
    best = (0, 0, 0)
    for s, lab in scored:
        if lab == "W": w += 1
        elif lab == "K": k += 1
        else: r += 1
        if lab == "W":
            out.append((w, k, r, s))
        if lab != "R" and r <= 2 * w and w > best[0]:
            best = (w, k, r)
    return out, best

def main():
    rows = load(sys.argv[1])
    names = sorted({k for r in rows for k in r[4]})
    if "--feats" in sys.argv:
        names = args("--feats", "").split(",")
    if "--drop" in sys.argv:
        names = [n for n in names if n not in args("--drop", "").split(",")]
    l2 = float(args("--l2", "10"))
    model = args("--model", "lr")
    pos = args("--pos", "W")
    seeds = int(args("--seeds", "3"))
    keep = int(args("--keep", "8"))
    rounds = int(args("--rounds", "30"))
    X = [vec(r, names) for r in rows]
    y = [1 if r[3] in pos else 0 for r in rows]
    labs = [r[3] for r in rows]
    # (the key's faults are no model's to learn: left out of the fitting unless asked for as positives)
    use = [not (r[3] == "K" and "K" not in pos) for r in rows]
    scores = sorted({r[0] for r in rows})

    def fit(train, seed):
        rnd = random.Random(seed)
        Xs, ys, ws = [], [], []
        for i in train:
            if not use[i]:
                continue
            if y[i]:
                Xs.append(X[i]); ys.append(1); ws.append(1.0)
            elif rnd.randrange(keep) == 0:
                Xs.append(X[i]); ys.append(0); ws.append(float(keep))
        if model == "lr":
            m = fit_lr(Xs, ys, ws, l2)
            return lambda x: score_lr(m, x), m
        m = fit_boost(Xs, ys, ws, 1 if model == "stumps" else 2, rounds, l2)
        return lambda x: score_boost(m, x), m

    full, m = fit(range(len(rows)), 0)
    ins, best_in = curve([(full(X[i]), labs[i]) for i in range(len(rows))])
    if model == "lr":
        beta, b0 = m
        print("weights (on the squashed values):")
        for n, b in sorted(zip(names, beta), key=lambda t: -abs(t[1])):
            print(f"  {b:8.3f}  {n}")
        print(f"  {b0:8.3f}  (intercept)")
    else:
        for t in m[1][:12]:
            show = lambda node: f"{node:.2f}" if not isinstance(node, list) else f"[{names[node[0][0]]}>{node[0][1]:.2f}: {show(node[1])} | {show(node[2])}]"
            print("  ", show(t))
    cvs = []
    for seed in range(seeds):
        rnd = random.Random(100 + seed)
        order = scores[:]; rnd.shuffle(order)
        fold = {s: k % 5 for k, s in enumerate(order)}
        out = []
        for k in range(5):
            train = [i for i, r in enumerate(rows) if fold[r[0]] != k]
            f, _ = fit(train, seed)
            out += [(f(X[i]), labs[i], rows[i][0], rows[i][1], rows[i][2]) for i, r in enumerate(rows) if fold[r[0]] == k]
        cvs.append(out)
    print(f"\n{len(names)} features, model {model}, l2 {l2}; {sum(l == 'W' for l in labs)} wrong (W), {sum(l == 'K' for l in labs)} the key's (K), {sum(l == 'R' for l in labs)} right")
    print("wrong caught | right lost: in-sample | cross-validated (each of the seeds' folds) | the key's caught (cv, first seed)")
    cv = [curve([(t[0], t[1]) for t in out]) for out in cvs]
    for w in (3, 5, 8, 10, 15, 20, 25, 30, 40, 50, 60):
        if w > len(ins): break
        line = f"{w:12} | {ins[w - 1][2]:9} | " + " ".join(f"{c[0][w - 1][2]:6}" for c in cv) + f" | {cv[0][0][w - 1][1]}"
        print(line)
    print("most wrong caught at 2 right lost or fewer per wrong: in-sample", best_in, "cross-validated", [c[1] for c in cv])
    if "-v" in sys.argv:
        for t in sorted(cvs[0], key=lambda t: -t[0])[:40]:
            print(f"   {t[0]:7.2f} {t[1]} {t[2]}:{t[3]}:{t[4]}")

main()
