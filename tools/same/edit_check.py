"""Whether edits of a score read from its MusicXML (fm_score::ops) write only the measures they
reach, read back as made, and undone give the file again: one command, and it says SAME (no
edit fails) or DIFFERENT.

  edit_check.py GOLDEN

The texts are those `same.py` compiles: each set's readings (GOLDEN/NAME/out/*.fmn, the sets of
GOLDEN/sets.tsv) and the tests' texts (GOLDEN/A/*.fmn). The example `edit_check` of fm-score
compiles each, reads the MusicXML written for it, and makes five edits, each in a draft of its
own (see the example): a note of the middle bar a step up (`step`), a tie across a bar line
(`tie`), a syllable's text (`syllable`), the middle bar's staves given their own printed lines
(`replace`), and a note of the middle bar made a triplet of itself and two rests (`finer`: its
measure needs finer divisions than the file's, and is written in its own). The law E on each
edit committed: it lists what it reaches; the file spliced differs from the file only inside
the measures listed; it reads back as the edited score; and the edit undone writes the file
again. An edit may be refused for a stated reason (counted by kind) or find no place in a text
(`none`); `forced` and `beams` are edits that hold the law but for a hint they left said where
the rule now gives it (a forced accidental, a beam group by hand): the reader says none there,
and the file is the same.

Printed per set: how many texts were edited with no edit failing, how many are refused by the
compiler, and how many fail; each edit's outcomes counted; for the working set and A the
failing files with the reasons; for a kept-back set only the failing files' names, never their
content or reasons: reproduce a failure on the working set or in a test before looking at it.
"""
import os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""
EDITS = ["step", "tie", "syllable", "replace", "finer"]


def lines_of(path):
    if not os.path.exists(path):
        return []
    return [l.rstrip("\r\n") for l in open(path, encoding="utf-8") if l.strip()]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    golden = os.path.abspath(sys.argv[1])
    env = dict(os.environ, RUSTC_WRAPPER="", CARGO_BUILD_RUSTC_WRAPPER="")
    r = subprocess.run(["cargo", "build", "--release", "-p", "fm-score", "--example", "edit_check"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example edit_check does not build")
    # (as same.py's compiled(): the sets' readings, then the tests' texts)
    sets = []
    for l in lines_of(os.path.join(golden, "sets.tsv")):
        name, _, kind = l.split("\t")
        out = os.path.join(golden, name, "out")
        sets.append((name, kind in ("work", "open"), [os.path.join(out, f) for f in sorted(os.listdir(out)) if f.endswith(".fmn")]))
    ga = os.path.join(golden, "A")
    if os.path.isdir(ga):
        sets.append(("A", True, [os.path.join(ga, f) for f in sorted(os.listdir(ga)) if f.endswith(".fmn")]))
    with tempfile.TemporaryDirectory() as work:
        lst = os.path.join(work, "list.txt")
        open(lst, "w", encoding="utf-8", newline="\n").write("".join(p + "\n" for _, _, ps in sets for p in ps))
        exe = os.path.join(REPO, "target", "release", "examples", "edit_check" + EXE)
        r = subprocess.run([exe, lst], capture_output=True)
    if r.returncode != 0:
        # (the example's own words may name a kept-back file's content: only its exit is said)
        sys.exit(f"the example edit_check fails (exit {r.returncode})")
    said = {}
    for l in r.stdout.decode("utf-8").splitlines():
        p, what = l.split("\t", 1)
        said[os.path.normcase(os.path.abspath(p))] = what
    failed_any = False
    for name, open_set, paths in sets:
        edited = refused = 0
        failed = []
        counts = {e: {} for e in EDITS}
        for p in paths:
            what = said.get(os.path.normcase(os.path.abspath(p)), "FAIL not checked")
            rel = os.path.relpath(p, golden).replace("\\", "/")
            if what == "refused":
                refused += 1
            elif what.startswith("FAIL"):
                failed.append((rel, what))
            else:
                edited += 1
                for w in what.split():
                    e, outcome = w.split(":", 1)
                    counts[e][outcome] = counts[e].get(outcome, 0) + 1
        print(f"  {name}: {edited} edited, {refused} refused by the compiler, {len(failed)} failed")
        for e in EDITS:
            if counts[e]:
                by = ", ".join(f"{n} {k}" for k, n in sorted(counts[e].items(), key=lambda kv: (-kv[1], kv[0])))
                print(f"    {e}: {by}")
        for p, what in failed:
            print(f"    {p}\t{what}" if open_set else f"    {p}")
        failed_any |= bool(failed)
    print("DIFFERENT" if failed_any else "SAME")


if __name__ == "__main__":
    main()
