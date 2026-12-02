"""Proof that barfacts.all_facts(part)[i] is barfacts.facts(part, i) for every measure i.

python -I selfcheck.py                   60 catalogue files chosen across the alphabet (FM_CATALOGUE) and every fixture (FM_FIXTURES)
python -I selfcheck.py PATH [PATH ...]   those files, or every file below those folders

Prints the counts: files, parts, measures compared, and the differences (exit 1 if any)."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import barfacts, mxlio


def across(files, n):
    if len(files) <= n:
        return files
    return [files[i * len(files) // n] for i in range(n)]


def main():
    args = sys.argv[1:]
    groups = []
    if args:
        for a in args:
            groups.append((a, mxlio.files_of(a)))
    else:
        groups.append(("catalogue", across(mxlio.files_of("catalogue"), 60)))
        groups.append(("fixtures", mxlio.files_of("fixtures")))
    bad = 0
    for name, files in groups:
        nfiles = nparts = nmeas = nfacts = 0
        for p in files:
            root = mxlio.read_root(p)
            if root is None:
                continue
            nfiles += 1
            for part in root.findall("part"):
                nparts += 1
                allf = barfacts.all_facts(part)
                n = len(part.findall("measure"))
                if len(allf) != n:
                    bad += 1
                    print(f"DIFFERENT {p}: {len(allf)} measures against {n}")
                for i in range(n):
                    ctx, fs, _ = barfacts.facts(part, i)
                    nmeas += 1
                    nfacts += len(fs)
                    if allf[i] != (ctx, fs):
                        bad += 1
                        print(f"DIFFERENT {mxlio.short(p)} part {part.get('id')} measure index {i}")
                # past the end both say nothing
                if barfacts.facts(part, n) != ("", [], None):
                    bad += 1
                    print(f"DIFFERENT {p}: facts past the end")
        print(f"{name}: {nfiles} of {len(files)} files read, {nparts} parts, {nmeas} measures compared, {nfacts} facts, {bad} differences so far")
    print("SAME" if not bad else "DIFFERENT")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
