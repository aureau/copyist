"""Whether no sequence of editing operations (fm_score::ops) panics, and what each commits holds
the laws: a short fixed run of the example `ops_fuzz` of fm-score. One command; its last line
is the example's: `ops_fuzz: holds ...` or `ops_fuzz: FAILS ...` with the failures before it.

  ops_fuzz.py GOLDEN [--seed N] [--catalogue N]

The scores: the working sets' readings (GOLDEN/NAME/out/*.fmn for each set GOLDEN/sets.tsv marks
`work`), the tests' texts (GOLDEN/A/*.fmn) and the first N (default 100) files of the catalogue
(GOLDEN/../catalogue/xml/*.musicxml, by name). Never a kept-back set. The seed is fixed (1 unless
given): a run is the same run again. The example (see it) applies random sequences of the 26
operations to each, every call under `catch_unwind`, and checks each committed sequence and its
undoing against the law E of `edit_check`. Failures outside the operations (the reader's, the
writer's) are named on the last line and not counted.
"""
import os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""


def lines_of(path):
    if not os.path.exists(path):
        return []
    return [l.rstrip("\r\n") for l in open(path, encoding="utf-8") if l.strip()]


def flag(name, default):
    if name in sys.argv:
        return int(sys.argv[sys.argv.index(name) + 1])
    return default


def main():
    if len(sys.argv) < 2 or sys.argv[1].startswith("-"):
        sys.exit(__doc__)
    golden = os.path.abspath(sys.argv[1])
    seed, catalogue = flag("--seed", 1), flag("--catalogue", 100)
    env = dict(os.environ, RUSTC_WRAPPER="", CARGO_BUILD_RUSTC_WRAPPER="")
    r = subprocess.run(["cargo", "build", "--release", "-p", "fm-score", "--example", "ops_fuzz"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example ops_fuzz does not build")
    paths = []
    for l in lines_of(os.path.join(golden, "sets.tsv")):
        name, _, kind = l.split("\t")
        if kind != "work":
            continue
        out = os.path.join(golden, name, "out")
        paths += [os.path.join(out, f) for f in sorted(os.listdir(out)) if f.endswith(".fmn")]
    ga = os.path.join(golden, "A")
    if os.path.isdir(ga):
        paths += [os.path.join(ga, f) for f in sorted(os.listdir(ga)) if f.endswith(".fmn")]
    cat = os.path.join(os.path.dirname(golden), "catalogue", "xml")
    if os.path.isdir(cat):
        xs = sorted(f for f in os.listdir(cat) if f.endswith(".musicxml"))
        paths += [os.path.join(cat, f) for f in xs[:catalogue]]
    with tempfile.TemporaryDirectory() as work:
        lst = os.path.join(work, "list.txt")
        open(lst, "w", encoding="utf-8", newline="\n").write("".join(p + "\n" for p in paths))
        exe = os.path.join(REPO, "target", "release", "examples", "ops_fuzz" + EXE)
        r = subprocess.run([exe, lst, "--seed", str(seed)], capture_output=True)
    out = r.stdout.decode("utf-8", "replace").splitlines()
    last = [l for l in out if l.startswith("ops_fuzz: ")]
    if not last:
        sys.exit(f"the example ops_fuzz said nothing (exit {r.returncode})\n" + r.stderr.decode("utf-8", "replace")[-2000:])
    for l in out:
        if l != last[-1]:
            print(l)
    print(last[-1])
    sys.exit(0 if r.returncode == 0 else 1)


if __name__ == "__main__":
    main()
