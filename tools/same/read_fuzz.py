"""Whether the MusicXML reader (`fm_score::musicxml::read::read`) and what runs on what it reads
take mutated files without a panic or a hang: a short run of the example `read_fuzz` of fm-score at
a fixed seed. One command; its last line is `read_fuzz: holds ...` or `read_fuzz: FAILS ...` with the
failures above it (each minimised and kept in a temporary folder that is named).

  read_fuzz.py GOLDEN [CORPUS_DIR ...] [--count N] [--seeds A,B]

The seeds are the working set's frozen texts and the tests' (GOLDEN/<work set>/out/*.fmn,
GOLDEN/A/*.fmn: each compiled, and read as the compiler wrote it and with its parts' ids said
otherwise, so that both the strict reader and the general front-end are fuzzed), the repository's
own MusicXML of another program (crates/fm-transcribe/tests/shapes/), and any CORPUS_DIR given (the
catalogue). A kept-back set is never a seed.

The example is built with overflow checks and debug assertions on (a profile `fuzz` that inherits
`release`, set by the environment: nothing in Cargo.toml), so that arithmetic that would wrap in a
release build is a panic here. The default run (3,000 inputs at seed 1 over GOLDEN's texts) takes
well under 60 s once built.
"""
import os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = ".exe" if os.name == "nt" else ""


def lines_of(path):
    if not os.path.exists(path):
        return []
    return [l.rstrip("\r\n") for l in open(path, encoding="utf-8") if l.strip()]


def main():
    args = sys.argv[1:]
    count, seeds = "3000", "1"
    rest = []
    i = 0
    while i < len(args):
        if args[i] == "--count" and i + 1 < len(args):
            count = args[i + 1]
            i += 2
        elif args[i] == "--seeds" and i + 1 < len(args):
            seeds = args[i + 1]
            i += 2
        else:
            rest.append(args[i])
            i += 1
    if not rest:
        sys.exit(__doc__)
    golden = os.path.abspath(rest[0])
    corpora = [os.path.abspath(c) for c in rest[1:]]
    env = dict(
        os.environ,
        RUSTC_WRAPPER="",
        CARGO_BUILD_RUSTC_WRAPPER="",
        CARGO_PROFILE_FUZZ_INHERITS="release",
        CARGO_PROFILE_FUZZ_OVERFLOW_CHECKS="true",
        CARGO_PROFILE_FUZZ_DEBUG_ASSERTIONS="true",
        CARGO_PROFILE_FUZZ_DEBUG="line-tables-only",
    )
    r = subprocess.run(["cargo", "build", "--profile", "fuzz", "-p", "fm-score", "--example", "read_fuzz"], cwd=REPO, env=env)
    if r.returncode != 0:
        sys.exit("the example read_fuzz does not build")
    seeds_paths = [os.path.join(REPO, "crates", "fm-transcribe", "tests", "shapes")]
    for l in lines_of(os.path.join(golden, "sets.tsv")):
        name, _, kind = l.split("\t")
        if kind == "work":
            seeds_paths.append(os.path.join(golden, name, "out"))
    if os.path.isdir(os.path.join(golden, "A")):
        seeds_paths.append(os.path.join(golden, "A"))
    seeds_paths += corpora
    target = os.environ.get("CARGO_TARGET_DIR") or os.path.join(REPO, "target")
    exe = os.path.join(target, "fuzz", "examples", "read_fuzz" + EXE)
    out = tempfile.mkdtemp(prefix="read_fuzz_")
    r = subprocess.run([exe, "--seeds", seeds, "--count", count, "--out", out] + seeds_paths, capture_output=True)
    said = r.stdout.decode("utf-8", "replace").splitlines()
    for l in said:
        print(l)
    if r.returncode != 0 or not said or not said[-1].startswith("read_fuzz: holds"):
        if not said:
            print(f"read_fuzz: FAILS: the example ended with exit {r.returncode} and said nothing")
        sys.exit(1)


if __name__ == "__main__":
    main()
