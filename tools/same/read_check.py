"""Whether the MusicXML reader (fm_score::musicxml::read and ::splice) reads every frozen text's
MusicXML back so that it is written again byte for byte: one command, and it says SAME (all
read) or DIFFERENT.

  read_check.py GOLDEN

The texts are those `same.py` compiles: each set's readings (GOLDEN/NAME/out/*.fmn, the sets of
GOLDEN/sets.tsv) and the tests' texts (GOLDEN/A/*.fmn). The example `read_check` of fm-score
compiles each and checks the reader's laws on it (see the example): R1 (the file spliced back is
the file), R2 (written anew it is the file, measure by measure too) and every measure open to
being written anew, and `div`: each measure written into a coarser file than its own (divisions
1, and the least that fit the part's other measures) opens with its own divisions and closes
stating the file's again, and walked with a running divisions value its notes, backups and
forwards last what they last in the file. Apart from those, whether the score read is sayable:
printed as `.fmn` and compiled, it is the file again; a text that is not is no failure of the
reader but of what `.fmn` can say, and is counted by kind.

Printed per set: how many hold the laws, how many of those are sayable, how many are refused by
the compiler, and how many fail; the measures `div` wrote into coarser divisions, how many opened
and closed, how many of those closed before a trailing <forward>; for the working set and A the
failing and the unsayable files
with the reasons; for a kept-back set only the failing files' names and the unsayable counts by
kind, never their content or reasons: reproduce a failure on the working set or in a test before
looking at it.
"""
import os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""


def lines_of(path):
    if not os.path.exists(path):
        return []
    return [l.rstrip("\r\n") for l in open(path, encoding="utf-8") if l.strip()]


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    golden = os.path.abspath(sys.argv[1])
    env = dict(os.environ, RUSTC_WRAPPER="", CARGO_BUILD_RUSTC_WRAPPER="")
    r = subprocess.run(["cargo", "build", "--release", "-p", "fm-score", "--example", "read_check"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example read_check does not build")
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
        exe = os.path.join(REPO, "target", "release", "examples", "read_check" + EXE)
        r = subprocess.run([exe, lst], capture_output=True)
    if r.returncode != 0:
        # (the example's own words may name a kept-back file's content: only its exit is said)
        sys.exit(f"the example read_check fails (exit {r.returncode})")
    said = {}
    div = {}
    for l in r.stdout.decode("utf-8").splitlines():
        p, what, counts = l.split("\t", 2)
        said[os.path.normcase(os.path.abspath(p))] = what
        div[os.path.normcase(os.path.abspath(p))] = [int(n) for n in counts.split()[1:]]
    failed_any = False
    for name, open_set, paths in sets:
        ok = refused = 0
        unsayable = []
        failed = []
        written = [0, 0, 0]
        for p in paths:
            what = said.get(os.path.normcase(os.path.abspath(p)), "FAIL not checked")
            for i, n in enumerate(div.get(os.path.normcase(os.path.abspath(p)), [0, 0, 0])):
                written[i] += n
            rel = os.path.relpath(p, golden).replace("\\", "/")
            if what == "ok":
                ok += 1
            elif what == "refused":
                refused += 1
            elif what.startswith("unsayable "):
                unsayable.append((rel, what[len("unsayable "):]))
            else:
                failed.append((rel, what))
        held = ok + len(unsayable)
        kinds = {}
        for _, what in unsayable:
            k = what.split(":", 1)[0]
            kinds[k] = kinds.get(k, 0) + 1
        by_kind = ", ".join(f"{n} {k}" for k, n in sorted(kinds.items()))
        print(f"  {name}: {held} hold R1, R2 and every measure ({ok} sayable"
              + (f"; unsayable: {by_kind}" if by_kind else "")
              + f"), {refused} refused by the compiler, {len(failed)} failed;"
              + f" div: {written[0]} measures written into coarser divisions, {written[1]} opened"
              + f" and closed, {written[2]} before a trailing forward")
        for p, what in failed:
            print(f"    {p}\t{what}" if open_set else f"    {p}")
        if open_set:
            for p, what in unsayable:
                print(f"    {p}\tunsayable {what}")
        failed_any |= bool(failed)
    print("DIFFERENT" if failed_any else "SAME")


if __name__ == "__main__":
    main()
