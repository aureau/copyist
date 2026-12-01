"""A self-check of marks.py: python tools/measure/marks_check.py"""
import os, sys, xml.etree.ElementTree as ET
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import marks

NOTE = "<note><rest/><duration>4</duration></note>"
STOP = '<direction><direction-type><pedal type="stop"/></direction-type><staff>2</staff></direction>'
START = '<direction><direction-type><pedal type="start"/></direction-type><staff>2</staff></direction>'


HEAD = "<attributes><divisions>1</divisions></attributes>"


def marks_of(*measures):
    body = "".join(f'<measure number="{i + 1}">{HEAD if not i else ""}{m}</measure>' for i, m in enumerate(measures))
    root = ET.fromstring(f'<score-partwise><part id="P1">{body}</part></score-partwise>')
    spans = [(i, marks.F(0)) for i in range(len(measures))]
    return marks.xml_marks(root, spans, len(measures))


def pedal(key, reading):
    """The pedal row of a key's bars against a reading's (two bars each, one staff)."""
    t = marks.Tally()
    n = len(key)
    t.score("x", marks_of(*key), marks_of(*reading), [(0, 2)], [(0, 2)], [(i, i) for i in range(n)],
            ["P"], list(range(1, n + 1)), set(), lambda *a: True)
    return [t.tot["pedal"][c] for c in ("right", "missing", "extra", "moved")]


end, start = NOTE + STOP, STOP + NOTE
assert pedal([end, NOTE], [NOTE, start]) == [1, 0, 0, 0]  # key's end, reading's next start
assert pedal([NOTE, start], [end, NOTE]) == [1, 0, 0, 0]  # and the other way
assert pedal([end, NOTE], [end, NOTE]) == [1, 0, 0, 0]
# a stop at the end of one and in the middle of the other's same bar is that bar's (moved), and
# the other bar's start stop is still its own
mid = start
assert pedal([end, start], [mid, start]) == [2, 0, 0, 1]
assert pedal([end, NOTE], [NOTE, NOTE]) == [0, 1, 0, 0]
assert pedal([NOTE, NOTE], [NOTE, start]) == [0, 0, 1, 0]
assert pedal([end, NOTE], [NOTE + NOTE, NOTE + NOTE + START]) == [0, 1, 1, 0]  # only a stop
print("ok")
