"""Whether the general front-end (`foreign`) hears every frozen text as the strict reader does: one
command, and it says SAME (all heard alike) or DIFFERENT.

  foreign_check.py GOLDEN

The texts are those `same.py` compiles: each set's readings (GOLDEN/NAME/out/*.fmn, the sets of
GOLDEN/sets.tsv) and the tests' texts (GOLDEN/A/*.fmn). The example `foreign_check` of fm-score
compiles each, reads the MusicXML with the strict reader and, its parts' ids said otherwise, with
the general front-end, and checks that `heard` and `playing_order` of the two are the same (see
the example). The measures the front-end closes are counted, not failed: each is a gap of its own.

Printed per set: how many are heard alike, how many are refused by the compiler, how many fail,
and the measures closed (with the reasons, counted, for the working set and A); for the working
set and A the failing files with the reasons; for a kept-back set only the failing files' names
and how many failed each law, never their content or reasons: reproduce a failure on the working
set or in a test before looking at it.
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
    r = subprocess.run(["cargo", "build", "--release", "-p", "fm-score", "--example", "foreign_check"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example foreign_check does not build")
    # (as same.py's compiled(): the sets' readings, then the tests' texts)
    sets = []
    for l in lines_of(os.path.join(golden, "sets.tsv")):
        name, _, kind = l.split("\t")
        out = os.path.join(golden, name, "out")
        sets.append((name, kind == "work", [os.path.join(out, f) for f in sorted(os.listdir(out)) if f.endswith(".fmn")]))
    ga = os.path.join(golden, "A")
    if os.path.isdir(ga):
        sets.append(("A", True, [os.path.join(ga, f) for f in sorted(os.listdir(ga)) if f.endswith(".fmn")]))
    with tempfile.TemporaryDirectory() as work:
        lst = os.path.join(work, "list.txt")
        open(lst, "w", encoding="utf-8", newline="\n").write("".join(p + "\n" for _, _, ps in sets for p in ps))
        exe = os.path.join(REPO, "target", "release", "examples", "foreign_check" + EXE)
        r = subprocess.run([exe, lst], capture_output=True)
    if r.returncode != 0:
        # (the example's own words may name a kept-back file's content: only its exit is said)
        sys.exit(f"the example foreign_check fails (exit {r.returncode})")
    said = {}
    for l in r.stdout.decode("utf-8").splitlines():
        p, what = l.split("\t", 1)
        said[os.path.normcase(os.path.abspath(p))] = what
    failed_any = False
    for name, open_set, paths in sets:
        ok = refused = closed = 0
        failed = []
        reasons = {}
        for p in paths:
            what = said.get(os.path.normcase(os.path.abspath(p)), "FAIL not checked")
            rel = os.path.relpath(p, golden).replace("\\", "/")
            if what.startswith("ok"):
                ok += 1
                # (`ok<TAB>closed N <the first one's reason>`)
                parts = what.split("\t", 1)[1].split(" ", 2) if "\t" in what else ["closed", "0"]
                n = int(parts[1])
                closed += n
                if n and open_set:
                    # (the reason, without its part and bar)
                    why = parts[2].split(": ", 1)[-1] if len(parts) > 2 else ""
                    reasons[why] = reasons.get(why, 0) + 1
            elif what == "refused":
                refused += 1
            else:
                failed.append((rel, what))
        print(f"  {name}: {ok} heard alike ({closed} measures closed), {refused} refused by the compiler, {len(failed)} failed")
        if reasons:
            print("    first closed, by reason: " + ", ".join(f"{n} {k}" for k, n in sorted(reasons.items(), key=lambda kv: -kv[1])))
        if failed and not open_set:
            # (a kept-back set: the laws that failed, counted, and the files' names)
            kinds = {}
            for _, what in failed:
                k = what.removeprefix("FAIL ").split(":")[0].strip()
                kinds[k] = kinds.get(k, 0) + 1
            print("    by law: " + ", ".join(f"{n} {k}" for k, n in sorted(kinds.items())))
        for p, what in failed:
            print(f"    {p}\t{what}" if open_set else f"    {p}")
        failed_any |= bool(failed)
    print("DIFFERENT" if failed_any else "SAME")


if __name__ == "__main__":
    main()
