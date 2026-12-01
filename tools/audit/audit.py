#!/usr/bin/env python3
"""Run the copyist audit over a list of PDF scores and tabulate the results.

For every PDF in LIST (one path per line; if the line has tabs, the path is the
first column) this runs the audit program

    audit SCORE.pdf OUT.json OUT.musicxml OUT.fmn

and keeps, in OUTDIR, NNNN.json / NNNN.musicxml / NNNN.fmn / NNNN.txt, where NNNN
is the zero-padded 0-based line number of the PDF in LIST and NNNN.txt holds what
the program printed.  It runs several at once, with a time limit for each.

A PDF whose NNNN.txt already starts with "audited" or "refused" is skipped, so
running the same command again retries only the ones that failed (file missing,
Z: dropped, timeout, crash).  Use --force to redo everything.

At the end it writes OUTDIR/index.tsv (one row per PDF, with its outcome),
OUTDIR/ranked.tsv (the audited ones, worst score first) and prints the tally of
outcomes, the findings summed over the batch and the 20 highest-scoring PDFs.

Run:
    python tools/audit/audit.py LIST OUTDIR [--exe AUDIT_EXE] [--jobs 8]
                                [--timeout 300] [--force] [--only-failed]

The exe defaults to target/release/examples/audit(.exe) in the repo this script
sits in; the environment variable AUDIT_EXE overrides that.  Standard library only.
"""
import argparse
import collections
import json
import os
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXT = ".exe" if os.name == "nt" else ""
DEFAULT_EXE = os.path.join(REPO, "target", "release", "examples", "audit" + EXT)
HEADER = ["n", "outcome", "score", "systems", "bars", "unread", "per100bars", "findings", "path"]
_lock = threading.Lock()


def read_list(path):
    """Return the PDF paths of a list file, in order (blank lines are skipped, so
    the number n is the index among the non-blank lines)."""
    out = []
    with open(path, encoding="utf-8-sig") as f:
        for line in f:
            line = line.rstrip("\r\n")
            if not line.strip():
                continue
            out.append(line.split("\t")[0].strip())
    return out


def first_line(txt_path):
    """First line of NNNN.txt ('audited ...', 'refused: ...', 'timeout ...')."""
    try:
        with open(txt_path, encoding="utf-8", errors="replace") as f:
            return f.readline().strip()
    except OSError:
        return ""


def is_done(base):
    first = first_line(base + ".txt")
    if first.startswith("audited"):
        return os.path.exists(base + ".json")
    return first.startswith("refused")


def write_txt(base, text):
    with open(base + ".txt", "w", encoding="utf-8") as f:
        f.write(text)


def run_one(exe, pdf, base, timeout):
    """Audit one PDF.  Never raises; the outcome is left in base.txt."""
    try:
        if not os.path.exists(pdf):
            write_txt(base, "missing\n")
            return
        for ext in (".json", ".musicxml", ".fmn"):
            try:
                os.remove(base + ext)
            except OSError:
                pass
        try:
            p = subprocess.run([exe, pdf, base + ".json", base + ".musicxml", base + ".fmn"],
                               capture_output=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            write_txt(base, "timeout after %ss\n" % timeout)
            return
        out = p.stdout.decode("utf-8", "replace")
        err = p.stderr.decode("utf-8", "replace")
        text = out + (("\n" if out and not out.endswith("\n") else "") + err if err else "")
        if p.returncode == 0 and out.startswith("audited") and os.path.exists(base + ".json"):
            write_txt(base, text)
        elif out.startswith("refused"):
            write_txt(base, text)
        else:
            write_txt(base, "crash: exit code %s\n%s" % (p.returncode, text[-2000:]))
    except Exception as e:  # keep the batch going whatever happens
        try:
            write_txt(base, "crash: %r\n" % (e,))
        except Exception:
            pass


def summarise(n, pdf, base):
    """One index row (dict) for PDF number n."""
    row = {k: "" for k in HEADER}
    row["n"] = "%04d" % n
    row["path"] = pdf
    first = first_line(base + ".txt")
    if first.startswith("audited") and os.path.exists(base + ".json"):
        try:
            with open(base + ".json", encoding="utf-8") as f:
                j = json.load(f)
            bars = j.get("bars_n", 0)
            row.update(outcome="audited", score=j.get("score", 0), systems=j.get("systems_n", 0),
                       bars=bars, unread=j.get("unread", 0),
                       per100bars="%.1f" % (100.0 * j.get("score", 0) / bars) if bars else "",
                       findings="; ".join("%s=%s" % kv for kv in sorted(
                           j.get("findings", {}).items(), key=lambda kv: -kv[1])))
            return row
        except Exception:
            first = "crash: unreadable json"
    if first.startswith("refused"):
        row["outcome"] = "refused"
        row["findings"] = first[:200]
    elif first.startswith("missing"):
        row["outcome"] = "missing"
    elif first.startswith("timeout"):
        row["outcome"] = "timeout"
    else:
        row["outcome"] = "crash"
        row["findings"] = first[:200]
    return row


def write_tsv(path, rows):
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write("\t".join(HEADER) + "\n")
        for r in rows:
            f.write("\t".join(str(r[k]).replace("\t", " ").replace("\n", " ") for k in HEADER) + "\n")


def main():
    ap = argparse.ArgumentParser(description="Audit a list of PDF scores (see the module docstring).")
    ap.add_argument("list")
    ap.add_argument("outdir")
    ap.add_argument("--exe", default=os.environ.get("AUDIT_EXE") or DEFAULT_EXE)
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--timeout", type=int, default=300)
    ap.add_argument("--only-failed", action="store_true",
                    help="retry only PDFs not yet audited/refused (this is the default)")
    ap.add_argument("--force", action="store_true", help="redo every PDF")
    a = ap.parse_args()

    if not os.path.exists(a.exe):
        sys.exit("audit exe not found: %s" % a.exe)
    pdfs = read_list(a.list)
    os.makedirs(a.outdir, exist_ok=True)
    bases = [os.path.join(a.outdir, "%04d" % n) for n in range(len(pdfs))]
    todo = [n for n in range(len(pdfs)) if a.force or not is_done(bases[n])]
    print("%d PDFs in the list, %d to run (%d already done), %d at a time" % (
        len(pdfs), len(todo), len(pdfs) - len(todo), a.jobs), flush=True)

    done = [0]

    def work(n):
        run_one(a.exe, pdfs[n], bases[n], a.timeout)
        with _lock:
            done[0] += 1
            if done[0] % 20 == 0 or done[0] == len(todo):
                print("  %d/%d" % (done[0], len(todo)), flush=True)

    try:
        with ThreadPoolExecutor(max_workers=max(1, a.jobs)) as ex:
            list(ex.map(work, todo))
    except KeyboardInterrupt:
        print("interrupted; writing what there is", flush=True)

    rows = [summarise(n, pdfs[n], bases[n]) for n in range(len(pdfs))]
    write_tsv(os.path.join(a.outdir, "index.tsv"), rows)
    audited = [r for r in rows if r["outcome"] == "audited"]
    audited.sort(key=lambda r: -float(r["score"]))
    write_tsv(os.path.join(a.outdir, "ranked.tsv"), audited)

    tally = collections.Counter(r["outcome"] for r in rows)
    print("\noutcomes: " + ", ".join("%s %d" % (k, tally[k]) for k in
                                     ("audited", "refused", "timeout", "crash", "missing")))
    for r in rows:
        if r["outcome"] in ("timeout", "crash", "missing"):
            print("  %s %s  %s" % (r["outcome"], r["n"], r["path"]))

    total = collections.Counter()
    for r in audited:
        try:
            with open(os.path.join(a.outdir, r["n"] + ".json"), encoding="utf-8") as f:
                for k, v in json.load(f).get("findings", {}).items():
                    total[k] += v
        except Exception:
            pass
    print("\nfindings summed over the batch:")
    for k, v in total.most_common():
        print("  %6d  %s" % (v, k))

    print("\ntop 20 by score:")
    print("  rank  score  /100bars  bars  file  (top findings)")
    for i, r in enumerate(audited[:20], 1):
        top = ", ".join(x.split("=")[0] for x in r["findings"].split("; ")[:3])
        print("  %2d  %6s  %6s  %5s  %s  (%s)" % (i, r["score"], r["per100bars"], r["bars"],
                                                  os.path.basename(r["path"]), top))


if __name__ == "__main__":
    main()
