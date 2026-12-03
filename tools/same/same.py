"""Whether the compiler and the PDF reader, as built from this tree, do exactly what they did when
GOLDEN was frozen (docs/design/score-model.md, section 3): one command, and it says SAME or
DIFFERENT.

  same.py GOLDEN            the whole check
  same.py GOLDEN --quick    only the frozen texts compiled again (seconds: for use while working)
  same.py GOLDEN --freeze   write GOLDEN's records of the tests and of the compiled texts from
                            this tree (the readings are frozen by reading the sets with the
                            reader of the base commit: see below), then run the whole check

What is compared:

  tests     every text the tests of the workspace give to `compile`, and every question they put
            to a `Checker`, with what came of it: the MusicXML, the counts and warnings, or the
            refusal's words (the feature `keep` of fm-transcribe, FMN_SAME). The tests must pass.
  compiled  every frozen text (the sets' readings and the tests' texts) compiled again: the same
            MusicXML, counts and warnings, or the same refusal.
  read      every set's PDFs read again by the reader: the same .fmn, .musicxml and .log (but
            the time it took). The reader compiles each system as it goes and mends from the
            words of a refusal, so the same reading proves the refusals on every path it takes.
  measure   the working set scored: the same score.tsv, wrong.tsv, miscounted.tsv, marks*.tsv
            and the same printed measure.
  laws      the model's own laws on every frozen text, by the tools beside this one
            (xml_check.py, derive_check.py, print_check.py, read_check.py, edit_check.py, sound_check.py,
            foreign_check.py, facts_check.py --law: those that exist): the reader passes over nothing,
            deriving anew gives the same bytes, a printed text compiles to the same bytes, a file read and
            written anew is the same, the general front-end hears every text as the strict reader does,
            and the catalogue (GOLDEN/../catalogue/xml, 1,458 MusicXML files) reads with every file
            read, R1 and R3 holding and no more bars closed than tools/same/baseline.tsv records
            (said, and the check goes on, where there is no catalogue); and the two fuzzers' short
            runs at fixed seeds (read_fuzz.py, 5,000 inputs; ops_fuzz.py): no panic, no hang, and
            every committed edit holding law E. Each says its line and its time.
            What the laws know and do not hold to is in tools/same/baseline.tsv, and is said on a line
            of its own when it is used (a `known exception`): the check is SAME with it, saying so.

GOLDEN holds:
  sets.tsv            a line a set: its name, its folder (GENDIR: pdf/, back/, set.tsv), and
                      `work` (the working set: it is scored), `open` (a set that may be
                      opened and tuned on but is not scored here: its readings are compared
                      by hash, and the laws name its failures with their reasons) or `kept`
                      (a kept-back set: its readings are compared by hash and never opened
                      or scored here)
  NAME/out/           the set's readings by the reader of the base commit
                      (GENDIR=.. GENOUT=GOLDEN/NAME READER=.. measure.py read)
  NAME/manifest.tsv   their hashes
  work set's score.tsv, wrong.tsv, miscounted.tsv, marks*.tsv, score.stdout.txt
  A/                  the tests' texts (c-HASH.fmn) and keep.tsv
  compiled.tsv        every frozen text and the hash of what compiling it gives

A kept-back set that differs is named, with the files that differ, and nothing more: reproduce the
difference on the working set or in a test before looking at it.
"""
import hashlib, os, re, shutil, subprocess, sys, time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""
SCORED = ["score.tsv", "wrong.tsv", "miscounted.tsv", "marks.tsv", "marks-scores.tsv", "marks-wrong.tsv"]


def run(cmd, env=None, capture=False):
    e = dict(os.environ, RUSTC_WRAPPER="", CARGO_BUILD_RUSTC_WRAPPER="")
    e.update(env or {})
    r = subprocess.run(cmd, cwd=REPO, env=e, capture_output=capture)
    return r


def manifest(out):
    lines = []
    for n in sorted(os.listdir(out)):
        b = open(os.path.join(out, n), "rb").read()
        if n.endswith(".log"):
            b = re.sub(rb"\A(read in|refused after) [^:\r\n]*:", rb"\1 <T>:", b)
        lines.append(n + "\t" + hashlib.sha256(b).hexdigest())
    return lines


def lines_of(path):
    if not os.path.exists(path):
        return []
    return [l.rstrip("\r\n") for l in open(path, encoding="utf-8") if l.strip()]


def differ(name, want, got, said):
    """Compare two lists of `key<TAB>value` lines; say what differs, by key."""
    w = dict(l.split("\t", 1) for l in want)
    g = dict(l.split("\t", 1) for l in got)
    bad = sorted(k for k in set(w) | set(g) if w.get(k) != g.get(k))
    if bad:
        said.append(f"{name}: {len(bad)} of {len(set(w) | set(g))} differ: {' '.join(bad[:12])}{' ...' if len(bad) > 12 else ''}")
    else:
        print(f"  {name}: {len(w)} the same", flush=True)
    return not bad


def sets(golden):
    return [l.split("\t") for l in lines_of(os.path.join(golden, "sets.tsv"))]


def tests(golden, work, freeze, said):
    a = os.path.join(work, "A")
    os.makedirs(a)
    r = run(["cargo", "test", "--workspace", "--features", "fm-transcribe/keep"], env={"FMN_SAME": a}, capture=True)
    if r.returncode != 0:
        tail = (r.stdout + r.stderr).decode("utf-8", "replace").splitlines()[-25:]
        said.append("tests: cargo test fails:\n    " + "\n    ".join(tail))
        return
    got = set()
    for f in os.listdir(a):
        if f.startswith("keep-"):
            got.update(lines_of(os.path.join(a, f)))
    got = sorted(got)
    # (a text with two outcomes: the compiler is not a function of its text)
    seen = {}
    for l in got:
        kind, text, out = l.split("\t")
        if seen.setdefault((kind, text), out) != out:
            said.append(f"tests: {kind} {text} has two outcomes in one run")
    ga = os.path.join(golden, "A")
    if freeze:
        shutil.rmtree(ga, ignore_errors=True)
        os.makedirs(ga)
        for f in os.listdir(a):
            if f.startswith("c-"):
                shutil.copy(os.path.join(a, f), ga)
        open(os.path.join(ga, "keep.tsv"), "w", encoding="utf-8", newline="\n").write("".join(l + "\n" for l in got))
    want = lines_of(os.path.join(ga, "keep.tsv"))
    key = lambda ls: [f"{k} {t}\t{o}" for k, t, o in (l.split("\t") for l in ls)]
    differ("tests (texts compiled, questions checked)", key(want), key(got), said)


def compiled(golden, work, freeze, said):
    paths = []
    for name, _, _ in sets(golden):
        out = os.path.join(golden, name, "out")
        paths += [f"{name}/out/{f}" for f in sorted(os.listdir(out)) if f.endswith(".fmn")]
    ga = os.path.join(golden, "A")
    if os.path.isdir(ga):
        paths += [f"A/{f}" for f in sorted(os.listdir(ga)) if f.endswith(".fmn")]
    lst = os.path.join(work, "list.txt")
    open(lst, "w", encoding="utf-8", newline="\n").write("".join(os.path.join(golden, p) + "\n" for p in paths))
    exe = os.path.join(REPO, "target", "release", "examples", "same" + EXE)
    r = run([exe, lst], capture=True)
    if r.returncode != 0:
        said.append("compiled: the example `same` fails: " + r.stderr.decode("utf-8", "replace")[-400:])
        return
    got = []
    for l in r.stdout.decode("utf-8").splitlines():
        p, h = l.rsplit("\t", 1)
        got.append(os.path.relpath(p, golden).replace("\\", "/") + "\t" + h)
    gc = os.path.join(golden, "compiled.tsv")
    if freeze:
        open(gc, "w", encoding="utf-8", newline="\n").write("".join(l + "\n" for l in got))
    differ("compiled (frozen texts)", lines_of(gc), got, said)


def read_and_score(golden, work, said):
    measure = os.path.join(REPO, "tools", "measure", "measure.py")
    reader = os.path.join(REPO, "target", "release", "examples", "read_pdf" + EXE)
    for name, gendir, kind in sets(golden):
        out = os.path.join(work, name)
        os.makedirs(out)
        env = {"GENDIR": gendir, "GENOUT": out, "READER": reader}
        r = run([sys.executable, measure, "read"], env=env, capture=True)
        if b"WARNING" in r.stdout or r.returncode != 0:
            # (Windows held the new reader back: once more)
            r = run([sys.executable, measure, "read"], env=env, capture=True)
        same = differ(f"read {name}", lines_of(os.path.join(golden, name, "manifest.tsv")), manifest(os.path.join(out, "out")), said)
        if kind != "work":
            continue
        r = run([sys.executable, measure, "score"], env=env, capture=True)
        text = r.stdout.decode("utf-8", "replace").replace("\r\n", "\n")
        open(os.path.join(out, "score.stdout.txt"), "w", encoding="utf-8", newline="\n").write(text)
        bad = []
        for f in SCORED + ["score.stdout.txt"]:
            # (the marks' tables are written in an order that changes from run to run: as sets)
            a, b = (sorted(open(os.path.join(d, f), "rb").read().replace(b"\r\n", b"\n").split(b"\n"))
                    if os.path.exists(os.path.join(d, f)) else None
                    for d in (os.path.join(golden, name), out))
            if a != b:
                bad.append(f)
        m = re.search(r"of the bars it gave as read: .*", text)
        print(f"  measure {name}: {m.group(0) if m else 'no measure printed'}", flush=True)
        if bad:
            said.append(f"measure {name}: differ: {' '.join(bad)}")
        elif same:
            print(f"  measure {name}: the same", flush=True)


def laws(golden, said):
    """The model's own laws over the same frozen texts, each a tool beside this one that ends
    SAME or DIFFERENT: the MusicXML reader (xml, and read once it is there), deriving as a pass of
    its own (derive), the `.fmn` printer (print), the general front-end (foreign), and the catalogue
    through the reader (facts: its tool is run with `--law`). A tool may say lines of `note: ...`,
    which are printed (a known exception, a catalogue that is not there). Then the two fuzzers'
    short runs at their fixed seeds (`read_fuzz`, 5,000 inputs; `ops_fuzz`, its default run), each
    holding or failing on its last line, which is printed with its time."""
    here = os.path.dirname(os.path.abspath(__file__))
    for name in ["xml", "derive", "print", "read", "edit", "sound", "foreign", "facts"]:
        tool = os.path.join(here, name + "_check.py")
        if not os.path.exists(tool):
            continue
        t0 = time.time()
        r = run([sys.executable, tool] + (["--law"] if name == "facts" else []) + [golden], capture=True)
        out = r.stdout.decode("utf-8", "replace").strip().splitlines()
        secs = f"{time.time() - t0:.0f} s"
        if r.returncode == 0 and out and out[-1].strip() == "SAME":
            for l in out:
                if l.startswith("note: "):
                    print(f"  {l[6:]}", flush=True)
                elif l.startswith("known exception: ") or l.startswith("now holds: "):
                    print(f"  {name}_check: {l}", flush=True)
            skipped = any(l.startswith("note: facts_check: catalogue not found") for l in out)
            if not skipped:
                print(f"  {name}_check: holds on every frozen text ({secs})" if name != "facts" else
                      f"  {name}_check: holds on the catalogue ({secs})", flush=True)
        else:
            said.append(f"{name}_check: " + " | ".join(l.strip() for l in out[-12:]) or "it did not run")
    for name, more in [("read_fuzz", ["--count", "5000"]), ("ops_fuzz", [])]:
        tool = os.path.join(here, name + ".py")
        if not os.path.exists(tool):
            continue
        t0 = time.time()
        r = run([sys.executable, tool, golden] + more, capture=True)
        out = r.stdout.decode("utf-8", "replace").strip().splitlines()
        secs = f"{time.time() - t0:.0f} s"
        last = out[-1].strip() if out else ""
        if r.returncode == 0 and last.startswith(name + ": holds"):
            print(f"  {last} ({secs} with its build)", flush=True)
        else:
            err = r.stderr.decode("utf-8", "replace").strip().splitlines()
            said.append(" | ".join(l.strip() for l in (out or err)[-12:]) or f"{name}: it did not run")


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    flags = set(a for a in sys.argv[1:] if a.startswith("--"))
    if len(args) != 1 or flags - {"--quick", "--freeze"}:
        sys.exit(__doc__)
    golden = os.path.abspath(args[0])
    # (a folder of its own for each tree checked, so several can be checked at once)
    work = os.path.join(os.path.dirname(golden), "run-" + os.path.basename(REPO))
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    said = []
    quick, freeze = "--quick" in flags, "--freeze" in flags
    builds = [["cargo", "build", "--release", "-p", "fm-transcribe", "--features", "keep", "--example", "same"]]
    if not quick:
        # (the reader last, and plain: the reader measured is the one built without `keep`)
        builds.append(["cargo", "build", "--release", "--examples"])
    for b in builds:
        if run(b, capture=True).returncode != 0:
            print("the build fails: " + " ".join(b))
            print("DIFFERENT")
            sys.exit(1)
    if not quick:
        tests(golden, work, freeze, said)
    compiled(golden, work, freeze, said)
    if not quick:
        read_and_score(golden, work, said)
    if not quick and not freeze:
        laws(golden, said)
    for s in said:
        print("  " + s)
    print("DIFFERENT" if said else "SAME" + (" (quick: the frozen texts only)" if quick else ""))
    sys.exit(1 if said else 0)


if __name__ == "__main__":
    main()
