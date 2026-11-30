"""Find the bar MuseScore gives up on: for a MusicXML file it gives nothing back for,

  python -I tools/validate/firstbad.py FILE.musicxml WORK_FOLDER

cuts the file to its first N bars and searches for the smallest N that still fails; prints that
bar's number (the fault is in it, or in what it closes). MUSESCORE names MuseScore's executable."""
import os, re, subprocess, sys


def converts(text, n, work, mscore):
    def cut(m):
        bars = re.findall(r"    <measure .*?</measure>\n", m.group(2), re.S)
        return m.group(1) + "".join(bars[:n]) + m.group(3)
    cutted = re.sub(r"(  <part id=[^>]*>\n)(.*?)(  </part>\n)", cut, text, flags=re.S)
    src, out = os.path.join(work, "cut.musicxml"), os.path.join(work, "cut-back.musicxml")
    open(src, "w", encoding="utf-8").write(cutted)
    if os.path.exists(out):
        os.remove(out)
    try:
        subprocess.run([mscore, "-o", out, src], capture_output=True, timeout=300)
    except subprocess.TimeoutExpired:
        return False
    return os.path.exists(out)


def main():
    path, work = sys.argv[1], os.path.abspath(sys.argv[2])
    mscore = os.environ.get("MUSESCORE", "")
    os.makedirs(work, exist_ok=True)
    text = open(path, encoding="utf-8").read()
    part = re.search(r"  <part id=[^>]*>\n(.*?)  </part>\n", text, re.S).group(1)
    numbers = re.findall(r'<measure number="([^"]*)"', part)
    if converts(text, len(numbers), work, mscore):
        print("the whole file converts")
        return
    lo, hi = 0, len(numbers)      # lo bars convert, hi bars do not
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if converts(text, mid, work, mscore):
            lo = mid
        else:
            hi = mid
    print(f"fails from bar {numbers[hi - 1]} (the {hi}th) on")


if __name__ == "__main__":
    main()
