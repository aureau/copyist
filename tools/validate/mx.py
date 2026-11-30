"""What tools/validate reads of a MusicXML score: each part's bars as events with their start in
quarters from the bar's start (a note, a rest, blank time, a direction, an attribute, a barline)."""
import xml.etree.ElementTree as ET
from fractions import Fraction as F


class Ev:
    """One child of a <measure> with where it stands: `at` in quarters from the bar's start,
    `dur` what it lasts (notes, rests, blank time), `el` its element, `k` its place in the bar."""
    __slots__ = ("el", "tag", "at", "dur", "k", "voice", "staff", "chord", "grace")

    def __init__(self, el, at, dur, k):
        self.el, self.tag, self.at, self.dur, self.k = el, el.tag, at, dur, k
        self.voice = el.findtext("voice")
        self.staff = int(el.findtext("staff") or 1) if el.tag != "barline" else None
        self.chord = el.find("chord") is not None
        self.grace = el.find("grace") is not None


class Bar:
    __slots__ = ("el", "number", "implicit", "events", "length", "divisions", "errors")


def bars_of(part, errors=None, where=""):
    """The part's bars. `errors` takes what the arithmetic of <backup> and <forward> has wrong."""
    divisions = None
    out = []
    for m in part.findall("measure"):
        b = Bar()
        b.el, b.number, b.implicit = m, m.get("number"), m.get("implicit") == "yes"
        b.events, b.errors = [], []
        pos = high = F(0)
        last_at = F(0)
        for k, el in enumerate(m):
            if el.tag == "attributes" and el.find("divisions") is not None:
                try:
                    divisions = int(el.findtext("divisions"))
                except ValueError:
                    divisions = None
            d = el.findtext("duration")
            dur = F(0)
            if d is not None:
                try:
                    dur = F(int(d), divisions)
                    if int(d) <= 0:
                        b.errors.append(f"<{el.tag}> with duration {d}")
                except (ValueError, TypeError, ZeroDivisionError):
                    b.errors.append(f"<{el.tag}> duration {d!r} with divisions {divisions!r}")
            if el.tag == "note":
                if el.find("chord") is not None:
                    e = Ev(el, last_at, dur, k)
                elif el.find("grace") is not None:
                    e = Ev(el, pos, F(0), k)
                    last_at = pos
                else:
                    e = Ev(el, pos, dur, k)
                    last_at = pos
                    pos += dur
            elif el.tag == "backup":
                e = Ev(el, pos, dur, k)
                pos -= dur
                if pos < 0:
                    b.errors.append(f"<backup> to {pos} quarters before the bar's start")
                    pos = F(0)
            elif el.tag == "forward":
                e = Ev(el, pos, dur, k)
                pos += dur
            else:
                e = Ev(el, pos, F(0), k)
            high = max(high, pos)
            b.events.append(e)
        b.length, b.divisions = high, divisions
        if errors is not None:
            errors.extend(f"{where} bar {b.number}: {e}" for e in b.errors)
        out.append(b)
    return out


def parse(path):
    return ET.parse(path).getroot()


def pitch_of(note):
    """(step, alter, octave) of a note, None for a rest; an unpitched note is ('X', place)."""
    p = note.find("pitch")
    if p is not None:
        return (p.findtext("step"), int(float(p.findtext("alter") or 0)), int(p.findtext("octave")))
    u = note.find("unpitched")
    if u is not None:
        return ("X", u.findtext("display-step"), int(u.findtext("display-octave") or 0))
    return None


TYPES = {"maxima": F(32), "long": F(16), "breve": F(8), "whole": F(4), "half": F(2), "quarter": F(1),
         "eighth": F(1, 2), "16th": F(1, 4), "32nd": F(1, 8), "64th": F(1, 16), "128th": F(1, 32),
         "256th": F(1, 64), "512th": F(1, 128), "1024th": F(1, 256)}


def written(note):
    """What the note's <type>, dots and <time-modification> say it lasts, or None with no type."""
    t = TYPES.get(note.findtext("type") or "")
    if t is None:
        return None
    dots = len(note.findall("dot"))
    v = t * (2 - F(1, 2 ** dots))
    tm = note.find("time-modification")
    if tm is not None:
        v = v * int(tm.findtext("normal-notes")) / int(tm.findtext("actual-notes"))
    return v
