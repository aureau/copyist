"""data.py OUT.tsv [NOTES.py]: every staff's bar the reader gave as read (a FEAT line in
GENOUT/out/ID.log: read the set with FMV_FEATS=1) with its label from the key, scored exactly as
measure.py score does: id, bar, staff, label (R right, W wrong, K wrong by the key's own fault),
then name=value features (zeros left out). NOTES.py, if given, defines NOTES = {id or (id, bar) or
(id, bar, staff): cause} and K, the prefix of the causes that are the key's fault. Then
uni.py OUT.tsv (each feature alone) and fit.py OUT.tsv (a model, cross-validated by score)."""
import os, sys, collections, importlib.util
sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("measure", os.path.join(os.path.dirname(HERE), "measure.py"))
m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
cn = None
if len(sys.argv) > 2:
    spec = importlib.util.spec_from_file_location("cn", sys.argv[2])
    cn = importlib.util.module_from_spec(spec); spec.loader.exec_module(cn)

def keys_fault(i, bar, staff):
    for k in ((i, bar, staff), (i, bar), i):
        if cn and k in cn.NOTES:
            return cn.NOTES[k].startswith(cn.K)
    return False

out, back = m.sub("out", ""), m.sub("back", "")
tot = collections.Counter()
rows = []
for i in m.ids():
    log = os.path.join(out, i + ".log"); key = os.path.join(back, i + ".musicxml")
    if not os.path.exists(log) or not os.path.exists(key):
        continue
    lines = open(log, encoding="utf-8").read().splitlines()
    line = next((l for l in lines if l.startswith(("read", "refused"))), "crash")
    if not line.startswith("read"):
        continue
    ks, kbars, knums = m.xml_bars(m.load_xml(key))
    unread = set()
    feats = collections.defaultdict(list)
    for l in lines:
        if l.startswith("unread\t"):
            _, b, st, _ = l.split("\t", 3); unread.add((b, st))
        elif l.startswith("FEAT\t"):
            _, b, st, f = (l.split("\t") + [""])[:4]; feats[(b, st)].append(f)
    rs, rbars, rnums = m.xml_bars(m.load_xml(os.path.join(out, i + ".musicxml")))
    names = m.staves_of(os.path.join(out, i + ".fmn"))
    if len(rs) != len(ks):
        continue
    seen = collections.Counter(rnums)
    for kb, rb in m.align(kbars, rbars, ks, rs):
        if kb is None or rb is None:
            continue
        for si, (kk, rk) in enumerate(zip(ks, rs)):
            name = names[si] if si < len(names) else "?"
            k = (rnums[rb], name)
            if k in unread:
                tot["unread"] += 1; continue
            right = kbars[kb].get(kk, []) == rbars[rb].get(rk, [])
            tot["right" if right else "wrong"] += 1
            if seen[rnums[rb]] != 1 or len(feats.get(k, [])) != 1:
                tot["no features: " + ("right" if right else "wrong")] += 1
                if not right: print("no features for wrong", i, k, len(feats.get(k, [])), seen[rnums[rb]])
                continue
            lab = "R" if right else ("K" if keys_fault(i, *k) else "W")
            tot["label " + lab] += 1
            rows.append((i, k[0], name, lab, feats[k][0]))
with open(sys.argv[1], "w", encoding="utf-8") as o:
    for r in rows:
        o.write("\t".join(r) + "\n")
for k, v in sorted(tot.items()):
    print(v, k)
