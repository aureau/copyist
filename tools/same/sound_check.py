"""Whether fm_score::sound hears every frozen text as its MusicXML sounds: one command, and it
says SAME (all heard alike) or DIFFERENT.

  sound_check.py GOLDEN

The texts are those `same.py` compiles: each set's readings (GOLDEN/NAME/out/*.fmn, the sets of
GOLDEN/sets.tsv) and the tests' texts (GOLDEN/A/*.fmn). The example `sound_check` of fm-score
compiles each and checks on it (see the example): `notes`, `heard(parse(text))` is what
`readback` hears in the compiled MusicXML (part, staff, bar, MIDI pitch, onset, length, tied
into, whole length with the ties merged, the ties read beside readback); `bars`, `bar_length`
is what the file's first part measures; `read`, `heard(read(xml))` is `heard(parse(text))`;
`order`, `playing_order` of both is readback's playback order.

Printed per set: how many hold, how many are refused by the compiler, how many fail; the notes
compared (and of those, compared without their whole lengths: a part whose time is not the
first part's) and the notes left out (grace, silent cue and unpitched notes, which readback does
not keep); for the working set and A the failing files with the reasons; for a kept-back set
only the failing files' names and how many failed each law, never their content or reasons: reproduce a failure on the
working set or in a test before looking at it.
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
    r = subprocess.run(["cargo", "build", "--release", "-p", "fm-score", "--example", "sound_check"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example sound_check does not build")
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
        exe = os.path.join(REPO, "target", "release", "examples", "sound_check" + EXE)
        r = subprocess.run([exe, lst], capture_output=True)
    if r.returncode != 0:
        # (the example's own words may name a kept-back file's content: only its exit is said)
        sys.exit(f"the example sound_check fails (exit {r.returncode})")
    said = {}
    counts = {}
    for l in r.stdout.decode("utf-8").splitlines():
        p, what, c = l.split("\t", 2)
        key = os.path.normcase(os.path.abspath(p))
        said[key] = what
        counts[key] = [int(n) for n in c.split()[1:]]
    failed_any = False
    for name, open_set, paths in sets:
        ok = refused = 0
        failed = []
        notes = [0, 0, 0, 0]
        for p in paths:
            key = os.path.normcase(os.path.abspath(p))
            what = said.get(key, "FAIL not checked")
            for i, n in enumerate(counts.get(key, [0, 0, 0, 0])):
                notes[i] += n
            rel = os.path.relpath(p, golden).replace("\\", "/")
            if what == "ok":
                ok += 1
            elif what == "refused":
                refused += 1
            else:
                failed.append((rel, what))
        print(f"  {name}: {ok} heard alike, {refused} refused by the compiler, {len(failed)} failed;"
              + f" {notes[0]} notes compared ({notes[3]} tied into, {notes[2]} without their whole lengths),"
              + f" {notes[1]} left out")
        if failed and not open_set:
            # (a kept-back set: the laws that failed, counted, and the files' names)
            kinds = {}
            for _, what in failed:
                # (the law, and for `notes` what differs: a field's name, no content)
                k = ":".join(what.removeprefix("FAIL ").split(":")[:2]).strip()
                kinds[k] = kinds.get(k, 0) + 1
            print("    by law: " + ", ".join(f"{n} {k}" for k, n in sorted(kinds.items())))
        for p, what in failed:
            print(f"    {p}\t{what}" if open_set else f"    {p}")
        failed_any |= bool(failed)
    print("DIFFERENT" if failed_any else "SAME")


if __name__ == "__main__":
    main()
