#!/usr/bin/env python3
"""Build a one-page "proof sheet" of the worst systems found by audit.py.

It takes one or more audit output folders (each written by audit.py, with an
index.tsv and NNNN.json / NNNN.musicxml files), collects every system with a score
above 0 from every audited PDF, sorts them by score (highest first; at most
--per-pdf from one PDF so a single bad file cannot fill the sheet) and keeps the
top N.  For each one it shows, one under the other:

  * "PDF": the system as printed in the PDF (drawn by the review program);
  * "Reading": the same bars engraved back from the reading (the system's measures
    are cut out of the MusicXML, made self-standing -- clef, key, time, divisions
    carried forward -- and engraved by MuseScore);

next to the audit's reasons for that system and its bars.  The system score is the
sum of the finding weights the audit gives the marks it doubts.

Output (in PROOFDIR): index.html (self-contained, relative links, inline CSS, no
JavaScript), index.tsv (rank, score, pdf, page, system, bars, reasons) and img/.
Rerunning reuses pictures that already exist and are non-empty, so a run that was
cut short (for example because the Z: drive dropped) is finished by running the
same command again; PDFs that could not be read are listed at the end of the run.

The pages are copyrighted: the sheet is for local review only; never upload it.

Run:
    python tools/audit/proof.py OUTDIR [OUTDIR2 ...] --out PROOFDIR [--top 50]
            [--review REVIEW_EXE] [--musescore MUSESCORE_EXE] [--per-pdf 5]

REVIEW_EXE defaults to target/release/examples/review(.exe) of this repo
(environment variable REVIEW_EXE overrides); MUSESCORE_EXE defaults to the
environment variable MUSESCORE.  Standard library only.
"""
import argparse
import copy
import csv
import datetime
import glob
import html
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from concurrent.futures import ThreadPoolExecutor

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXT = ".exe" if os.name == "nt" else ""
DEFAULT_REVIEW = os.path.join(REPO, "target", "release", "examples", "review" + EXT)

# Order of the children of <attributes> in MusicXML.
ATTR_ORDER = ["footnote", "level", "divisions", "key", "time", "staves", "part-symbol",
              "instruments", "clef", "staff-details", "transpose", "for-part", "directive",
              "measure-style"]
# Elements dropped from the top of the score so MuseScore draws no big title.
DROP_TOP = ("work", "movement-number", "movement-title", "credit", "defaults")
# Margins around a system frame in the PDF picture (points).
MARGIN_TOP, MARGIN_BOTTOM, MARGIN_LEFT, MARGIN_RIGHT = 45.0, 55.0, 25.0, 10.0


# --------------------------------------------------------------------------- collecting

def read_index(outdir):
    """Rows of OUTDIR/index.tsv as dicts."""
    with open(os.path.join(outdir, "index.tsv"), encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def collect(outdirs, per_pdf, top):
    """The top systems (list of dicts), highest score first."""
    found = []
    for outdir in outdirs:
        for row in read_index(outdir):
            if row.get("outcome") != "audited":
                continue
            base = os.path.join(outdir, row["n"])
            try:
                with open(base + ".json", encoding="utf-8") as f:
                    audit = json.load(f)
            except Exception as e:
                print("cannot read %s.json: %s" % (base, e))
                continue
            for s in audit.get("systems", []):
                if s.get("score", 0) > 0:
                    found.append(dict(score=s["score"], pdf=row["path"], base=base, system=s,
                                      pages=audit.get("pages", [])))
    found.sort(key=lambda d: -d["score"])
    chosen, per, seen = [], {}, set()
    for d in found:
        key = os.path.basename(d["pdf"]).lower()  # the same file kept in two folders counts once
        same = (key, d["system"].get("system"), d["score"])  # that file's same system, met again
        if per.get(key, 0) >= per_pdf or same in seen:
            continue
        seen.add(same)
        per[key] = per.get(key, 0) + 1
        chosen.append(d)
        if len(chosen) >= top:
            break
    return chosen


def bar_labels(system):
    return [str(b["bar"]) for b in system.get("bars", [])]


def reasons_of(system):
    out = list(system.get("reasons", []))
    for b in system.get("bars", []):
        for r in b.get("reasons", []):
            out.append("bar %s: %s" % (b["bar"], r))
    return out


# --------------------------------------------------------------------------- PDF picture

def region_for(system, page_size):
    x0, y0, x1, y1 = system["frame"]
    pw, ph = page_size
    return (max(0.0, x0 - MARGIN_LEFT), max(0.0, y0 - MARGIN_TOP),
            min(pw, x1 + MARGIN_RIGHT), min(ph, y1 + MARGIN_BOTTOM))


def nonempty(path):
    try:
        return os.path.getsize(path) > 0
    except OSError:
        return False


def make_pdf_picture(review, d, path):
    """Write the PDF crop SVG; return None on success or a note on failure."""
    if nonempty(path):
        return None
    s = d["system"]
    try:
        size = d["pages"][s["page"]]
    except (IndexError, KeyError):
        size = [612.0, 792.0]
    r = region_for(s, size)
    if not os.path.exists(d["pdf"]):
        return "PDF not readable now (file missing)"
    try:
        p = subprocess.run([review, d["pdf"], "--svg", str(s["page"])] + ["%.1f" % v for v in r],
                           capture_output=True, timeout=300)
    except Exception as e:
        return "review failed: %r" % (e,)
    out = p.stdout
    if p.returncode != 0 or b"<svg" not in out[:2000]:
        return "review failed (exit %s): %s" % (p.returncode, p.stderr.decode("utf-8", "replace")[-200:])
    with open(path, "wb") as f:
        f.write(out)
    return None


# --------------------------------------------------------------------------- excerpts

def sort_attributes(attrs):
    kids = list(attrs)
    kids.sort(key=lambda e: ATTR_ORDER.index(e.tag) if e.tag in ATTR_ORDER else len(ATTR_ORDER))
    for k in kids:
        attrs.remove(k)
    for k in kids:
        attrs.append(k)


def carry_state(measures):
    """Latest divisions/key/time/staves/clef/transpose over the given measures."""
    st = {"divisions": None, "staves": None, "key": {}, "time": {}, "clef": {}, "transpose": {}}
    for m in measures:
        for attrs in m.findall("attributes"):
            for e in attrs:
                if e.tag in ("divisions", "staves"):
                    st[e.tag] = e
                elif e.tag in ("key", "time", "clef", "transpose"):
                    st[e.tag][e.get("number", "")] = e
    return st


def begin_attributes(measure):
    """The <attributes> the measure begins with (before any note), or None."""
    for e in measure:
        if e.tag == "attributes":
            return e
        if e.tag in ("note", "backup", "forward"):
            return None
    return None


def merge_state(measure, st):
    """Put the carried state into the measure's opening <attributes> (own values win)."""
    attrs = begin_attributes(measure)
    if attrs is None:
        attrs = ET.Element("attributes")
        measure.insert(0, attrs)
    have = {(e.tag, e.get("number", "")) for e in attrs}
    haveTags = {e.tag for e in attrs}
    for tag in ("divisions", "staves"):
        if st[tag] is not None and tag not in haveTags:
            attrs.append(copy.deepcopy(st[tag]))
    for tag in ("key", "time", "clef", "transpose"):
        for num, e in st[tag].items():
            if (tag, num) in have:
                continue
            if tag in ("key", "time", "transpose") and any(t == tag for t, _ in have):
                continue  # the measure sets its own
            attrs.append(copy.deepcopy(e))
    sort_attributes(attrs)
    if len(attrs) == 0:
        measure.remove(attrs)


def find_run(numbers, labels):
    """Start index of the measures whose numbers equal labels in a row, else None."""
    k = len(labels)
    for i in range(len(numbers) - k + 1):
        if numbers[i:i + k] == labels:
            return i
    return None


def build_excerpt(root, labels):
    """A new score-partwise root holding only the measures named by labels."""
    new = ET.Element(root.tag, root.attrib)
    for child in root:
        if child.tag in DROP_TOP or child.tag == "part":
            continue
        new.append(copy.deepcopy(child))
    kept_any = False
    for part in root.findall("part"):
        measures = part.findall("measure")
        numbers = [m.get("number", "") for m in measures]
        i = find_run(numbers, labels)
        if i is not None:
            idx = list(range(i, i + len(labels)))
        else:
            idx = [j for j, n in enumerate(numbers) if n in labels]
        if not idx:
            continue
        kept_any = True
        st = carry_state(measures[:idx[0]])
        np_ = ET.SubElement(new, "part", part.attrib)
        for j in idx:
            m = copy.deepcopy(measures[j])
            for pr in m.findall("print"):
                m.remove(pr)
            np_.append(m)
        merge_state(np_[0], st)
    return new if kept_any else None


_parsed = {}


def load_musicxml(path):
    if path not in _parsed:
        try:
            _parsed[path] = ET.parse(path).getroot()
        except Exception as e:
            print("cannot parse %s: %s" % (path, e))
            _parsed[path] = None
    return _parsed[path]


def write_excerpt(d, path):
    """Write the excerpt MusicXML; return None on success, else a note."""
    root = load_musicxml(d["base"] + ".musicxml")
    if root is None:
        return "the reading's MusicXML could not be parsed"
    new = build_excerpt(root, bar_labels(d["system"]))
    if new is None:
        return "bars %s not found in the reading's MusicXML" % ", ".join(bar_labels(d["system"]))
    ET.ElementTree(new).write(path, encoding="utf-8", xml_declaration=True)
    return None


# --------------------------------------------------------------------------- MuseScore

def read_pages(prefix):
    """MuseScore's output pages for img/NNN-read.svg: NNN-read-1.svg, -2.svg ... in order."""
    files = glob.glob(glob.escape(prefix) + "-*.svg")
    pat = re.compile(re.escape(prefix) + r"-(\d+)\.svg$")
    pages = []
    for f in files:
        m = pat.search(f.replace("\\", "/")) or pat.search(f)
        if m:
            pages.append((int(m.group(1)), f))
    return [f for _, f in sorted(pages) if nonempty(f)]


def run_musescore(musescore, jobs, timeout=900):
    """Convert [(musicxml, svg)] with one MuseScore start-up per call.  -T 20 trims the page
    to the music (plus a 20 px margin), so the SVGs need no further cropping."""
    if not jobs:
        return
    job = os.path.join(os.path.dirname(jobs[0][0]), "_job.json")
    with open(job, "w", encoding="utf-8") as f:
        json.dump([{"in": os.path.abspath(i), "out": [os.path.abspath(o)]} for i, o in jobs], f)
    try:
        subprocess.run([musescore, "-T", "20", "-j", job], capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        print("  MuseScore timed out on a batch of %d" % len(jobs))
    except Exception as e:
        print("  MuseScore failed: %r" % (e,))
    finally:
        try:
            os.remove(job)
        except OSError:
            pass


def engrave(musescore, items, batch=40):
    """items: [(musicxml, 'img/NNN-read.svg')].  Batches, then retries singly what is missing."""
    todo = [(i, o) for i, o in items if not read_pages(o[:-4])]
    for k in range(0, len(todo), batch):
        print("  MuseScore: %d-%d of %d" % (k + 1, min(k + batch, len(todo)), len(todo)), flush=True)
        run_musescore(musescore, todo[k:k + batch])
    for i, o in [(i, o) for i, o in todo if not read_pages(o[:-4])]:
        print("  MuseScore retry alone: %s" % os.path.basename(i), flush=True)
        run_musescore(musescore, [(i, o)], timeout=300)


# --------------------------------------------------------------------------- HTML

CSS = """
body{font:15px/1.4 system-ui,Segoe UI,Arial,sans-serif;margin:0;background:#f6f6f4;color:#222}
header{padding:16px 24px;background:#fff;border-bottom:1px solid #ccc}
h1{font-size:20px;margin:0 0 6px}
header p{margin:3px 0;max-width:1100px}
.warn{color:#8a3b00}
section.sys{display:flex;flex-wrap:wrap;gap:16px;margin:18px 24px;padding:12px 16px;background:#fff;border:1px solid #d4d4d0;border-radius:4px}
.pics{flex:1 1 640px;max-width:1000px;min-width:0}
.pics .lab{font-size:12px;text-transform:uppercase;letter-spacing:.05em;color:#666;margin:8px 0 2px}
.pics img{display:block;width:100%;height:auto;background:#fff;border:1px solid #e2e2de}
.why{flex:0 1 330px;min-width:240px}
.why h2{font-size:16px;margin:0 0 8px}
.why ul{margin:0;padding-left:18px}
.why li{margin:2px 0}
.note{color:#8a3b00;font-style:italic}
table.top{border-collapse:collapse;margin:8px 0}
table.top td,table.top th{padding:1px 8px;text-align:left;border-bottom:1px solid #eee}
"""


def render_html(entries, args, failures):
    today = datetime.date.today().isoformat()
    h = ["<!doctype html><html lang=en><head><meta charset=utf-8><title>Copyist proof sheet</title>",
         "<meta name=viewport content='width=device-width,initial-scale=1'><style>%s</style></head><body>" % CSS,
         "<header><h1>Copyist proof sheet: the %d worst-scoring systems</h1>" % len(entries),
         "<p>Each block shows one system of a PDF as printed (top) and the same bars engraved back "
         "from copyist's reading (below), with the audit's reasons for doubting it. A system's score is the sum "
         "of the audit's finding weights for the marks it doubts (pedal, dynamics, articulations, slurs, "
         "and so on); a higher score means more doubtful marks.</p>",
         "<p>Made %s from: %s. Systems sorted by score, at most %d per PDF.</p>" % (
             today, html.escape(", ".join(args.outdirs)), args.per_pdf),
         "<p class=warn>The pages shown are copyrighted. This sheet is for local review only: do not "
         "upload, publish or send it.</p></header>"]
    for e in entries:
        s = e["d"]["system"]
        labels = bar_labels(s)
        span = labels[0] if len(labels) == 1 else "%s-%s" % (labels[0], labels[-1]) if labels else "?"
        h.append("<section class=sys><div class=pics>")
        h.append("<div class=lab>#%d &middot; score %g &middot; %s &middot; page %d, system %d, bars %s</div>" % (
            e["rank"], e["d"]["score"], html.escape(os.path.basename(e["d"]["pdf"])),
            s["page"] + 1, s["system"] + 1, html.escape(span)))
        h.append("<div class=lab>PDF</div>")
        if e["pdf_img"]:
            h.append("<img src='img/%s' alt='PDF system'>" % e["pdf_img"])
        else:
            h.append("<div class=note>%s</div>" % html.escape(e["pdf_note"]))
        h.append("<div class=lab>Reading</div>")
        if e["read_imgs"]:
            for im in e["read_imgs"]:
                h.append("<img src='img/%s' alt='reading engraved'>" % im)
        else:
            h.append("<div class=note>%s</div>" % html.escape(e["read_note"]))
        h.append("</div><div class=why><h2>Why (score %g)</h2><ul>" % e["d"]["score"])
        for r in reasons_of(s) or ["(no reasons recorded)"]:
            h.append("<li>%s</li>" % html.escape(r))
        h.append("</ul></div></section>")
    if failures:
        h.append("<section class=sys><div><h2>To redo (run proof.py again)</h2><ul>%s</ul></div></section>" %
                 "".join("<li>%s</li>" % html.escape(f) for f in failures))
    h.append("</body></html>")
    return "\n".join(h)


# --------------------------------------------------------------------------- main

def main():
    ap = argparse.ArgumentParser(description="Proof sheet of the worst systems (see the module docstring).")
    ap.add_argument("outdirs", nargs="+", metavar="OUTDIR")
    ap.add_argument("--out", required=True)
    ap.add_argument("--top", type=int, default=50)
    ap.add_argument("--per-pdf", type=int, default=5)
    ap.add_argument("--review", default=os.environ.get("REVIEW_EXE") or DEFAULT_REVIEW)
    ap.add_argument("--musescore", default=os.environ.get("MUSESCORE"))
    ap.add_argument("--jobs", type=int, default=6, help="review.exe runs at a time")
    args = ap.parse_args()

    if not os.path.exists(args.review):
        sys.exit("review exe not found: %s" % args.review)
    if not args.musescore or not os.path.exists(args.musescore):
        sys.exit("MuseScore not found (use --musescore or set MUSESCORE): %s" % args.musescore)
    img = os.path.join(args.out, "img")
    os.makedirs(img, exist_ok=True)

    chosen = collect(args.outdirs, args.per_pdf, args.top)
    print("%d systems chosen" % len(chosen), flush=True)
    entries = []
    for rank, d in enumerate(chosen, 1):
        entries.append(dict(rank=rank, d=d, tag="%03d" % rank, pdf_img=None, pdf_note="", read_imgs=[],
                            read_note=""))

    # A picture is reused only if it was made for the same system: img/NNN.key says which.
    for e in entries:
        s = e["d"]["system"]
        key = json.dumps([e["d"]["pdf"], s["page"], s["system"], s["frame"], bar_labels(s)])
        kp = os.path.join(img, e["tag"] + ".key")
        old = None
        try:
            with open(kp, encoding="utf-8") as f:
                old = f.read()
        except OSError:
            pass
        if old != key:
            for f in glob.glob(glob.escape(os.path.join(img, e["tag"])) + "-*"):
                try:
                    os.remove(f)
                except OSError:
                    pass
            with open(kp, "w", encoding="utf-8") as f:
                f.write(key)

    # PDF pictures
    def do_pdf(e):
        name = e["tag"] + "-pdf.svg"
        note = make_pdf_picture(args.review, e["d"], os.path.join(img, name))
        if note is None:
            e["pdf_img"] = name
        else:
            e["pdf_note"] = note
    with ThreadPoolExecutor(max_workers=max(1, args.jobs)) as ex:
        list(ex.map(do_pdf, entries))

    # Reading excerpts and engraving
    items = []
    for e in entries:
        xml = os.path.join(img, e["tag"] + "-read.musicxml")
        note = None
        if not read_pages(os.path.join(img, e["tag"] + "-read")):
            try:
                note = write_excerpt(e["d"], xml)
            except Exception as ex_:
                note = "excerpt failed: %r" % (ex_,)
        if note:
            e["read_note"] = note
        elif not read_pages(os.path.join(img, e["tag"] + "-read")):
            items.append((xml, os.path.join(img, e["tag"] + "-read.svg")))
    engrave(args.musescore, items)
    for e in entries:
        prefix = os.path.join(img, e["tag"] + "-read")
        pages = read_pages(prefix)
        e["read_imgs"] = [os.path.basename(p) for p in pages]
        if not pages and not e["read_note"]:
            e["read_note"] = "MuseScore could not engrave this excerpt"

    failures = []
    for e in entries:
        if not e["pdf_img"]:
            failures.append("#%d %s: %s" % (e["rank"], os.path.basename(e["d"]["pdf"]), e["pdf_note"]))
        if not e["read_imgs"]:
            failures.append("#%d %s: reading: %s" % (e["rank"], os.path.basename(e["d"]["pdf"]), e["read_note"]))

    with open(os.path.join(args.out, "index.html"), "w", encoding="utf-8") as f:
        f.write(render_html(entries, args, failures))
    with open(os.path.join(args.out, "index.tsv"), "w", encoding="utf-8", newline="") as f:
        f.write("rank\tscore\tpdf\tpage\tsystem\tbars\treasons\n")
        for e in entries:
            s = e["d"]["system"]
            labels = bar_labels(s)
            f.write("%d\t%g\t%s\t%d\t%d\t%s\t%s\n" % (
                e["rank"], e["d"]["score"], e["d"]["pdf"], s["page"] + 1, s["system"] + 1,
                (labels[0] + "-" + labels[-1]) if labels else "", " | ".join(reasons_of(s)).replace("\t", " ")))
    print("\nwrote %s" % os.path.join(args.out, "index.html"))
    if failures:
        print("%d pictures missing (run the same command again to redo them):" % len(failures))
        for f_ in failures:
            print("  " + f_)
    else:
        print("all pictures made")


if __name__ == "__main__":
    main()
