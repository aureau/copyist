"""Whether the `.fmn` printer (fm_score::fmn::print) keeps its laws on every frozen text: one
command, and it says SAME (all keep them) or DIFFERENT.

  print_check.py GOLDEN

The texts are those `same.py` compiles: each set's readings (GOLDEN/NAME/out/*.fmn, the sets of
GOLDEN/sets.tsv) and the tests' texts (GOLDEN/A/*.fmn). The example `print_check` of fm-score
parses each, prints it, and checks that the printed text compiles to the same MusicXML, counts
and warnings, says the same (`said::dump`), and prints the same again. Printed per set: how many
keep the laws, are refused by the compiler, and fail; for the working set and A the failing
files with the reasons; for a kept-back set only the failing files' names, never their content
or reasons: reproduce a failure on the working set or in a test before looking at it.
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
    r = subprocess.run(["cargo", "build", "--release", "-p", "fm-score", "--example", "print_check"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example print_check does not build")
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
        exe = os.path.join(REPO, "target", "release", "examples", "print_check" + EXE)
        r = subprocess.run([exe, lst], capture_output=True)
    if r.returncode != 0:
        # (the example's own words may name a kept-back file's content: only its exit is said)
        sys.exit(f"the example print_check fails (exit {r.returncode})")
    said = {}
    for l in r.stdout.decode("utf-8").splitlines():
        p, what = l.split("\t", 1)
        said[os.path.normcase(os.path.abspath(p))] = what
    failed_any = False
    for name, open_set, paths in sets:
        ok = refused = 0
        failed = []
        for p in paths:
            what = said.get(os.path.normcase(os.path.abspath(p)), "FAIL not checked")
            if what == "ok":
                ok += 1
            elif what == "refused":
                refused += 1
            else:
                failed.append((os.path.relpath(p, golden).replace("\\", "/"), what))
        print(f"  {name}: {ok} ok, {refused} refused by the compiler, {len(failed)} failed")
        for p, what in failed:
            print(f"    {p}\t{what}" if open_set else f"    {p}")
        failed_any |= bool(failed)
    print("DIFFERENT" if failed_any else "SAME")


if __name__ == "__main__":
    main()
