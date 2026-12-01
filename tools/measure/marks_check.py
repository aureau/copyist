"""A self-check of marks.py: python tools/measure/marks_check.py"""
import os, sys, xml.etree.ElementTree as ET
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import marks

NOTE = "<note><rest/><duration>4</duration></note>"
STOP = '<direction><direction-type><pedal type="stop"/></direction-type><staff>2</staff></direction>'
START = '<direction><direction-type><pedal type="start"/></direction-type><staff>2</staff></direction>'


def pedals(*measures):
    body = "".join(f'<measure number="{i + 1}">{m}</measure>' for i, m in enumerate(measures))
    root = ET.fromstring(f'<score-partwise><part id="P1">{body}</part></score-partwise>')
    spans = [(i, marks.F(0)) for i in range(len(measures))]
    out = marks.xml_marks(root, spans, len(measures))
    return [sorted(b[(0, 2)]["pedal"]) if (0, 2) in b else [] for b in out]


head = "<attributes><divisions>1</divisions></attributes>"
end = pedals(head + NOTE + STOP, NOTE)   # a stop after bar 1's last note
start = pedals(head + NOTE, STOP + NOTE)  # a stop at bar 2's start
assert end[1] == start[1] == [(0, "stop")] and end[0] == [], (end, start)
mid = pedals(head + STOP + NOTE, NOTE)    # a stop at the bar's start stays in its bar
assert mid[0] == [(0, "stop")], mid
st = pedals(head + NOTE + START, NOTE)    # only a stop moves
assert st[0] == [(4, "start")], st
last = pedals(head + NOTE + STOP)         # the last bar has no next: it stays
assert last[0] == [(4, "stop")], last
print("ok")
