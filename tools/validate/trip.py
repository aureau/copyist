"""The round trip: MuseScore imports each MusicXML file and exports MusicXML again.

  python -I tools/validate/trip.py IN_FOLDER OUT_FOLDER

MUSESCORE names MuseScore 4's executable. Every IN_FOLDER/*.musicxml not yet in OUT_FOLDER is
converted (batches of 40 by `-j`); a file MuseScore gives nothing for is listed in
OUT_FOLDER/failed.txt. Compare the two folders with compare.py."""
import glob, json, os, subprocess, sys


def main():
    src, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    mscore = os.environ.get("MUSESCORE", "")
    if not os.path.exists(mscore):
        sys.exit("MUSESCORE names no MuseScore")
    os.makedirs(out, exist_ok=True)
    jobs = []
    for f in sorted(glob.glob(os.path.join(src, "*.musicxml"))):
        o = os.path.join(out, os.path.basename(f))
        if not os.path.exists(o):
            jobs.append({"in": f, "out": o})
    for k in range(0, len(jobs), 40):
        job = os.path.join(out, "job.json")
        json.dump(jobs[k:k + 40], open(job, "w"))
        try:
            subprocess.run([mscore, "-j", job], capture_output=True, timeout=1800)
        except subprocess.TimeoutExpired:
            print("timed out on a batch", file=sys.stderr)
        print(f"{min(k + 40, len(jobs))}/{len(jobs)}", flush=True)
    failed = [os.path.basename(j["in"]) for j in jobs if not os.path.exists(j["out"])]
    # one at a time, so a file that stops a batch does not take the others with it
    for name in list(failed):
        job = os.path.join(out, "job.json")
        json.dump([{"in": os.path.join(src, name), "out": os.path.join(out, name)}], open(job, "w"))
        try:
            subprocess.run([mscore, "-j", job], capture_output=True, timeout=300)
        except subprocess.TimeoutExpired:
            pass
        if os.path.exists(os.path.join(out, name)):
            failed.remove(name)
    open(os.path.join(out, "failed.txt"), "w").write("".join(n + "\n" for n in failed))
    print(f"{len(jobs) - len(failed)} converted, {len(failed)} failed")


if __name__ == "__main__":
    main()
